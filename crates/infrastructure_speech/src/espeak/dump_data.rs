//! Diagnostic dump of the PCM that the worker delivers, in order, off by default.
//!
//! With `BLINDTEXT_VOLCAR_VOZ=RUTA` the worker saves the samples it publishes, order by order, to
//! PATH.pcm (i16 little endian, a single sequence) and the index to PATH.txt (`order id start
//! samples`). Useful for seeing exactly where the zeros of a presentation fall.
//!
//! The buffer is reserved when the engine starts and the worker only copies: there are no
//! allocations on the voice path. If the buffer fills up, dumping stops and this is noted.

use std::env;
use std::ffi::OsString;
use std::fs::{self, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use ffi_linux::{check_replaceable, replace_private};

/// Samples that fit in the dump (about three minutes at 22,050 Hz).
const CAPACITY: usize = 4_000_000;
/// How long another reader that writes its dump in the same place is waited for.
const LONGEST_TURN: Duration = Duration::from_secs(10);
/// Orders that fit in the index, far more than anybody hears in that time.
const ORDERS: usize = 65_536;

/// A dumped order: number, first sample and count.
struct OrderDumped {
    id: u64,
    startup_state: usize,
    samples: usize,
}

/// The dump buffer and its index.
pub(super) struct Dump {
    destination: PathBuf,
    samples: Vec<i16>,
    orders: Vec<OrderDumped>,
    truncated_value: bool,
}

impl Dump {
    /// Prepares the dump if `BLINDTEXT_VOLCAR_VOZ` has a path; otherwise, it dumps nothing.
    pub(super) fn from_environment() -> Option<Self> {
        let destination = destination_of(env::var_os("BLINDTEXT_VOLCAR_VOZ")?)?;
        let mut samples = Vec::new();
        samples.try_reserve_exact(CAPACITY).ok()?;
        let mut orders = Vec::new();
        orders.try_reserve_exact(ORDERS).ok()?;
        Some(Self {
            destination,
            samples,
            orders,
            truncated_value: false,
        })
    }

    /// Copies a published block of an order.
    pub(super) fn push_block(&mut self, id: u64, samples: &[f32]) {
        for sample in samples {
            // Each sample was divided by this same power of two, so nothing is lost.
            #[allow(clippy::cast_possible_truncation)]
            self.push_item(id, (sample * 32_768.0) as i16);
        }
    }

    /// Copies a published sample of the order. Once the buffer or the index is full it stops copying, because
    /// this thread may not take more memory.
    fn push_item(&mut self, id: u64, demonstration: i16) {
        let is_new = self.orders.last().is_none_or(|order| order.id != id);
        self.truncated_value |= self.samples.len() == self.samples.capacity()
            || is_new && self.orders.len() == self.orders.capacity();
        if self.truncated_value {
            return;
        }
        if is_new {
            self.orders.push(OrderDumped {
                id,
                startup_state: self.samples.len(),
                samples: 0,
            });
        }
        self.samples.push(demonstration);
        if let Some(order) = self.orders.last_mut() {
            order.samples += 1;
        }
    }

    /// Writes the PCM and the index; the worker calls it when finished.
    pub(super) fn shut(self) -> io::Result<()> {
        self.publish(replace_private)
    }

    // Put both files in their places with this way of replacing one.
    fn publish(self, replace: impl Fn(&Path, &[u8]) -> io::Result<()>) -> io::Result<()> {
        // Both places are looked at before any of them changes. A file with another name keeps its
        // contents, because the new ones go in a file of their own.
        let pcm = suffixed(&self.destination, ".pcm");
        let index = suffixed(&self.destination, ".txt");
        check_replaceable(&pcm)?;
        check_replaceable(&index)?;
        // another reader with the same place puts both of its files before these ones, or after them
        let _turn = take_turn(&suffixed(&self.destination, ".lock"))?;
        let mut bytes = Vec::with_capacity(self.samples.len() * 2);
        for demonstration in &self.samples {
            bytes.extend_from_slice(&demonstration.to_le_bytes());
        }
        let mut index_text = Vec::new();
        self.write_index(&mut index_text)?;
        // an index of other samples would tell the wrong places
        if let Err(error) = fs::remove_file(&index)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error);
        }
        replace(&pcm, &bytes)?;
        replace(&index, &index_text)
    }

    // Say where the samples of each order are.
    fn write_index(&self, output: &mut impl Write) -> io::Result<()> {
        writeln!(output, "orden id inicio muestras")?;
        for order in &self.orders {
            writeln!(
                output,
                "orden {} {} {}",
                order.id, order.startup_state, order.samples
            )?;
        }
        writeln!(
            output,
            "total {} truncado {}",
            self.samples.len(),
            self.truncated_value
        )
    }
}

