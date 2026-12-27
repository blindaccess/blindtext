//! Opening, raw reading, status and capture of 64-bit Linux `eventN` devices.
//!
//! The detection is a full-keyboard heuristic: `EV_KEY` and codes 1–31. A numeric keypad or a media
//! control does not meet that criterion.

use std::error::Error;
use std::fmt::{Display, Formatter};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use rustix::fs::{FileType, Mode, OFlags, fstat, major, open, openat};
use rustix::io::{Errno, read};
use rustix::ioctl::{IntegerSetter, Setter, Updater, ioctl, opcode};
use rustix::time::ClockId;

mod capabilities;

pub use capabilities::CapabilitiesInput;
use capabilities::query_capabilities;

// UAPI linux/input-event-codes.h: EV_MAX=0x1f, KEY_MAX=0x2ff, EV_KEY=1. EVIOCGBIT delivers a map of
// native unsigned longs: this module requires 64 bits.
const MAX_TYPE_EVENT: u16 = 0x1f;
const MAX_CODE_KEY: u16 = 0x2ff;
const TYPE_KEY: u16 = 1;
const WORDS_KEYS: usize = 12;
const GREATER_INPUT: u32 = 13;
// UAPI linux/input.h: EVIOCSCLOCKID = _IOW('E', 0xa0, int).
const SET_CLOCK: rustix::ioctl::Opcode = opcode::write::<i32>(b'E', 0xa0);
// UAPI linux/input.h: EVIOCGKEY(len) = _IOC(_IOC_READ, 'E', 0x18, len).
const SYNCHRONIZE_KEYS: rustix::ioctl::Opcode = opcode::read::<[u64; WORDS_KEYS]>(b'E', 0x18);
// EVIOCGRAB encodes an int, but evdev interprets the argument as a scalar 0/1.
const CAPTURE_INPUT: rustix::ioctl::Opcode = opcode::write::<i32>(b'E', 0x90);
const BYTES_EVENT: usize = 24;

/// Maximum number of raw events that one `leer` call delivers.
pub const MAX_EVENTS_INPUT: usize = 64;

/// Native fields of 64-bit Linux `input_event`, without interpretation.
///
/// Keeps types, codes, values and timestamps as they arrived, including `SYN_DROPPED`, unknown
/// codes and negative values. It does not directly represent the memory layout of the C structure.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventInputRaw {
    /// Seconds of the clock selected for this descriptor.
    pub seconds: i64,
    /// Received microseconds field, not normalized.
    pub microseconds: i64,
    /// `EV_*` type, even if not yet known to the reader.
    pub value_type: u16,
    /// Code within the type, not translated to keys or symbols.
    pub source_code: u16,
    /// Signed 32-bit value received from the device.
    pub input_value: i32,
}

/// Failure of a raw event read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorReadingInput {
    /// Original error: `EAGAIN` with no data, `EINTR` or `ENODEV`, for example.
    Platform(Errno),
    /// The descriptor returned zero bytes with a non-empty destination.
    End,
    /// An amount was consumed that does not form complete 24-byte events.
    ///
    /// The destination is not modified and the fragment is not hidden. The caller must treat the
    /// stream as lost; no remainder is kept between reads.
    ReadingIncomplete {
        /// Total number of bytes consumed in the failed call.
        bytes: usize,
    },
}

impl Display for ErrorReadingInput {
    fn fmt(&self, value_format: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Platform(error) => write!(value_format, "entrada.evdev.sistema: {error}"),
            Self::End => write!(value_format, "entrada.evdev.fin"),
            Self::ReadingIncomplete { bytes } => {
                write!(value_format, "entrada.evdev.incompleta: {bytes}")
            }
        }
    }
}

impl Error for ErrorReadingInput {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Platform(error) => Some(error),
            Self::End | Self::ReadingIncomplete { .. } => None,
        }
    }
}

