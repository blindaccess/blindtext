//! Own virtual keyboard through the uinput UAPI, on 64-bit Linux.
//!
//! Creation and destruction belong to this descriptor; a physical keyboard is never opened or
//! captured. The output keeps a single key and its report close until the caller explicitly
//! completes the write.

use std::error::Error;
use std::fmt::{Display, Formatter};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use rustix::fs::{FileType, Mode, OFlags, fstat, major, minor, open, openat};
use rustix::io::{Errno, write};
use rustix::ioctl::{NoArg, Setter, Updater, ioctl, opcode};

mod capabilities;
mod report;
use capabilities::configure_capabilities;
use report::ReportPending;

// include/uapi/linux/{uinput,input,input-event-codes}.h, Linux v6.12.
const MAX_NAME: usize = 80;
const MAX_SYSNAME: usize = 64;
const MAX_CODE_KEY: u16 = 0x2ff;
const WORDS_KEYS: usize = 12;
const TYPE_KEY: u16 = 1;
const TYPE_RELATIVE: u16 = 2;
/// The vertical wheel and the horizontal one.
const WHEELS: [u16; 2] = [0x08, 0x06];
const TYPE_SINCRONIZACION: u16 = 0;
const REPORT_SYNCHRONIZED: u16 = 0;
// input_event: timeval of two 64-bit integers, u16, u16 and i32.
const BYTES_EVENT: usize = 24;
const BYTES_REPORT: usize = 2 * BYTES_EVENT;
const MAKE: rustix::ioctl::Opcode = opcode::none(b'U', 1);
const DESTROY: rustix::ioctl::Opcode = opcode::none(b'U', 2);
const CONFIGURE: rustix::ioctl::Opcode = opcode::write::<ConfigurationUapi>(b'U', 3);
const QUERY_SYSNAME: rustix::ioctl::Opcode = opcode::read::<[u8; MAX_SYSNAME]>(b'U', 44);

/// Representation of `struct input_id`, without padding or pointers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
struct IdentityUapi {
    bus: u16,
    manufacturer: u16,
    product: u16,
    version: u16,
}

/// Representation of `struct uinput_setup`, with all its bytes initialized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
struct ConfigurationUapi {
    identity: IdentityUapi,
    object_name: [u8; MAX_NAME],
    max_effects: u32,
}

/// Full name and explicit set of keys, validated before opening I/O.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigurationKeyboardVirtual {
    configuration: ConfigurationUapi,
    keycaps: [u64; WORDS_KEYS],
    wheels: bool,
}

impl ConfigurationKeyboardVirtual {
    /// Prepares a `BUS_VIRTUAL` keyboard, without side effects or automatic repeat.
    ///
    /// The name keeps its UTF-8 bytes: from 1 to 79 are accepted, without NUL or control
    /// characters. Codes must be unique, non-empty and within `1..=KEY_MAX`; no implicit key is
    /// added.
    ///
    /// # Errors
    /// Returns `EINVAL` for invalid names or lists. Never truncates data.
    pub fn new_instance(object_name: &str, codes: &[u16]) -> rustix::io::Result<Self> {
        if object_name.is_empty()
            || object_name.len() >= MAX_NAME
            || object_name.chars().any(char::is_control)
            || codes.is_empty()
        {
            return Err(Errno::INVAL);
        }
        let mut keycaps = [0_u64; WORDS_KEYS];
        for &source_code in codes {
            if !(1..=MAX_CODE_KEY).contains(&source_code) || has_key(&keycaps, source_code) {
                return Err(Errno::INVAL);
            }
            let item_index = usize::from(source_code);
            keycaps[item_index / 64] |= 1_u64 << (item_index % 64);
        }
        let mut configuration = ConfigurationUapi {
            identity: IdentityUapi {
                bus: 0x06, // BUS_VIRTUAL.
                manufacturer: 0,
                product: 0,
                version: 1,
            },
            object_name: [0; MAX_NAME],
            max_effects: 0,
        };
        configuration.object_name[..object_name.len()].copy_from_slice(object_name.as_bytes());
        Ok(Self {
            configuration,
            keycaps,
            wheels: false,
        })
    }

    /// Adds both wheels, as some keyboards have. No axis moves a pointer.
    #[must_use]
    pub const fn with_wheels(mut self) -> Self {
        self.wheels = true;
        self
    }

    /// Indicates whether the explicit list contains this code.
    #[must_use]
    pub fn supports_key(&self, source_code: u16) -> bool {
        has_key(&self.keycaps, source_code)
    }
}

/// Values accepted by `EV_KEY`; no other integers are accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum StateKeyVirtual {
    /// The key was released.
    ReleasedResource = 0,
    /// The key was pressed.
    PressedKey = 1,
    /// Repeat explicitly reported by the caller.
    Repeated = 2,
}

