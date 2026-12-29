//! Accumulates received bytes in a borrowed buffer and recognizes complete D-Bus messages.
//!
//! The capacity is chosen by whoever creates the reception. The socket writes directly into the
//! free queue of the buffer with [`Reception::space_free`] and reports how many bytes arrived
//! with [`Reception::confirm`]: it never reads more than fits, so a legal message that follows
//! another in the same read is not rejected for lack of room. Consuming a message only moves a
//! cursor; pending bytes are compacted to the start only when there is not enough room to complete
//! the message in progress. No memory is allocated.

use thiserror::Error;

use crate::faults::ErrorCable;
use crate::masthead::{HeaderFixed, LONG_HEADER_FIXED};

/// State of the first pending message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateReception {
    Incomplete {
        necessary_items: usize,
        available_items: usize,
    },
    CompleteItem {
        length: usize,
    },
    /// The message is larger than the whole buffer: it will never be complete in the reception. Its
    /// header must be read with [`Reception::first_exceeded`] and skipped with
    /// [`Reception::discard_exceeded`].
    Surpassed {
        length: usize,
    },
}

/// Errors when accumulating or consuming messages.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum ErrorReception {
    #[error(transparent)]
    Cable(#[from] ErrorCable),
    #[error("el búfer necesita {necessary} bytes y su capacidad es {buffer_capacity}")]
    CapacityInsufficient {
        necessary: usize,
        buffer_capacity: usize,
    },
    #[error("no hay un mensaje completo para consumir")]
    MessageIncomplete,
}

/// Incremental reception over foreign, preallocated storage.
///
/// Invariant after each `confirm`: `startup_state <= following <= end_point <= buffer_data.len()`, the frames
/// between `startup_state` and `following` have their fixed header validated and complete, and the frame
/// in progress either has fewer than 16 visible bytes, or ends after `end_point`.
pub struct Reception<'a> {
    buffer_data: &'a mut [u8],
    /// First byte of the first pending message.
    startup_state: usize,
    /// End of the valid bytes.
    end_point: usize,
    /// Where the next frame whose header still needs validating begins.
    following: usize,
    /// End of the frame in progress, already validated and still incomplete.
    end_frame: Option<usize>,
    /// Total length of the frame at `following` when it is larger than the buffer. While it exists,
    /// `end_frame` marks the end of its header and no more frames are validated.
    surpassed: Option<usize>,
    /// Bytes of an oversized message still to arrive, which are discarded without being stored.
    bypass: usize,
}

impl<'a> Reception<'a> {
    /// Creates an empty reception over the given buffer.
    #[must_use]
    pub fn new(buffer_data: &'a mut [u8]) -> Self {
        Self {
            buffer_data,
            startup_state: 0,
            end_point: 0,
            following: 0,
            end_frame: None,
            surpassed: None,
            bypass: 0,
        }
    }

    /// Number of bytes accumulated and not yet consumed.
    #[must_use]
    pub const fn long_accumulated(&self) -> usize {
        self.end_point.saturating_sub(self.startup_state)
    }

    /// Bytes accumulated and not yet consumed, exactly as they arrived. Useful for passing what was
    /// left over from authentication to another reception.
    #[must_use]
    pub fn bytes_pending(&self) -> &[u8] {
        self.buffer_data
            .get(self.startup_state..self.end_point)
            .unwrap_or_default()
    }

    /// Free queue of the buffer, where the caller writes what it reads from the socket.
    ///
    /// If it is not enough to complete the header or the message in progress, the pending bytes are
    /// first compacted to the start. The returned length is the maximum that can be read without
    /// losing anything: the read must not ask for more. With the buffer full the result is empty;
    /// complete messages must be consumed before reading again, and an empty buffer must not be
    /// read, because a socket would interpret it as the end of the connection.
    pub fn space_free(&mut self) -> &mut [u8] {
        if self.bypass > 0 {
            // Skipping an oversized message: the buffer is empty and reads no more than what is
            // missing
            let limit = self.bypass.min(self.buffer_data.len());
            return self.buffer_data.get_mut(..limit).unwrap_or_default();
        }
        let pending_queue = self.buffer_data.len().saturating_sub(self.end_point);
        if self.startup_state > 0 && pending_queue < self.missing() {
            self.compact();
        }
        self.buffer_data
            .get_mut(self.end_point..)
            .unwrap_or_default()
    }