/// Snapshot of the `EV_KEY` codes pressed on a device.
///
/// Includes `KEY_*`, `BTN_*`, reserved codes and gaps from 0 to `KEY_MAX` (767), without filtering
/// by capabilities. The maps are native 64-bit Linux words. A state with no bits does not guarantee
/// rest after it is taken. It is only built after a successful synchronization; an ioctl failure
/// leaves the state unknown and never produces an empty or earlier snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateKeysInput {
    keycaps: [u64; WORDS_KEYS],
}

impl StateKeysInput {
    /// Indicates whether this code was pressed when the snapshot was taken.
    ///
    /// Keeps bit zero (`KEY_RESERVED`); codes greater than 767 return `false` without indexing
    /// outside the map.
    #[must_use]
    pub fn is_pressed(&self, source_code: u16) -> bool {
        source_code <= MAX_CODE_KEY && has_bit(&self.keycaps, source_code)
    }

    /// Indicates whether any code was pressed, including the reserved zero.
    #[must_use]
    pub fn there_is_pressed(&self) -> bool {
        self.keycaps.iter().any(|lexical_item| *lexical_item != 0)
    }
}

/// `evdev` descriptor opened read-only, initially without capture.
///
/// The descriptor is non-blocking, is not inherited when running another program, and is closed by
/// RAII. Its borrow allows it to be added to the `epoll` loop.
#[derive(Debug)]
pub struct DeviceInput {
    descriptor: OwnedFd,
    capabilities: CapabilitiesInput,
}

impl DeviceInput {
    /// Opens `/dev/input/event{indice}` and queries its capabilities.
    ///
    /// Does not accept external paths nor follow symbolic links in `/dev`, `input` or `eventN`.
    /// Relative lookups are anchored to directory descriptors; `fstat` validates the node that was
    /// opened, without consulting another path. It does not modify permissions nor request write or
    /// exclusive capture access.
    ///
    /// # Errors
    /// Returns the system error on opening or querying. `ENODEV` indicates that the opened node is
    /// not a character device of the input subsystem. A node with a correct name that does not
    /// implement `evdev` fails in the ioctl.
    pub fn open_resource(item_index: u32) -> rustix::io::Result<Self> {
        let flags_directory = OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let devices = open("/dev", flags_directory, Mode::empty())?;
        let input_entry = openat(&devices, "input", flags_directory, Mode::empty())?;
        let object_name = format!("event{item_index}");
        let descriptor = openat(
            &input_entry,
            object_name.as_str(),
            flags_event(),
            Mode::empty(),
        )?;
        let current_status = fstat(&descriptor)?;
        validate_node(
            FileType::from_raw_mode(current_status.st_mode),
            major(current_status.st_rdev),
        )?;
        let capabilities = query_capabilities(&descriptor)?;
        Ok(Self {
            descriptor,
            capabilities,
        })
    }

    /// Selects `CLOCK_MONOTONIC` for the timestamps of this descriptor.
    ///
    /// It is advisable to call it before consuming events: if the clock changes and there are
    /// pending events, the kernel discards them and queues `SYN_DROPPED`. The selection belongs to
    /// this opening; it does not change the system clock.
    ///
    /// # Errors
    /// Returns the ioctl error without substituting another clock. `ENODEV` indicates a removed
    /// device or a revoked descriptor; `EINVAL` may indicate that the kernel does not implement
    /// this operation.
    pub fn set_clock_monotonic(&self) -> rustix::io::Result<()> {
        let clock = ClockId::Monotonic as i32;
        // SAFETY: FIJAR_RELOJ is EVIOCSCLOCKID and encodes the 4 bytes of a Linux int. The live FD
        // already responded to evdev when opened. Setter owns an i32 that is initialized, aligned
        // and alive during the call; the kernel only reads those 4 bytes and does not retain the
        // pointer.
        unsafe { ioctl(&self.descriptor, Setter::<SET_CLOCK, i32>::new(clock)) }
    }