/// State of the report after a single write attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultEmptyingVirtual {
    /// No quedan bytes pendientes.
    CompleteItem,
    /// A suffix remains; the caller must flush it again later.
    Pending,
}

/// Cause of an output failure; impossible results require closing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorEmptyingVirtual {
    /// Error from the single write call; the pending suffix is kept.
    Platform(Errno),
    /// write consumed nothing: output invalidated until the keyboard is released.
    WritingNull,
    /// Result greater than the suffix or not a multiple of `input_event` (24 bytes).
    AmountInvalidates {
        /// Count reported by write; it is not added to the cursor.
        quantity: usize,
    },
    /// A previous call already invalidated the output; no I/O was done again.
    OutputInvalidated,
}

impl Display for ErrorEmptyingVirtual {
    fn fmt(&self, value_format: &mut Formatter<'_>) -> std::fmt::Result {
        // Technical diagnostic; presentacion must translate it through messages.
        write!(value_format, "{self:?}")
    }
}

impl Error for ErrorEmptyingVirtual {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Platform(error) => Some(error),
            _ => None,
        }
    }
}

/// A virtual keyboard and the bounded output of its non-blocking descriptor.
#[derive(Debug)]
pub struct KeyboardVirtual {
    descriptor: OwnedFd,
    created_item: bool,
    sysname: String,
    keycaps: [u64; WORDS_KEYS],
    wheels: bool,
    pending: ReportPending,
}

impl KeyboardVirtual {
    /// Opens `/dev/uinput`, declares the capabilities and creates the own device.
    ///
    /// The directories and the node are opened without following links. The opened descriptor is
    /// validated as misc device `10:223`. There is no external path, no physical capture, no wait
    /// for udev detection and no permission change. The consumer must wait for detection outside
    /// this module.
    ///
    /// # Errors
    /// Returns the open or ioctl error. `ENODEV` indicates a different node; `EINVAL` indicates an
    /// unexpected sysname or that the kernel rejected the setup. A failure after creation destroys
    /// and closes the own device.
    pub fn make(configuration: &ConfigurationKeyboardVirtual) -> rustix::io::Result<Self> {
        let directory = open(
            "/dev",
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
            Mode::empty(),
        )?;
        let descriptor = openat(&directory, "uinput", flags_uinput(), Mode::empty())?;
        let current_status = fstat(&descriptor)?;
        validate_node(
            FileType::from_raw_mode(current_status.st_mode),
            major(current_status.st_rdev),
            minor(current_status.st_rdev),
        )?;
        configure_capabilities(&descriptor, configuration)?;
        // SAFETY: CONFIGURAR is UI_DEV_SETUP and the FD is uinput 10:223. ConfiguracionUapi has the
        // 92-byte C layout, fully initialized and without pointers; Setter keeps it alive and
        // aligned. The kernel only reads these bytes and does not retain their address.
        unsafe {
            ioctl(
                &descriptor,
                Setter::<CONFIGURE, _>::new(configuration.configuration),
            )?;
        }
        // SAFETY: CREAR is UI_DEV_CREATE with no argument. It applies only to the own uinput
        // descriptor already configured; it does not access memory.
        unsafe { ioctl(&descriptor, NoArg::<MAKE>::new())? };
        // The guard exists before querying: every later error goes through Drop.
        let mut keyboard = Self {
            descriptor,
            created_item: true,
            sysname: String::new(),
            keycaps: configuration.keycaps,
            wheels: configuration.wheels,
            pending: ReportPending::new_item(),
        };
        keyboard.sysname = query_sysname(&keyboard.descriptor)?;
        Ok(keyboard)
    }

    /// Exact name returned by `UI_GET_SYSNAME`, for example `input42`.
    ///
    /// Allows locating only its own node under `/sys/devices/virtual/input/`.
    #[must_use]
    pub fn sysname(&self) -> &str {
        &self.sysname
    }

    /// Indicates whether this code was declared when the keyboard was created.
    #[must_use]
    pub fn supports_key(&self, source_code: u16) -> bool {
        has_key(&self.keycaps, source_code)
    }

    /// Keeps one key followed by `SYN_REPORT`, without performing I/O or allocating.
    ///
    /// # Errors
    /// `EBUSY` if previous output still remains; `EINVAL` if the code was not declared. In both
    /// cases the previous report stays intact.
    pub fn enqueue_key(
        &mut self,
        source_code: u16,
        current_status: StateKeyVirtual,
    ) -> rustix::io::Result<()> {
        if self.pending.there_is_bytes() {
            return Err(Errno::BUSY);
        }
        if !self.supports_key(source_code) {
            return Err(Errno::INVAL);
        }
        self.pending
            .enqueue(TYPE_KEY, source_code, current_status as i32)
    }