    /// Declares that the caller wrote `quantity` bytes at the start of [`Self::space_free`] and
    /// validates each fixed header that is already visible.
    ///
    /// # Errors
    /// Returns `CapacityInsufficient` if `quantity` exceeds the free space or if a message does
    /// not fit in the whole buffer, and the fixed-header errors. If it fails, the reception may
    /// contain bytes of the invalid message: it must be discarded.
    pub fn confirm(&mut self, quantity: usize) -> Result<(), ErrorReception> {
        if self.bypass > 0 {
            if quantity > self.bypass.min(self.buffer_data.len()) {
                return Err(self.error_capacity(quantity));
            }
            self.bypass = self.bypass.saturating_sub(quantity);
            return Ok(());
        }
        let free = self.buffer_data.len().saturating_sub(self.end_point);
        let end_point = self.end_point.saturating_add(quantity);
        if quantity > free {
            return Err(self.error_capacity(end_point));
        }
        self.end_point = end_point;
        self.validate_frames()
    }

    /// Copies one read by frames and validates each header before copying its body.
    ///
    /// For small or test inputs. Fails if `input_entry` does not fit in what remains of the buffer:
    /// with a socket, use [`Self::space_free`] and [`Self::confirm`].
    ///
    /// # Errors
    /// Returns an error if the buffer is not large enough or if a fixed header is invalid. If it
    /// returns an error, the reception may contain part of the input: it must be discarded.
    pub fn attach(&mut self, mut input_entry: &[u8]) -> Result<(), ErrorReception> {
        while !input_entry.is_empty() {
            let quantity = self.missing().min(input_entry.len());
            let origin_state = input_entry
                .get(..quantity)
                .ok_or(ErrorCable::OutsideOfRange {
                    item_position: 0,
                    request: quantity,
                })?;
            let necessary = self.end_point.saturating_add(quantity);
            let buffer_capacity = self.buffer_data.len();
            let destination = self.space_free().get_mut(..quantity).ok_or(
                ErrorReception::CapacityInsufficient {
                    necessary,
                    buffer_capacity,
                },
            )?;
            destination.copy_from_slice(origin_state);
            self.confirm(quantity)?;
            if let Some(length) = self.surpassed {
                // This path copies whole messages: one that does not fit is an error
                return Err(self.error_capacity(length));
            }
            input_entry = input_entry
                .get(quantity..)
                .ok_or(ErrorCable::OutsideOfRange {
                    item_position: quantity,
                    request: 0,
                })?;
        }
        Ok(())
    }

    /// State of the first message, without validating variable fields or the body.
    ///
    /// # Errors
    /// Returns the fixed-header errors.
    pub fn current_status(&self) -> Result<StateReception, ErrorReception> {
        let available_items = self.long_accumulated();
        if available_items < LONG_HEADER_FIXED {
            return Ok(StateReception::Incomplete {
                necessary_items: LONG_HEADER_FIXED,
                available_items,
            });
        }
        let project_data = self
            .buffer_data
            .get(self.startup_state..self.end_point)
            .ok_or(ErrorCable::OutsideOfRange {
                item_position: self.startup_state,
                request: available_items,
            })?;
        let masthead = HeaderFixed::read_from(project_data)?;
        if masthead.long_total > self.buffer_data.len() {
            Ok(StateReception::Surpassed {
                length: masthead.long_total,
            })
        } else if available_items < masthead.long_total {
            Ok(StateReception::Incomplete {
                necessary_items: masthead.long_total,
                available_items,
            })
        } else {
            Ok(StateReception::CompleteItem {
                length: masthead.long_total,
            })
        }
    }

    /// Borrowed view of the first complete message.
    ///
    /// # Errors
    /// Returns the fixed-header errors.
    pub fn first_message(&self) -> Result<Option<&[u8]>, ErrorReception> {
        let StateReception::CompleteItem { length } = self.current_status()? else {
            return Ok(None);
        };
        let end_point = self.startup_state.saturating_add(length);
        self.buffer_data
            .get(self.startup_state..end_point)
            .map(Some)
            .ok_or(
                ErrorCable::OutsideOfRange {
                    item_position: self.startup_state,
                    request: length,
                }
                .into(),
            )
    }