    /// Synchronizes the key state of this opening via `EVIOCGKEY`.
    ///
    /// Makes a single ioctl with a new 96-byte map on the stack and does not allocate memory in the
    /// process. It is a control operation: the kernel may sleep and allocate memory even if the
    /// descriptor is non-blocking.
    ///
    /// Linux 6.12 copies the device's global state and purges the pending `EV_KEY` events of this
    /// opening under its locks. Other types and `EV_SYN` events may persist; it does not empty the
    /// whole queue. This operation must not be interleaved into the active read and reinjection
    /// path.
    ///
    /// The snapshot does not reflect capabilities, nor does it by itself resolve a race with new
    /// presses, the initial handover or capture. It does not return a saved state, nor does it
    /// interpret that a queue is empty.
    ///
    /// # Errors
    /// Preserves the original `Errno`, including `EIO`, `EINTR`, `ENOMEM` or `ENODEV`. A failure
    /// leaves the state unknown: it does not mean rest. If copying to user space fails after
    /// purging the queue, Linux queues `SYN_DROPPED`; one must also not assume that a failure
    /// preserves the queue.
    pub fn synchronize_state_keys(&self) -> rustix::io::Result<StateKeysInput> {
        let mut current_status = StateKeysInput {
            keycaps: [0; WORDS_KEYS],
        };
        // SAFETY: SINCRONIZAR_TECLAS is EVIOCGKEY(96). The OwnedFd lives during the call. The map
        // [u64; 12] owns exactly the 96 requested bytes, aligned and initialized even if the kernel
        // copies fewer bytes. Updater holds the exclusive mutable borrow; the kernel does not
        // exceed the encoded length nor retain the pointer after the call.
        unsafe {
            ioctl(
                &self.descriptor,
                Updater::<SYNCHRONIZE_KEYS, _>::new(&mut current_status.keycaps),
            )?;
        }
        Ok(current_status)
    }

    /// Reads at most 64 events, without blocking or allocating memory.
    ///
    /// Makes a single `read` call, of up to `destino.len()` events; it only modifies the positions
    /// it delivers. An empty destination returns zero without querying the descriptor or consuming
    /// data. It does not wait for `SYN_REPORT` nor interpret `SYN_DROPPED`: both are delivered like
    /// any other event.
    ///
    /// # Errors
    /// Preserves the original `Errno`, including `EAGAIN` if there is no data yet. Zero bytes is
    /// reported as `Fin`; a read that is not a multiple of 24 returns `LecturaIncompleta`, even if
    /// it contains complete events. On error the destination remains intact.
    pub fn read_from(
        &mut self,
        destination: &mut [EventInputRaw],
    ) -> Result<usize, ErrorReadingInput> {
        if destination.is_empty() {
            return Ok(0);
        }
        let quantity = destination.len().min(MAX_EVENTS_INPUT);
        let mut bytes = [0_u8; BYTES_EVENT * MAX_EVENTS_INPUT];
        let read_values = read(&self.descriptor, &mut bytes[..quantity * BYTES_EVENT])
            .map_err(ErrorReadingInput::Platform)?;
        if read_values == 0 {
            return Err(ErrorReadingInput::End);
        }
        let (events, remainder) = bytes[..read_values].as_chunks::<BYTES_EVENT>();
        if !remainder.is_empty() {
            return Err(ErrorReadingInput::ReadingIncomplete { bytes: read_values });
        }
        for (output_result, input_event) in destination.iter_mut().zip(events) {
            *output_result = decode_event(input_event);
        }
        Ok(events.len())
    }

    /// Takes exclusive capture and transfers this descriptor to a guard.
    ///
    /// While the guard lives, this opening receives input exclusively. The guard attempts to
    /// release it on exit and always closes its descriptor. It does not duplicate the descriptor
    /// nor keep a parallel passive opening.
    ///
    /// # Errors
    /// Returns the `Errno` of `EVIOCGRAB`, for example `EBUSY` if another client has already
    /// captured the device. On error this descriptor is closed.
    pub fn capture_record(self) -> rustix::io::Result<CaptureInput> {
        set_capture(&self.descriptor, true)?;
        Ok(CaptureInput {
            device: self,
            captured_item: true,
        })
    }