    /// Keeps one turn of a wheel followed by `SYN_REPORT`, without any I/O.
    ///
    /// # Errors
    /// `EBUSY` if the previous report is still pending, `EINVAL` without that wheel.
    pub fn enqueue_turn(&mut self, source_code: u16, amount: i32) -> rustix::io::Result<()> {
        if self.pending.there_is_bytes() {
            return Err(Errno::BUSY);
        }
        if !self.wheels || !WHEELS.contains(&source_code) {
            return Err(Errno::INVAL);
        }
        self.pending.enqueue(TYPE_RELATIVE, source_code, amount)
    }

    /// Makes at most one `write` and keeps exactly the unsent suffix.
    ///
    /// `EAGAIN` and `EINTR` leave the report pending for another turn. It does not retry within the
    /// call, wait or poll. The uinput kernel always announces writability in poll; the caller must
    /// bound its own retries.
    ///
    /// # Errors
    /// System errors keep the suffix. A null write or an impossible count permanently invalidates
    /// the output: no other key is accepted and nothing is written again. The caller must release
    /// the keyboard.
    pub fn empty_pending(&mut self) -> Result<ResultEmptyingVirtual, ErrorEmptyingVirtual> {
        let descriptor = &self.descriptor;
        self.pending.empty_with(|bytes| write(descriptor, bytes))
    }

    /// Indicates whether the report must be completed before another key is accepted.
    #[must_use]
    pub const fn has_pending(&self) -> bool {
        self.pending.there_is_bytes()
    }

    /// Destroys the own device and closes the descriptor even on error.
    ///
    /// Does not attempt to flush output on close. Closing uinput also destroys its device if the
    /// ioctl fails; it does not depend on the sysname to destroy it.
    ///
    /// # Errors
    /// Returns the error of the single `UI_DEV_DESTROY` attempt.
    pub fn release_resource(mut self) -> rustix::io::Result<()> {
        self.created_item = false;
        destroy_value(&self.descriptor)
    }
}

impl AsFd for KeyboardVirtual {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.descriptor.as_fd()
    }
}

impl Drop for KeyboardVirtual {
    fn drop(&mut self) {
        if self.created_item {
            self.created_item = false;
            // A single attempt: OwnedFd closes even if the ioctl is interrupted.
            let _ = destroy_value(&self.descriptor);
        }
    }
}

fn destroy_value(descriptor: &OwnedFd) -> rustix::io::Result<()> {
    // SAFETY: DESTRUIR is UI_DEV_DESTROY with no argument. This FD belongs to this instance; uinput
    // destroys only its file->private_data and does not access user memory. No other input nodes
    // are operated on.
    unsafe { ioctl(descriptor, NoArg::<DESTROY>::new()) }
}

fn flags_uinput() -> OFlags {
    OFlags::WRONLY | OFlags::NONBLOCK | OFlags::CLOEXEC | OFlags::NOFOLLOW
}

fn validate_node(
    value_type: FileType,
    number_greater: u32,
    number_lesser: u32,
) -> rustix::io::Result<()> {
    if value_type != FileType::CharacterDevice || number_greater != 10 || number_lesser != 223 {
        return Err(Errno::NODEV);
    }
    Ok(())
}

fn has_key(keycaps: &[u64; WORDS_KEYS], source_code: u16) -> bool {
    if !(1..=MAX_CODE_KEY).contains(&source_code) {
        return false;
    }
    let item_index = usize::from(source_code);
    keycaps[item_index / 64] & (1_u64 << (item_index % 64)) != 0
}

fn query_sysname(descriptor: &OwnedFd) -> rustix::io::Result<String> {
    let mut object_name = [0_u8; MAX_SYSNAME];
    // SAFETY: CONSULTAR_SYSNAME is UI_GET_SYSNAME(64). The initialized output array has exactly 64
    // bytes, stays alive and is exclusively lent during the call. The kernel does not retain the
    // pointer; Updater allows partial writes without assuming another value was initialized.
    unsafe {
        ioctl(
            descriptor,
            Updater::<QUERY_SYSNAME, _>::new(&mut object_name),
        )?;
    }
    Ok(validate_sysname(&object_name)?.to_owned())
}