    /// The complete header (fixed part and fields) of the first message when it is larger than the
    /// buffer, with its total length. `None` if the first message fits or if part of the header is
    /// still missing.
    ///
    /// # Errors
    /// Returns the fixed-header errors.
    pub fn first_exceeded(&self) -> Result<Option<(usize, &[u8])>, ErrorReception> {
        let StateReception::Surpassed { length } = self.current_status()? else {
            return Ok(None);
        };
        let project_data = self
            .buffer_data
            .get(self.startup_state..self.end_point)
            .ok_or(ErrorCable::OutsideOfRange {
                item_position: self.startup_state,
                request: length,
            })?;
        let fixed = HeaderFixed::read_from(project_data)?;
        Ok(project_data
            .get(..fixed.start_body)
            .map(|header_state| (length, header_state)))
    }

    /// Whether the header of the first message is larger than the whole buffer.
    ///
    /// # Errors
    /// Returns the fixed-header errors.
    #[cfg(target_os = "linux")]
    pub(crate) fn has_endless_header(&self) -> Result<bool, ErrorReception> {
        let StateReception::Surpassed { .. } = self.current_status()? else {
            return Ok(false);
        };
        let fixed = HeaderFixed::read_from(self.bytes_pending())?;
        Ok(fixed.start_body > self.buffer_data.len())
    }

    /// Forgets the first message, which is larger than the buffer, and the bytes of it that have
    /// already arrived. The ones still missing are discarded when read, without being stored. Does
    /// not reserve memory.
    ///
    /// # Errors
    /// Returns the fixed-header errors or `MessageIncomplete` if the first message is not an
    /// oversized one.
    pub fn discard_exceeded(&mut self) -> Result<(), ErrorReception> {
        let StateReception::Surpassed { length } = self.current_status()? else {
            return Err(ErrorReception::MessageIncomplete);
        };
        // The oversized frame is the last one the buffer could see: nothing comes after it.
        self.bypass = length.saturating_sub(self.long_accumulated());
        self.startup_state = 0;
        self.end_point = 0;
        self.following = 0;
        self.end_frame = None;
        self.surpassed = None;
        Ok(())
    }

    /// Discards the first complete message and keeps the bytes after it.
    ///
    /// Only advances the start cursor: it costs the same with one message as with a thousand
    /// pending.
    ///
    /// # Errors
    /// Returns the fixed-header errors or `MessageIncomplete` if bytes are still missing.
    pub fn consume_first_message(&mut self) -> Result<(), ErrorReception> {
        let StateReception::CompleteItem { length } = self.current_status()? else {
            return Err(ErrorReception::MessageIncomplete);
        };
        self.startup_state = self.startup_state.saturating_add(length);
        if self.startup_state >= self.end_point {
            // Empty: the next message starts again at the start of the buffer, without moving
            // anything.
            self.startup_state = 0;
            self.end_point = 0;
            self.following = 0;
            self.end_frame = None;
        }
        Ok(())
    }

    /// Bytes missing to complete the fixed header or the message in progress. Never zero after
    /// validating the frames.
    fn missing(&self) -> usize {
        match self.end_frame {
            Some(end_frame) => end_frame.saturating_sub(self.end_point),
            None => LONG_HEADER_FIXED.saturating_sub(self.end_point.saturating_sub(self.following)),
        }
    }

    fn compact(&mut self) {
        let displacement = self.startup_state;
        self.buffer_data
            .copy_within(displacement..self.end_point, 0);
        self.end_point = self.end_point.saturating_sub(displacement);
        self.following = self.following.saturating_sub(displacement);
        self.end_frame = self
            .end_frame
            .map(|end_frame| end_frame.saturating_sub(displacement));
        self.startup_state = 0;
    }

    fn validate_frames(&mut self) -> Result<(), ErrorReception> {
        loop {
            if let Some(end_frame) = self.end_frame {
                if self.end_point < end_frame || self.surpassed.is_some() {
                    return Ok(());
                }
                self.following = end_frame;
                self.end_frame = None;
            }
            let end_fixed = self.following.saturating_add(LONG_HEADER_FIXED);
            if self.end_point < end_fixed {
                return Ok(());
            }
            let project_data = self.buffer_data.get(self.following..self.end_point).ok_or(
                ErrorCable::OutsideOfRange {
                    item_position: self.following,
                    request: LONG_HEADER_FIXED,
                },
            )?;
            let masthead = HeaderFixed::read_from(project_data)?;
            // A message that does not fit in the whole buffer is not accumulated: only its header
            // is stored, to know whose it is, and the rest is skipped.
            if masthead.long_total > self.buffer_data.len() {
                self.surpassed = Some(masthead.long_total);
                self.end_frame = Some(self.following.saturating_add(masthead.start_body));
                continue;
            }
            self.end_frame = Some(self.following.saturating_add(masthead.long_total));
        }
    }