    /// Returns the map queried on the same descriptor when it was opened.
    #[must_use]
    pub const fn capabilities(&self) -> &CapabilitiesInput {
        &self.capabilities
    }
}

impl AsFd for DeviceInput {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.descriptor.as_fd()
    }
}

/// Exclusive capture that owns the device and its descriptor.
///
/// `Drop` attempts `EVIOCGRAB(0)` and then closes the descriptor even if the ioctl fails. To
/// observe the release error, `liberar` must be used. As with `OwnedFd`, externally duplicating the
/// descriptor or leaking this guard with `mem::forget` falls outside the RAII closing guarantee.
#[derive(Debug)]
pub struct CaptureInput {
    device: DeviceInput,
    captured_item: bool,
}

impl CaptureInput {
    /// Reads raw events with the same contract as `DispositivoEntrada::leer`.
    ///
    /// # Errors
    /// Returns read failures without converting or hiding them.
    pub fn read_from(
        &mut self,
        destination: &mut [EventInputRaw],
    ) -> Result<usize, ErrorReadingInput> {
        self.device.read_from(destination)
    }

    /// Selects the monotonic clock for the captured opening.
    ///
    /// # Errors
    /// Returns the `Errno` of `EVIOCSCLOCKID`.
    pub fn set_clock_monotonic(&self) -> rustix::io::Result<()> {
        self.device.set_clock_monotonic()
    }

    /// Synchronizes the keys with the effects of [`DispositivoEntrada::sincronizar_estado_teclas`].
    ///
    /// Purges pending `EV_KEY` events of this opening even with capture active. It is a control
    /// operation; it does not replace the safe initial handover.
    ///
    /// # Errors
    /// Preserves the ioctl `Errno`; a failure leaves the state unknown.
    pub fn synchronize_state_keys(&self) -> rustix::io::Result<StateKeysInput> {
        self.device.synchronize_state_keys()
    }

    /// Capabilities queried when opening the captured device.
    #[must_use]
    pub const fn capabilities(&self) -> &CapabilitiesInput {
        self.device.capabilities()
    }

    /// Explicitly releases the capture and closes the guard's descriptor.
    ///
    /// # Errors
    /// Returns the original error of `EVIOCGRAB(0)`. In that case `Drop` tries the release again
    /// before closing; it never returns an open FD.
    pub fn release_resource(mut self) -> rustix::io::Result<()> {
        set_capture(&self.device.descriptor, false)?;
        self.captured_item = false;
        Ok(())
    }
}

impl AsFd for CaptureInput {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.device.as_fd()
    }
}

impl Drop for CaptureInput {
    fn drop(&mut self) {
        if self.captured_item {
            let _ = set_capture(&self.device.descriptor, false);
        }
        // The `DispositivoEntrada` field and its OwnedFd are destroyed even if the ioctl failed;
        // the descriptor is neither transferred nor forgotten.
    }
}

fn decode_event(bytes: &[u8; BYTES_EVENT]) -> EventInputRaw {
    EventInputRaw {
        seconds: i64::from_ne_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]),
        microseconds: i64::from_ne_bytes([
            bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15],
        ]),
        value_type: u16::from_ne_bytes([bytes[16], bytes[17]]),
        source_code: u16::from_ne_bytes([bytes[18], bytes[19]]),
        input_value: i32::from_ne_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]),
    }
}

fn operation_capture(capture_record: bool) -> IntegerSetter<CAPTURE_INPUT> {
    // SAFETY: CAPTURAR_ENTRADA is EVIOCGRAB, whose evdev handler tests whether the third argument
    // is zero without dereferencing it, even though UAPI declares it as _IOW(..., int).
    // `usize::from(bool)` only produces valid 0 or 1.
    unsafe { IntegerSetter::new_usize(usize::from(capture_record)) }
}

fn set_capture(descriptor: &OwnedFd, capture_record: bool) -> rustix::io::Result<()> {
    // SAFETY: OwnedFd keeps the descriptor alive during the call. The EVIOCGRAB opcode and its
    // scalar 0/1 argument are built together; the kernel does not read or write process memory
    // through that argument.
    unsafe { ioctl(descriptor, operation_capture(capture_record)) }
}

