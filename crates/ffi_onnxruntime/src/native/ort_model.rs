//! Own buffer to lend the bytes of a model for the whole ORT session.

use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::{ptr, slice};

/// Handling of the anonymous mapping of the weights. The special options require Linux.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PolicyMemoryOrt {
    Normal,
    /// Requests transparent huge pages from the kernel before populating the mapping.
    PagesLarge,
    /// Requires that the pages remain resident while the mapping lives.
    Blocked,
    /// Requests transparent huge pages and requires residency.
    PagesLargeBlocked,
}

#[derive(Debug, thiserror::Error)]
pub enum ErrorMappingOrt {
    #[error("lectura del archivo del modelo ORT: {0}")]
    FileRecord(#[from] io::Error),
    #[error("el modelo ORT requiere un archivo regular")]
    FileNoRegular,
    #[error("la longitud del modelo ORT debe estar entre 1 e isize::MAX")]
    LengthInvalidates,
    #[error("el mapeo del modelo ORT devolvió una dirección nula")]
    DirectionNull,
    #[error("la política de memoria solicitada requiere Linux")]
    PolicyNoAvailable,
    #[error("mmap del modelo ORT: {0}")]
    Reserve(#[source] io::Error),
    #[error("madvise del modelo ORT: {0}")]
    PagesLarge(#[source] io::Error),
    #[error("mprotect del modelo ORT: {0}")]
    Protection(#[source] io::Error),
    #[error("mlock del modelo ORT: {0}")]
    Lock(#[source] io::Error),
}

/// Owner of a copy of the weights in read-only pages.
pub struct ModelOrtMapped(Region);

impl ModelOrtMapped {
    /// Reads directly into the anonymous mapping and closes the file before handing over the owner.
    /// The producer must publish a complete file before starting the read.
    ///
    /// # Errors
    ///
    /// Rejects special files, invalid lengths, incomplete reads and failures of the chosen policy.
    /// On Linux the success of the huge-page advice indicates the kernel received the request; the
    /// kernel decides which pages back the region.
    pub fn from_file(file_path: &Path, policy: PolicyMemoryOrt) -> Result<Self, ErrorMappingOrt> {
        Self::from_file_with_limit(file_path, policy, u64::MAX)
    }

    /// Opens an immutable copy and rejects the file if it exceeds the byte limit.
    ///
    /// # Errors
    ///
    /// Returns a mapping or length error when the limit is exceeded.
    pub fn from_file_with_limit(
        file_path: &Path,
        policy: PolicyMemoryOrt,
        upper_bound: u64,
    ) -> Result<Self, ErrorMappingOrt> {
        let (file_item, sequence_length) = open_model(file_path, upper_bound)?;
        Self::from_reader(file_item, sequence_length, policy)
    }

    /// Copies a model that is already in memory, to give it the chosen policy.
    ///
    /// # Errors
    ///
    /// Rejects an empty model and failures of the chosen policy.
    pub fn from_bytes(model: &[u8], policy: PolicyMemoryOrt) -> Result<Self, ErrorMappingOrt> {
        Self::from_reader(model, model.len() as u64, policy)
    }

    // Fill a region of this length and apply the policy to it.
    fn from_reader(
        mut source: impl Read,
        sequence_length: u64,
        policy: PolicyMemoryOrt,
    ) -> Result<Self, ErrorMappingOrt> {
        #[cfg(not(target_os = "linux"))]
        if policy != PolicyMemoryOrt::Normal {
            return Err(ErrorMappingOrt::PolicyNoAvailable);
        }
        let mut region = Region::book(sequence_length)?;
        #[cfg(target_os = "linux")]
        if matches!(
            policy,
            PolicyMemoryOrt::PagesLarge | PolicyMemoryOrt::PagesLargeBlocked
        ) {
            region.advise_pages_large()?;
        }
        region.read_from(&mut source)?;
        region.protect()?;
        #[cfg(target_os = "linux")]
        if matches!(
            policy,
            PolicyMemoryOrt::Blocked | PolicyMemoryOrt::PagesLargeBlocked
        ) {
            region.prevent()?;
        }
        Ok(Self(region))
    }

    /// Lends the same immutable region until the loan ends.
    ///
    /// ```compile_fail,E0505
    /// # use ffi_onnxruntime::ModelOrtMapped;
    /// // Keep the mapping alive while its bytes are borrowed.
    /// fn drop_while_borrowed(model: ModelOrtMapped) {
    ///     let weights = model.bytes();
    ///     drop(model);
    ///     std::hint::black_box(weights);
    /// }
    /// ```
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        // SAFETY: own anonymous region, initialized and read-only; the loan prevents munmap.
        unsafe { slice::from_raw_parts(self.0.startup_state, self.0.sequence_length) }
    }
}

fn open_model(file_path: &Path, upper_bound: u64) -> Result<(File, u64), ErrorMappingOrt> {
    let file_item = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(file_path)?;
    let auxiliary_data = file_item.metadata()?;
    if !auxiliary_data.is_file() {
        return Err(ErrorMappingOrt::FileNoRegular);
    }
    if auxiliary_data.len() > upper_bound {
        return Err(ErrorMappingOrt::LengthInvalidates);
    }
    Ok((file_item, auxiliary_data.len()))
}

fn length_validates(sequence_length: u64) -> Result<usize, ErrorMappingOrt> {
    let sequence_length =
        usize::try_from(sequence_length).map_err(|_| ErrorMappingOrt::LengthInvalidates)?;
    if sequence_length == 0 || sequence_length > isize::MAX as usize {
        return Err(ErrorMappingOrt::LengthInvalidates);
    }
    Ok(sequence_length)
}

struct Region {
    startup_state: *mut u8,
    sequence_length: usize,
}

impl Region {
    fn book(sequence_length: u64) -> Result<Self, ErrorMappingOrt> {
        #[cfg(test)]
        test_suite::BOOKED.with(|booked| booked.set(booked.get() + 1));
        let sequence_length = length_validates(sequence_length)?;
        // SAFETY: a new anonymous region is requested, with no fixed address and valid length.
        let startup_state = unsafe {
            libc::mmap(
                ptr::null_mut(),
                sequence_length,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANON,
                -1,
                0,
            )
        };
        if startup_state == libc::MAP_FAILED {
            return Err(ErrorMappingOrt::Reserve(io::Error::last_os_error()));
        }
        let region = Self {
            startup_state: startup_state.cast(),
            sequence_length,
        };
        if region.startup_state.is_null() {
            return Err(ErrorMappingOrt::DirectionNull);
        }
        Ok(region)
    }

    fn read_from(&mut self, source: &mut impl Read) -> Result<(), ErrorMappingOrt> {
        // SAFETY: anonymous mmap delivered zeroed, non-null bytes, with exclusive writable
        // ownership.
        let destination =
            unsafe { slice::from_raw_parts_mut(self.startup_state, self.sequence_length) };
        source.read_exact(destination)?;
        Ok(())
    }

    fn protect(&self) -> Result<(), ErrorMappingOrt> {
        // SAFETY: the entire range remains mapped and the write loan from reading has ended.
        if unsafe {
            libc::mprotect(
                self.startup_state.cast(),
                self.sequence_length,
                libc::PROT_READ,
            )
        } != 0
        {
            return Err(ErrorMappingOrt::Protection(io::Error::last_os_error()));
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn advise_pages_large(&self) -> Result<(), ErrorMappingOrt> {
        // SAFETY: the address is page-aligned and the whole range belongs to the mapping.
        if unsafe {
            libc::madvise(
                self.startup_state.cast(),
                self.sequence_length,
                libc::MADV_HUGEPAGE,
            )
        } != 0
        {
            return Err(ErrorMappingOrt::PagesLarge(io::Error::last_os_error()));
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn prevent(&self) -> Result<(), ErrorMappingOrt> {
        // SAFETY: the region remains readable; the lock is released when this same range is
        // unmapped.
        if unsafe { libc::mlock(self.startup_state.cast(), self.sequence_length) } != 0 {
            return Err(ErrorMappingOrt::Lock(io::Error::last_os_error()));
        }
        Ok(())
    }
}

impl Drop for Region {
    fn drop(&mut self) {
        // SAFETY: we own the original mmap range, even if preparation failed.
        unsafe { libc::munmap(self.startup_state.cast(), self.sequence_length) };
    }
}

#[cfg(test)]
mod test_suite;