fn validate_sysname(object_name: &[u8; MAX_SYSNAME]) -> rustix::io::Result<&str> {
    let end_point = object_name
        .iter()
        .position(|&byte| byte == 0)
        .ok_or(Errno::INVAL)?;
    // The kernel forces NUL even when truncating: rejecting the last byte avoids accepting a
    // possibly truncated result. inputN uses an int counter.
    if end_point <= 5
        || end_point >= MAX_SYSNAME - 1
        || !object_name[..end_point].starts_with(b"input")
        || !object_name[5..end_point].iter().all(u8::is_ascii_digit)
    {
        return Err(Errno::INVAL);
    }
    std::str::from_utf8(&object_name[..end_point]).map_err(|_| Errno::INVAL)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // Las entradas válidas son datos fijos de cada prueba.
mod test_suite {
    use super::*;

    #[test]
    fn boundary_name_is_kept_whole_and_config_has_no_padding() {
        let object_name = "a".repeat(79);
        let configuration =
            ConfigurationKeyboardVirtual::new_instance(&object_name, &[1, 31, 64, 767]).unwrap();
        assert_eq!(
            &configuration.configuration.object_name[..79],
            object_name.as_bytes()
        );
        assert_eq!(configuration.configuration.object_name[79], 0);
        assert_eq!(std::mem::size_of::<IdentityUapi>(), 8);
        assert_eq!(std::mem::size_of::<ConfigurationUapi>(), 92);
        assert_eq!(std::mem::align_of::<ConfigurationUapi>(), 4);
        assert_eq!(std::mem::offset_of!(ConfigurationUapi, object_name), 8);
        assert_eq!(std::mem::offset_of!(ConfigurationUapi, max_effects), 88);
        assert_eq!(configuration.configuration.identity.bus, 0x06);
        assert_eq!(configuration.configuration.max_effects, 0);
        for source_code in [1, 31, 64, 767] {
            assert!(configuration.supports_key(source_code));
        }
        for source_code in [0, 2, 63, 768, u16::MAX] {
            assert!(!configuration.supports_key(source_code));
        }
    }

    #[test]
    fn invalid_names_and_capacities_are_not_truncated_or_adjusted() {
        for object_name in ["", "nombre\0oculto", "nombre\n", "nombre\u{7f}"] {
            assert_eq!(
                ConfigurationKeyboardVirtual::new_instance(object_name, &[30]),
                Err(Errno::INVAL)
            );
        }
        for object_name in ["a".repeat(80), "ñ".repeat(40)] {
            assert_eq!(
                ConfigurationKeyboardVirtual::new_instance(&object_name, &[30]),
                Err(Errno::INVAL)
            );
        }
        assert!(ConfigurationKeyboardVirtual::new_instance("Teclado ñ", &[30]).is_ok());
        for codes in [
            &[][..],
            &[0][..],
            &[768][..],
            &[u16::MAX][..],
            &[30, 30][..],
        ] {
            assert_eq!(
                ConfigurationKeyboardVirtual::new_instance("Prueba", codes),
                Err(Errno::INVAL)
            );
        }
    }

    #[test]
    fn node_and_flags_allow_only_nonblocking_uinput_writes() {
        assert_eq!(
            flags_uinput(),
            OFlags::WRONLY | OFlags::NONBLOCK | OFlags::CLOEXEC | OFlags::NOFOLLOW
        );
        assert_eq!(validate_node(FileType::CharacterDevice, 10, 223), Ok(()));
        for (value_type, greater, lesser) in [
            (FileType::RegularFile, 10, 223),
            (FileType::Symlink, 10, 223),
            (FileType::CharacterDevice, 13, 223),
            (FileType::CharacterDevice, 10, 224),
        ] {
            assert_eq!(
                validate_node(value_type, greater, lesser),
                Err(Errno::NODEV)
            );
        }
    }

    #[test]
    fn exact_sysname_requires_prefix_digits_and_terminator_without_truncation() {
        let mut object_name = [0_u8; MAX_SYSNAME];
        object_name[..15].copy_from_slice(b"input2147483647");
        assert_eq!(validate_sysname(&object_name), Ok("input2147483647"));
        for invalid_value in ["", "input", "event42", "input../2", "input42/x", "input-2"] {
            let mut object_name = [0_u8; MAX_SYSNAME];
            object_name[..invalid_value.len()].copy_from_slice(invalid_value.as_bytes());
            assert_eq!(validate_sysname(&object_name), Err(Errno::INVAL));
        }
        let mut truncated_value = [b'1'; MAX_SYSNAME];
        truncated_value[..5].copy_from_slice(b"input");
        assert_eq!(validate_sysname(&truncated_value), Err(Errno::INVAL));
        truncated_value[MAX_SYSNAME - 1] = 0;
        assert_eq!(validate_sysname(&truncated_value), Err(Errno::INVAL));
    }

    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    #[test]
    fn opcodes_match_linux_uapi() {
        assert_eq!(MAKE, 0x5501);
        assert_eq!(DESTROY, 0x5502);
        assert_eq!(CONFIGURE, 0x405c_5503);
        assert_eq!(QUERY_SYSNAME, 0x8040_552c);
    }
}