fn flags_event() -> OFlags {
    OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NOCTTY
}

fn validate_node(value_type: FileType, number_greater: u32) -> rustix::io::Result<()> {
    if value_type != FileType::CharacterDevice || number_greater != GREATER_INPUT {
        return Err(Errno::NODEV);
    }
    Ok(())
}

fn has_bit(words: &[u64], source_code: u16) -> bool {
    let source_code = usize::from(source_code);
    words
        .get(source_code / 64)
        .is_some_and(|lexical_item| lexical_item & (1_u64 << (source_code % 64)) != 0)
}

#[cfg(test)]
mod test_suite {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;

    use super::capabilities::{QUERY_KEYS, QUERY_TYPES};
    use super::{
        BYTES_EVENT, CAPTURE_INPUT, CapabilitiesInput, CaptureInput, DeviceInput,
        ErrorReadingInput, EventInputRaw, MAX_CODE_KEY, MAX_EVENTS_INPUT, MAX_TYPE_EVENT,
        SET_CLOCK, SYNCHRONIZE_KEYS, StateKeysInput, TYPE_KEY, WORDS_KEYS, decode_event,
        flags_event, has_bit, operation_capture, validate_node,
    };
    use rustix::fs::{FileType, OFlags};
    use rustix::io::Errno;
    use rustix::ioctl::Ioctl;

    fn empty_cells() -> CapabilitiesInput {
        CapabilitiesInput {
            types: [0; 1],
            keycaps: [0; WORDS_KEYS],
            relative: [0; 1],
            absolute: [0; 1],
        }
    }

    // A wheel and a volume control do not make a pointer.
    #[test]
    fn only_the_plane_axes_move_a_pointer() {
        let mut capabilities = empty_cells();
        activate(&mut capabilities.relative, 6);
        activate(&mut capabilities.absolute, 32);
        assert!(!capabilities.moves_pointer());
        activate(&mut capabilities.relative, 1);
        assert!(capabilities.moves_pointer());
    }

    fn activate(words: &mut [u64], source_code: u16) {
        let source_code = usize::from(source_code);
        words[source_code / 64] |= 1_u64 << (source_code % 64);
    }

    // These pairs exercise the reader and the closing with real descriptors, without asserting that
    // a socket is evdev nor simulating success of the capture ioctl.
    fn pair_reading() -> std::io::Result<(DeviceInput, UnixStream)> {
        let (input_entry, witness) = UnixStream::pair()?;
        input_entry.set_nonblocking(true)?;
        witness.set_nonblocking(true)?;
        Ok((
            DeviceInput {
                descriptor: input_entry.into(),
                capabilities: empty_cells(),
            },
            witness,
        ))
    }

    fn bundle_files(input_event: EventInputRaw) -> [u8; BYTES_EVENT] {
        let mut bytes = [0_u8; BYTES_EVENT];
        bytes[0..8].copy_from_slice(&input_event.seconds.to_ne_bytes());
        bytes[8..16].copy_from_slice(&input_event.microseconds.to_ne_bytes());
        bytes[16..18].copy_from_slice(&input_event.value_type.to_ne_bytes());
        bytes[18..20].copy_from_slice(&input_event.source_code.to_ne_bytes());
        bytes[20..24].copy_from_slice(&input_event.input_value.to_ne_bytes());
        bytes
    }

    #[test]
    fn decodes_24_native_bytes_with_all_bits_without_normalization() {
        for anticipated in [
            EventInputRaw {
                seconds: 0x0102_0304_0506_0708,
                microseconds: 0x1112_1314_1516_1718,
                value_type: 0x2122,
                source_code: 0x3132,
                input_value: 0x4142_4344,
            },
            EventInputRaw {
                seconds: i64::MIN,
                microseconds: i64::MAX,
                value_type: u16::MAX,
                source_code: u16::MAX,
                input_value: i32::MIN,
            },
            EventInputRaw {
                seconds: i64::MAX,
                microseconds: -2_000_000,
                value_type: 1,
                source_code: 30,
                input_value: i32::MAX,
            },
        ] {
            assert_eq!(decode_event(&bundle_files(anticipated)), anticipated);
        }
    }