// Wait for whoever is writing in the same place, but not for ever.
fn take_turn(path: &Path) -> io::Result<fs::File> {
    let lock = ffi_linux::open_private(path)?;
    let limit = Instant::now() + LONGEST_TURN;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(TryLockError::WouldBlock) if Instant::now() < limit => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => return Err(error.into()),
        }
    }
}

// The place of the dump. Without a name of its own, both files would be hidden ones of that folder.
fn destination_of(value: OsString) -> Option<PathBuf> {
    let has_name = !value.is_empty() && !value.as_encoded_bytes().ends_with(b"/");
    has_name.then(|| PathBuf::from(value))
}

// Add a suffix to the whole name, whatever dots it already has.
fn suffixed(destination: &Path, suffix: &str) -> PathBuf {
    let mut name = destination.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    // An empty dump with room for so many samples and orders.
    fn empty_dump(destination: PathBuf, samples: usize, orders: usize) -> Dump {
        Dump {
            destination,
            samples: Vec::with_capacity(samples),
            orders: Vec::with_capacity(orders),
            truncated_value: false,
        }
    }

    // Short orders fill the index first, and a long one the samples. None of them takes more memory.
    #[test]
    fn a_full_dump_stops_without_more_memory() {
        for (samples, orders, kept) in [(64, 3, 3), (2, 8, 2)] {
            let mut dump = empty_dump(PathBuf::new(), samples, orders);
            let room = |dump: &Dump| (dump.samples.capacity(), dump.orders.capacity());
            let before = room(&dump);
            for id in 1..=100 {
                dump.push_block(id, &[0.5]);
            }
            assert_eq!(room(&dump), before);
            assert_eq!((dump.samples.len(), dump.orders.len()), (kept, kept));
            let indexed: usize = dump.orders.iter().map(|order| order.samples).sum();
            assert!(dump.truncated_value && indexed == kept);
        }
    }

    fn dump_in(destination: PathBuf) -> Dump {
        let mut dump = empty_dump(destination, 64, 8);
        dump.push_block(7, &[0.5, -1.0, 0.0]);
        dump.push_block(8, &[i16::MAX.into()].map(|sample: f32| sample / 32_768.0));
        dump
    }

    // The files are only for the user, and have the samples as they were published.
    #[test]
    fn a_dump_is_private_and_exact() {
        let folder = tempfile::tempdir().unwrap();
        let base = folder.path().join("voice");
        dump_in(base.clone()).shut().unwrap();
        let pcm = base.with_extension("pcm");
        let expected = [16_384_i16, i16::MIN, 0, i16::MAX]
            .map(i16::to_le_bytes)
            .concat();
        assert_eq!(fs::read(&pcm).unwrap(), expected);
        assert_eq!(
            fs::metadata(&pcm).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let index = fs::read_to_string(base.with_extension("txt")).unwrap();
        assert!(index.contains("orden 7 0 3\n") && index.contains("orden 8 3 1\n"));
    }

    // Captures that differ only after a dot keep files of their own and touch no other.
    #[test]
    fn a_dot_in_the_name_is_part_of_it() {
        let folder = tempfile::tempdir().unwrap();
        let others = ["session.txt", "session.pcm"].map(|name| folder.path().join(name));
        for path in &others {
            fs::write(path, "kept").unwrap();
        }
        for name in ["session.1", "session.2"] {
            dump_in(folder.path().join(name)).shut().unwrap();
        }
        for name in [
            "session.1.pcm",
            "session.1.txt",
            "session.2.pcm",
            "session.2.txt",
        ] {
            assert!(folder.path().join(name).exists(), "{name}");
        }
        for path in others {
            assert_eq!(fs::read(path).unwrap(), b"kept");
        }
    }

    // An empty variable asks for nothing, and neither does a folder.
    #[test]
    fn a_dump_needs_the_name_of_a_file() {
        for value in ["", "/", "/tmp/"] {
            assert_eq!(destination_of(value.into()), None);
        }
        let place = destination_of("/tmp/voice".into());
        assert_eq!(place, Some(PathBuf::from("/tmp/voice")));
    }

    // Another name of a document keeps its contents, and nobody else can read the new ones.
    #[test]
    fn a_dump_leaves_the_other_name_of_a_file() {
        for suffix in ["pcm", "txt"] {
            let folder = tempfile::tempdir().unwrap();
            let base = folder.path().join("voice");
            let document = folder.path().join("document");
            fs::write(&document, "kept").unwrap();
            fs::set_permissions(&document, fs::Permissions::from_mode(0o644)).unwrap();
            let place = base.with_extension(suffix);
            fs::hard_link(&document, &place).unwrap();
            dump_in(base).shut().unwrap();
            assert_eq!(fs::read(&document).unwrap(), b"kept");
            assert_ne!(fs::read(&place).unwrap(), b"kept");
            let mode = fs::metadata(&place).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    // If the new samples cannot be written, no index of the ones before stays beside them.
    #[test]
    fn an_old_index_does_not_stay_with_new_samples() {
        let folder = tempfile::tempdir().unwrap();
        let base = folder.path().join("voice");
        dump_in(base.clone()).shut().unwrap();
        let index = base.with_extension("txt");
        let pcm = base.with_extension("pcm");
        let before = fs::read(&pcm).unwrap();
        let mut dump = dump_in(base);
        dump.push_block(9, &[0.25]);
        let failed = dump.publish(|path, bytes| {
            if path.extension().is_some_and(|name| name == "txt") {
                return Err(io::ErrorKind::StorageFull.into());
            }
            replace_private(path, bytes)
        });
        assert!(failed.is_err());
        assert_ne!(fs::read(&pcm).unwrap(), before);
        assert!(!index.exists());
    }

    // Another reader ends while the first one is between its two files, and the pair is of only one of them.
    #[test]
    fn two_dumps_at_once_do_not_mix_their_files() {
        let folder = tempfile::tempdir().unwrap();
        let base = folder.path().join("voice");
        let (ended, end) = std::sync::mpsc::channel();
        let second = base.clone();
        let first = dump_in(base.clone());
        first
            .publish(|path, bytes| {
                replace_private(path, bytes)?;
                if path.extension().is_some_and(|name| name == "pcm") {
                    let (second, ended) = (second.clone(), ended.clone());
                    thread::spawn(move || {
                        let mut dump = empty_dump(second, 64, 8);
                        dump.push_block(1, &[0.25; 9]);
                        ended.send(dump.shut().is_ok())
                    });
                    // it has all the time to go in between, if nothing holds it
                    let early = end.recv_timeout(Duration::from_millis(200));
                    assert!(early.is_err(), "the other dump went in between");
                }
                Ok(())
            })
            .unwrap();
        assert_eq!(end.recv_timeout(Duration::from_secs(20)), Ok(true));
        let samples = fs::read(base.with_extension("pcm")).unwrap().len() / 2;
        let index = fs::read_to_string(base.with_extension("txt")).unwrap();
        assert_eq!(samples, 9);
        assert!(index.contains("orden 1 0 9\n") && index.contains("total 9 "));
    }

    // A pipe without a reader does not hold the end of the reader, nor empties the other file.
    #[test]
    fn a_pipe_in_the_place_of_a_file_is_refused() {
        for (pipe, other) in [("pcm", "txt"), ("txt", "pcm")] {
            let folder = tempfile::tempdir().unwrap();
            let base = folder.path().join("voice");
            let status = std::process::Command::new("mkfifo")
                .arg(base.with_extension(pipe))
                .status()
                .unwrap();
            assert!(status.success());
            fs::write(base.with_extension(other), "kept").unwrap();
            assert!(dump_in(base.clone()).shut().is_err());
            assert_eq!(fs::read(base.with_extension(other)).unwrap(), b"kept");
        }
    }
}