    fn error_capacity(&self, necessary: usize) -> ErrorReception {
        ErrorReception::CapacityInsufficient {
            necessary,
            buffer_capacity: self.buffer_data.len(),
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::{ErrorReception, Reception, StateReception};
    use crate::masthead::LONG_HEADER_FIXED;

    fn message_empty() -> [u8; LONG_HEADER_FIXED] {
        [b'l', 1, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]
    }

    fn header_with_body(length: u32) -> [u8; LONG_HEADER_FIXED] {
        let mut masthead = message_empty();
        masthead[4..8].copy_from_slice(&length.to_le_bytes());
        masthead
    }

    fn message_with_body(length: u32) -> Vec<u8> {
        let mut correspondence = header_with_body(length).to_vec();
        correspondence.resize(LONG_HEADER_FIXED + usize::try_from(length).unwrap(), 0);
        correspondence
    }

    #[test]
    fn waits_for_header_and_body_then_exposes_full_view() {
        let correspondence = message_with_body(3);
        let mut storage = [0; 64];
        let mut reception = Reception::new(&mut storage);
        reception.attach(&correspondence[..8]).unwrap();
        assert_eq!(
            reception.current_status().unwrap(),
            StateReception::Incomplete {
                necessary_items: LONG_HEADER_FIXED,
                available_items: 8,
            }
        );
        reception
            .attach(&correspondence[8..LONG_HEADER_FIXED])
            .unwrap();
        assert_eq!(
            reception.current_status().unwrap(),
            StateReception::Incomplete {
                necessary_items: 19,
                available_items: 16,
            }
        );
        reception.attach(&correspondence[16..]).unwrap();
        assert_eq!(
            reception.first_message().unwrap(),
            Some(correspondence.as_slice())
        );
    }

    #[test]
    fn accepts_fragmentation_at_every_offset_and_one_byte_at_a_time() {
        let correspondence = message_with_body(9);
        for cutoff in 0..=correspondence.len() {
            let mut storage = [0; 64];
            let mut reception = Reception::new(&mut storage);
            reception.attach(&correspondence[..cutoff]).unwrap();
            reception.attach(&correspondence[cutoff..]).unwrap();
            assert_eq!(
                reception.first_message().unwrap(),
                Some(correspondence.as_slice())
            );
        }

        let mut storage = [0; 64];
        let mut reception = Reception::new(&mut storage);
        for byte in &correspondence {
            reception.attach(std::slice::from_ref(byte)).unwrap();
        }
        assert_eq!(
            reception.first_message().unwrap(),
            Some(correspondence.as_slice())
        );
    }

    #[test]
    fn consuming_one_message_preserves_next_concatenated_message() {
        let first_element = message_empty();
        let second_item = message_with_body(2);
        let mut joined_items = first_element.to_vec();
        joined_items.extend_from_slice(&second_item);
        let mut storage = [0; 64];
        let mut reception = Reception::new(&mut storage);
        reception.attach(&joined_items).unwrap();
        assert_eq!(
            reception.first_message().unwrap(),
            Some(first_element.as_slice())
        );
        reception.consume_first_message().unwrap();
        assert_eq!(
            reception.first_message().unwrap(),
            Some(second_item.as_slice())
        );
    }

    #[test]
    fn rejects_oversized_first_fixed_header() {
        let masthead = header_with_body(1 << 27);
        let mut storage = [0; LONG_HEADER_FIXED + 8];
        let mut reception = Reception::new(&mut storage);
        assert!(matches!(
            reception.attach(&masthead),
            Err(ErrorReception::Cable(
                crate::faults::ErrorCable::MessageTooMuchLong { .. }
            ))
        ));
        assert_eq!(reception.long_accumulated(), LONG_HEADER_FIXED);
    }

    #[test]
    fn rejects_oversized_second_frame_before_copying_its_body() {
        let first_element = message_empty();
        let second_item = header_with_body(1 << 27);
        let mut reading = first_element.to_vec();
        reading.extend_from_slice(&second_item);
        reading.extend_from_slice(&[0xaa; 8]);
        let mut storage = [0; 64];
        let mut reception = Reception::new(&mut storage);
        assert!(matches!(
            reception.attach(&reading),
            Err(ErrorReception::Cable(
                crate::faults::ErrorCable::MessageTooMuchLong { .. }
            ))
        ));
        assert_eq!(
            reception.long_accumulated(),
            first_element.len() + LONG_HEADER_FIXED
        );
    }

    #[test]
    fn rejects_oversized_reads_without_writing_past_capacity() {
        let mut storage = [0; 8];
        let mut reception = Reception::new(&mut storage);
        assert!(matches!(
            reception.attach(&message_empty()),
            Err(ErrorReception::CapacityInsufficient {
                necessary: 16,
                buffer_capacity: 8
            })
        ));
        assert_eq!(reception.long_accumulated(), 0);
    }

    #[test]
    fn rejects_valid_length_that_exceeds_buffer_when_reading_fixed_header() {
        let masthead = header_with_body(1);
        let mut storage = [0; LONG_HEADER_FIXED];
        let mut reception = Reception::new(&mut storage);
        assert!(matches!(
            reception.attach(&masthead),
            Err(ErrorReception::CapacityInsufficient {
                necessary: 17,
                buffer_capacity: 16
            })
        ));
    }

    /// Simulates `recv` on a socket: writes into the free space without asking for more than fits.
    fn read_of_socket(
        socket: &mut &[u8],
        reception: &mut Reception<'_>,
        reading: usize,
    ) -> Result<usize, ErrorReception> {
        let free = reception.space_free();
        let quantity = free.len().min(reading).min(socket.len());
        free[..quantity].copy_from_slice(&socket[..quantity]);
        *socket = &socket[quantity..];
        reception.confirm(quantity)?;
        Ok(quantity)
    }

    #[test]
    fn valid_message_after_nearly_full_message_does_not_exhaust_capacity() {
        // Scaled-up regression of case 63000 of 64000 plus a read of 4096 in a 65536 buffer: the
        // rest of the first and part of the second do not fit together, and the second is legal.
        let first_element = message_with_body(84);
        let second_item = message_with_body(24);
        assert_eq!((first_element.len(), second_item.len()), (100, 40));
        let mut audio_stream = first_element.clone();
        audio_stream.extend_from_slice(&second_item);
        let mut socket = audio_stream.as_slice();
        let mut storage = [0; 128];
        let mut reception = Reception::new(&mut storage);

        assert_eq!(read_of_socket(&mut socket, &mut reception, 80), Ok(80));
        // The read of 60 would bring 20 of the first and 40 of the second, but only 48 are free.
        assert_eq!(reception.space_free().len(), 48);
        assert_eq!(read_of_socket(&mut socket, &mut reception, 60), Ok(48));
        assert_eq!(
            reception.first_message().unwrap(),
            Some(first_element.as_slice())
        );
        reception.consume_first_message().unwrap();
        // 12 bytes of the second are missing and the free tail is 0: it is compacted and everything
        // fits.
        assert_eq!(read_of_socket(&mut socket, &mut reception, 60), Ok(12));
        assert_eq!(
            reception.first_message().unwrap(),
            Some(second_item.as_slice())
        );
        assert_eq!(socket, []);
    }

    #[test]
    fn append_rejects_oversized_input_without_overwriting() {
        let mut audio_stream = message_with_body(84);
        audio_stream.extend_from_slice(&message_with_body(24));
        let mut storage = [0; 128];
        let mut reception = Reception::new(&mut storage);
        assert!(matches!(
            reception
                .attach(&audio_stream[..60])
                .and_then(|()| reception.attach(&audio_stream[60..])),
            Err(ErrorReception::CapacityInsufficient {
                buffer_capacity: 128,
                ..
            })
        ));
        assert!(reception.long_accumulated() <= 128);
    }

    #[test]
    fn confirming_more_than_free_capacity_is_rejected_without_changes() {
        let mut storage = [0; 32];
        let mut reception = Reception::new(&mut storage);
        assert_eq!(reception.space_free().len(), 32);
        assert_eq!(
            reception.confirm(33),
            Err(ErrorReception::CapacityInsufficient {
                necessary: 33,
                buffer_capacity: 32,
            })
        );
        assert_eq!(reception.long_accumulated(), 0);
    }

    #[test]
    fn confirm_validates_header_as_soon_as_complete() {
        let mut storage = [0; 64];
        let mut reception = Reception::new(&mut storage);
        let masthead = header_with_body(1 << 27);
        reception.space_free()[..LONG_HEADER_FIXED].copy_from_slice(&masthead);
        assert!(matches!(
            reception.confirm(LONG_HEADER_FIXED),
            Err(ErrorReception::Cable(
                crate::faults::ErrorCable::MessageTooMuchLong { .. }
            ))
        ));
    }

    #[test]
    fn consuming_moves_cursor_and_compacts_only_when_space_runs_low() {
        // Regression: before, each consumption moved the whole rest of the buffer to the start.
        let correspondence = message_with_body(24);
        assert_eq!(correspondence.len(), 40);
        let mut audio_stream = Vec::new();
        for _ in 0..3 {
            audio_stream.extend_from_slice(&correspondence);
        }
        let mut storage = [0; 256];
        let mut reception = Reception::new(&mut storage);
        reception.attach(&audio_stream).unwrap();
        assert_eq!(reception.space_free().len(), 136);

        reception.consume_first_message().unwrap();
        reception.consume_first_message().unwrap();
        // The cursor advanced and nothing moved: the free tail is still where it was.
        assert_eq!(reception.long_accumulated(), 40);
        assert_eq!(reception.space_free().len(), 136);
        assert_eq!(
            reception.first_message().unwrap(),
            Some(correspondence.as_slice())
        );

        // With the tail almost full there is no room for another 16-byte header: only then is it
        // compacted.
        let mut taut = [0; 128];
        let mut reception = Reception::new(&mut taut);
        reception.attach(&audio_stream).unwrap();
        reception.consume_first_message().unwrap();
        assert_eq!(reception.long_accumulated(), 80);
        assert_eq!(reception.space_free().len(), 48);
        assert_eq!(
            reception.first_message().unwrap(),
            Some(correspondence.as_slice())
        );
    }

    #[test]
    fn reads_327_200_byte_events_without_dropping_any() {
        // The hot path: many small events in one large read.
        let mut input_event = message_with_body(184);
        assert_eq!(input_event.len(), 200);
        let mut audio_stream = Vec::new();
        for number in 0..327_u32 {
            input_event[8..12].copy_from_slice(&(number + 1).to_le_bytes());
            audio_stream.extend_from_slice(&input_event);
        }
        let mut socket = audio_stream.as_slice();
        let mut storage = vec![0; 65536];
        let mut reception = Reception::new(&mut storage);
        let mut seen_items = 0_u32;
        while !socket.is_empty() || reception.long_accumulated() > 0 {
            let read = read_of_socket(&mut socket, &mut reception, 65536).unwrap();
            let before = seen_items;
            while let Some(correspondence) = reception.first_message().unwrap() {
                seen_items += 1;
                assert_eq!(&correspondence[8..12], &seen_items.to_le_bytes());
                reception.consume_first_message().unwrap();
            }
            assert!(read > 0 || seen_items > before, "no progress");
        }
        assert_eq!(seen_items, 327);
    }

    #[test]
    fn split_header_at_buffer_end_is_compacted_and_completed() {
        let correspondence = message_with_body(8);
        assert_eq!(correspondence.len(), 24);
        let mut audio_stream = correspondence.clone();
        audio_stream.extend_from_slice(&correspondence);
        let mut socket = audio_stream.as_slice();
        let mut storage = [0; 32];
        let mut reception = Reception::new(&mut storage);
        // 24 of the first and 8 of the second's header.
        assert_eq!(read_of_socket(&mut socket, &mut reception, 32), Ok(32));
        reception.consume_first_message().unwrap();
        assert_eq!(reception.first_message().unwrap(), None);
        // The tail is empty, so the 8 bytes of the header must be compacted to continue.
        assert_eq!(read_of_socket(&mut socket, &mut reception, 32), Ok(16));
        assert_eq!(
            reception.first_message().unwrap(),
            Some(correspondence.as_slice())
        );
    }

    /// Header with padding fields: `data_fields` bytes of fields and `message_body` bytes of body.
    fn message_with_fields(data_fields: u32, message_body: u32) -> Vec<u8> {
        let mut correspondence = header_with_body(message_body).to_vec();
        correspondence[12..16].copy_from_slice(&data_fields.to_le_bytes());
        let total = LONG_HEADER_FIXED
            + usize::try_from(data_fields).unwrap().next_multiple_of(8)
            + usize::try_from(message_body).unwrap();
        correspondence.resize(total, 0);
        correspondence
    }

    #[test]
    fn oversized_message_is_skipped_and_next_message_arrives_intact() {
        let large = message_with_fields(8, 300);
        let following = message_with_body(3);
        let mut audio_stream = message_with_body(5);
        audio_stream.extend_from_slice(&large);
        audio_stream.extend_from_slice(&following);
        let mut socket = audio_stream.as_slice();
        let mut storage = [0; 64];
        let mut reception = Reception::new(&mut storage);
        let mut complete_values = Vec::new();
        let mut skipped = 0;
        while !socket.is_empty() || reception.long_accumulated() > 0 {
            let read = read_of_socket(&mut socket, &mut reception, 50).unwrap();
            let before = (complete_values.len(), skipped);
            loop {
                if let Some(bytes) = reception.first_message().unwrap() {
                    complete_values.push(bytes.to_vec());
                    reception.consume_first_message().unwrap();
                } else if let Some((length, header_state)) = reception.first_exceeded().unwrap() {
                    assert_eq!((length, header_state.len()), (large.len(), 24));
                    reception.discard_exceeded().unwrap();
                    skipped += 1;
                } else {
                    break;
                }
            }
            assert!(
                read > 0 || (complete_values.len(), skipped) != before,
                "no progress"
            );
        }
        assert_eq!(skipped, 1);
        assert_eq!(complete_values, [message_with_body(5), following]);
    }

    #[test]
    fn skip_requests_only_missing_bytes_and_stores_nothing() {
        let large = message_with_fields(0, 1000);
        let mut storage = [0; 64];
        let mut reception = Reception::new(&mut storage);
        reception.attach(&large[..LONG_HEADER_FIXED]).ok();
        // The header has arrived: the message is oversized and the buffer does not store it.
        assert!(reception.first_exceeded().unwrap().is_some());
        reception.discard_exceeded().unwrap();
        assert_eq!(reception.long_accumulated(), 0);
        let mut missing = large.len() - LONG_HEADER_FIXED;
        while missing > 0 {
            let free = reception.space_free().len();
            assert!(free > 0, "no room while skipping");
            assert_eq!(free, missing.min(64));
            reception.confirm(free).unwrap();
            missing -= free;
            assert_eq!(reception.long_accumulated(), 0);
        }
        // once the skip ends, it receives normal messages again
        assert_eq!(reception.space_free().len(), 64);
        reception.attach(&message_empty()).unwrap();
        assert_eq!(
            reception.first_message().unwrap(),
            Some(message_empty().as_slice())
        );
    }

    #[test]
    fn overlong_message_with_split_header_waits_for_remaining_fields() {
        let large = message_with_fields(24, 500);
        let mut storage = [0; 64];
        let mut reception = Reception::new(&mut storage);
        let mut socket = &large[..30];
        read_of_socket(&mut socket, &mut reception, 64).unwrap();
        assert_eq!(
            reception.current_status().unwrap(),
            StateReception::Surpassed {
                length: large.len()
            }
        );
        assert_eq!(reception.first_exceeded().unwrap(), None);
        let mut socket = &large[30..44];
        read_of_socket(&mut socket, &mut reception, 64).unwrap();
        let (_, header_state) = reception.first_exceeded().unwrap().unwrap();
        assert_eq!(header_state, &large[..40]);
    }

    #[test]
    fn overlong_message_with_header_too_large_for_buffer_is_an_error() {
        let large = message_with_fields(64, 500);
        let mut storage = [0; 32];
        let mut reception = Reception::new(&mut storage);
        assert!(matches!(
            reception.attach(&large[..LONG_HEADER_FIXED]),
            Err(ErrorReception::CapacityInsufficient {
                buffer_capacity: 32,
                ..
            })
        ));
    }

    #[test]
    fn discard_without_overflow_is_rejected() {
        let mut storage = [0; 64];
        let mut reception = Reception::new(&mut storage);
        reception.attach(&message_empty()).unwrap();
        assert_eq!(
            reception.discard_exceeded(),
            Err(ErrorReception::MessageIncomplete)
        );
        assert_eq!(reception.first_exceeded().unwrap(), None);
    }
}