    #[test]
    fn read_preserves_order_unknown_syn_dropped_and_repeats() -> std::io::Result<()> {
        let (mut device, mut producer) = pair_reading()?;
        let events = [
            EventInputRaw {
                seconds: -4,
                microseconds: 999_999,
                value_type: 0,
                source_code: 3, // EV_SYN / SYN_DROPPED: se conserva, no se absorbe.
                input_value: -1,
            },
            EventInputRaw {
                seconds: 12,
                microseconds: 1_000_001,
                value_type: u16::MAX,
                source_code: u16::MAX,
                input_value: i32::MIN,
            },
            EventInputRaw {
                seconds: 12,
                microseconds: 321,
                value_type: 1,
                source_code: 30,
                input_value: 2,
            },
            EventInputRaw::default(), // SYN_REPORT también se entrega.
        ];
        for input_event in events {
            producer.write_all(&bundle_files(input_event))?;
        }
        let mut destination = [EventInputRaw::default(); 3];
        assert_eq!(device.read_from(&mut destination), Ok(3));
        assert_eq!(destination, events[..3]);
        assert_eq!(device.read_from(&mut destination), Ok(1));
        assert_eq!(destination[0], events[3]);
        // Positions outside the second read keep their data.
        assert_eq!(destination[1..], events[1..3]);
        Ok(())
    }

    #[test]
    fn empty_destination_preserves_absent_vs_end() -> std::io::Result<()> {
        let (mut device, mut producer) = pair_reading()?;
        let input_event = EventInputRaw {
            input_value: -39,
            ..EventInputRaw::default()
        };
        producer.write_all(&bundle_files(input_event))?;
        assert_eq!(device.read_from(&mut []), Ok(0));
        let mut destination = [EventInputRaw::default(); 1];
        assert_eq!(device.read_from(&mut destination), Ok(1));
        assert_eq!(destination[0], input_event);
        assert_eq!(
            device.read_from(&mut destination),
            Err(ErrorReadingInput::Platform(Errno::AGAIN))
        );
        assert_eq!(destination[0], input_event);
        assert_eq!(device.read_from(&mut []), Ok(0));
        drop(producer);
        assert_eq!(device.read_from(&mut []), Ok(0));
        assert_eq!(
            device.read_from(&mut destination),
            Err(ErrorReadingInput::End)
        );
        assert_eq!(destination[0], input_event);
        Ok(())
    }

    #[test]
    fn partial_read_does_not_deliver_prefix_or_modify_output() -> std::io::Result<()> {
        let sentinel = EventInputRaw {
            seconds: -123,
            input_value: 789,
            ..EventInputRaw::default()
        };
        for quantity in (1..BYTES_EVENT).chain([25, 47]) {
            let (mut device, mut producer) = pair_reading()?;
            producer.write_all(&[0x5a; 47][..quantity])?;
            let mut destination = [sentinel; 2];
            assert_eq!(
                device.read_from(&mut destination),
                Err(ErrorReadingInput::ReadingIncomplete { bytes: quantity })
            );
            assert_eq!(destination, [sentinel; 2]);
        }
        Ok(())
    }

    #[test]
    fn bounded_batch_does_not_consume_events_past_64() -> std::io::Result<()> {
        let (mut device, mut producer) = pair_reading()?;
        let input_event = EventInputRaw {
            value_type: 1,
            source_code: 20,
            input_value: 1,
            ..EventInputRaw::default()
        };
        let mut bytes = [0_u8; BYTES_EVENT * (MAX_EVENTS_INPUT + 1)];
        for item_position in bytes.as_chunks_mut::<BYTES_EVENT>().0 {
            item_position.copy_from_slice(&bundle_files(input_event));
        }
        producer.write_all(&bytes)?;
        let mut destination = [EventInputRaw::default(); MAX_EVENTS_INPUT + 1];
        assert_eq!(device.read_from(&mut destination), Ok(MAX_EVENTS_INPUT));
        assert_eq!(
            destination[..MAX_EVENTS_INPUT],
            [input_event; MAX_EVENTS_INPUT]
        );
        assert_eq!(destination[MAX_EVENTS_INPUT], EventInputRaw::default());
        assert_eq!(device.read_from(&mut destination), Ok(1));
        assert_eq!(destination[0], input_event);
        Ok(())
    }

    #[test]
    fn capture_passes_zero_and_one_as_scalars_not_int_pointers() {
        let mut release_resource = operation_capture(false);
        let mut capture_record = operation_capture(true);
        assert_eq!(release_resource.opcode(), CAPTURE_INPUT);
        assert_eq!(capture_record.opcode(), CAPTURE_INPUT);
        assert!(release_resource.as_ptr().is_null());
        assert_eq!(capture_record.as_ptr().addr(), 1);
    }

    #[test]
    fn capture_error_closes_consumed_descriptor() -> std::io::Result<()> {
        let (device, mut witness) = pair_reading()?;
        assert!(matches!(device.capture_record(), Err(Errno::NOTTY)));
        assert_eq!(witness.read(&mut [0_u8; 1])?, 0);
        Ok(())
    }

    #[test]
    fn error_and_drop_release_close_even_if_ungrab_fails() -> std::io::Result<()> {
        for explicit_choice in [false, true] {
            let (device, mut witness) = pair_reading()?;
            // The guard is made only to provoke ENOTTY on release; it does not prove having
            // captured an evdev device.
            let guard = CaptureInput {
                device,
                captured_item: true,
            };
            if explicit_choice {
                assert_eq!(guard.release_resource(), Err(Errno::NOTTY));
            } else {
                drop(guard);
            }
            assert_eq!(witness.read(&mut [0_u8; 1])?, 0);
        }
        Ok(())
    }

    #[test]
    fn complete_keyboard_does_not_require_reserved_code() {
        let mut capabilities = empty_cells();
        activate(&mut capabilities.types, TYPE_KEY);
        for source_code in 1..=31 {
            activate(&mut capabilities.keycaps, source_code);
        }
        assert!(capabilities.is_keyboard());
        assert!(!capabilities.supports_key(0));
        for absent in 1..=31 {
            let mut unfinished_state = capabilities.clone();
            unfinished_state.keycaps[0] &= !(1_u64 << absent);
            assert!(!unfinished_state.is_keyboard());
        }
        capabilities.types = [0];
        assert!(!capabilities.is_keyboard());
        assert!(!capabilities.supports_key(1));
    }

    #[test]
    fn mouse_and_media_controls_are_not_full_keyboards() {
        for source_code in [0x110, 0x130, 113, 116] {
            let mut capabilities = empty_cells();
            activate(&mut capabilities.types, TYPE_KEY);
            activate(&mut capabilities.keycaps, source_code);
            assert!(capabilities.supports_key(source_code));
            assert!(!capabilities.is_keyboard());
        }
        assert!(!empty_cells().is_keyboard());
    }

    #[test]
    fn maps_query_bounds_without_overflow() {
        let mut capabilities = empty_cells();
        activate(&mut capabilities.types, TYPE_KEY);
        activate(&mut capabilities.types, MAX_TYPE_EVENT);
        for source_code in [0, 63, 64, MAX_CODE_KEY] {
            activate(&mut capabilities.keycaps, source_code);
            assert!(capabilities.supports_key(source_code));
        }
        assert!(capabilities.supports_type(MAX_TYPE_EVENT));
        assert!(!capabilities.supports_type(MAX_TYPE_EVENT + 1));
        assert!(!capabilities.supports_type(u16::MAX));
        assert!(!capabilities.supports_key(MAX_CODE_KEY + 1));
        assert!(!capabilities.supports_key(u16::MAX));
        assert!(!has_bit(&[], 0));
        assert!(!has_bit(&[0], 64));
    }

    #[test]
    fn empty_state_distinguishes_capabilities_from_keystrokes() {
        let current_status = StateKeysInput {
            keycaps: [0; WORDS_KEYS],
        };
        let mut capabilities = empty_cells();
        activate(&mut capabilities.types, TYPE_KEY);
        activate(&mut capabilities.keycaps, 30);
        assert!(capabilities.supports_key(30));
        assert!(!current_status.is_pressed(30));
        assert!(!current_status.there_is_pressed());
        assert!(!current_status.is_pressed(MAX_CODE_KEY + 1));
        assert!(!current_status.is_pressed(u16::MAX));
    }

    #[test]
    fn state_preserves_every_bit_including_reserved_gaps_and_buttons() {
        // The 768 bits have their own identity; they are not filtered by capabilities.
        for pressed_key in 0..=MAX_CODE_KEY {
            let mut current_status = StateKeysInput {
                keycaps: [0; WORDS_KEYS],
            };
            activate(&mut current_status.keycaps, pressed_key);
            assert!(current_status.there_is_pressed());
            for source_code in 0..=MAX_CODE_KEY {
                assert_eq!(
                    current_status.is_pressed(source_code),
                    source_code == pressed_key
                );
            }
            assert!(!current_status.is_pressed(MAX_CODE_KEY + 1));
            assert!(!current_status.is_pressed(u16::MAX));
        }
    }

    #[test]
    fn synchronization_propagates_typed_error_without_returning_state() -> std::io::Result<()> {
        let (device, _witness) = pair_reading()?;
        // The real socket responds ENOTTY: evdev success is not simulated.
        let outcome: rustix::io::Result<StateKeysInput> = device.synchronize_state_keys();
        assert_eq!(outcome, Err(Errno::NOTTY));
        // The guard is only made to check the same propagation; it does not prove a successful
        // capture nor a real evdev device.
        let guard = CaptureInput {
            device,
            captured_item: true,
        };
        let outcome: rustix::io::Result<StateKeysInput> = guard.synchronize_state_keys();
        assert_eq!(outcome, Err(Errno::NOTTY));
        Ok(())
    }

    #[test]
    fn state_map_covers_key_max_exactly_without_extra_bits() {
        assert_eq!(size_of::<[u64; WORDS_KEYS]>(), 96);
        assert_eq!(size_of::<StateKeysInput>(), 96);
        assert_eq!(WORDS_KEYS * 64, usize::from(MAX_CODE_KEY) + 1);
    }

    #[test]
    fn only_character_device_input_is_allowed() {
        assert_eq!(validate_node(FileType::CharacterDevice, 13), Ok(()));
        for value_type in [
            FileType::RegularFile,
            FileType::Directory,
            FileType::Fifo,
            FileType::Symlink,
        ] {
            assert_eq!(validate_node(value_type, 13), Err(Errno::NODEV));
        }
        assert_eq!(
            validate_node(FileType::CharacterDevice, 1),
            Err(Errno::NODEV)
        );
    }

    #[test]
    fn open_does_not_request_write_access_and_uses_atomic_protections() {
        let option_flags = flags_event();
        assert!(
            !option_flags
                .intersects(OFlags::WRONLY | OFlags::RDWR | OFlags::CREATE | OFlags::TRUNC)
        );
        assert!(
            option_flags
                .contains(OFlags::NONBLOCK | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NOCTTY)
        );
    }

    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    #[test]
    fn ioctl_encodes_maps_and_clock_in_linux_abi() {
        assert_eq!(QUERY_TYPES, 0x8008_4520);
        assert_eq!(QUERY_KEYS, 0x8060_4521);
        assert_eq!(SYNCHRONIZE_KEYS, 0x8060_4518);
        assert_eq!(SET_CLOCK, 0x4004_45a0);
        assert_eq!(CAPTURE_INPUT, 0x4004_4590);
    }
}
