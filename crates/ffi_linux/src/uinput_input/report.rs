//! One change and the end of its report, kept until the kernel takes them.

use rustix::io::Errno;

use super::{
    BYTES_EVENT, BYTES_REPORT, ErrorEmptyingVirtual, REPORT_SYNCHRONIZED, ResultEmptyingVirtual,
    SYNCHRONIZATION_TYPE,
};

#[derive(Debug)]
pub(super) struct ReportPending {
    bytes: [u8; BYTES_REPORT],
    item_position: usize,
    invalidated: bool,
}

impl ReportPending {
    pub(super) const fn new() -> Self {
        Self {
            bytes: [0; BYTES_REPORT],
            item_position: BYTES_REPORT,
            invalidated: false,
        }
    }

    pub(super) const fn there_is_bytes(&self) -> bool {
        self.item_position < BYTES_REPORT
    }

    pub(super) fn enqueue(
        &mut self,
        value_type: u16,
        source_code: u16,
        value: i32,
    ) -> rustix::io::Result<()> {
        if self.there_is_bytes() {
            return Err(Errno::BUSY);
        }
        // Explicit native serialization: it reads no padding and requires no unsafe. timeval is
        // zeroed: uinput assigns the kernel's current instant.
        self.bytes.fill(0);
        self.bytes[16..18].copy_from_slice(&value_type.to_ne_bytes());
        self.bytes[18..20].copy_from_slice(&source_code.to_ne_bytes());
        self.bytes[20..24].copy_from_slice(&value.to_ne_bytes());
        self.bytes[40..42].copy_from_slice(&SYNCHRONIZATION_TYPE.to_ne_bytes());
        self.bytes[42..44].copy_from_slice(&REPORT_SYNCHRONIZED.to_ne_bytes());
        self.item_position = 0;
        Ok(())
    }

    pub(super) fn empty_with(
        &mut self,
        author: impl FnOnce(&[u8]) -> rustix::io::Result<usize>,
    ) -> Result<ResultEmptyingVirtual, ErrorEmptyingVirtual> {
        if self.invalidated {
            return Err(ErrorEmptyingVirtual::OutputInvalidated);
        }
        if !self.there_is_bytes() {
            return Ok(ResultEmptyingVirtual::CompleteItem);
        }
        match author(&self.bytes[self.item_position..]) {
            Ok(0) => {
                self.invalidated = true;
                Err(ErrorEmptyingVirtual::WritingNull)
            }
            Ok(quantity)
                if quantity <= BYTES_REPORT - self.item_position
                    && quantity.is_multiple_of(BYTES_EVENT) =>
            {
                self.item_position += quantity;
                Ok(if self.there_is_bytes() {
                    ResultEmptyingVirtual::Pending
                } else {
                    ResultEmptyingVirtual::CompleteItem
                })
            }
            Ok(quantity) => {
                self.invalidated = true;
                Err(ErrorEmptyingVirtual::AmountInvalidates { quantity })
            }
            Err(Errno::AGAIN | Errno::INTR) => Ok(ResultEmptyingVirtual::Pending),
            Err(error) => Err(ErrorEmptyingVirtual::Platform(error)),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // The inputs of each test are fixed and valid.
mod test_suite {
    use super::super::{StateKeyVirtual, TYPE_KEY, TYPE_RELATIVE, WHEELS};
    use super::*;

    #[test]
    fn serializes_three_states_with_zero_times_and_syn_report() {
        // the numbers are the ones of the kernel
        for (current_status, number) in [
            (StateKeyVirtual::ReleasedResource, 0_i32),
            (StateKeyVirtual::PressedKey, 1),
            (StateKeyVirtual::Repeated, 2),
        ] {
            let mut report = ReportPending::new();
            report
                .enqueue(TYPE_KEY, 767, current_status as i32)
                .unwrap();
            let mut anticipated = [0_u8; BYTES_REPORT];
            anticipated[16..18].copy_from_slice(&1_u16.to_ne_bytes());
            anticipated[18..20].copy_from_slice(&767_u16.to_ne_bytes());
            anticipated[20..24].copy_from_slice(&number.to_ne_bytes());
            assert_eq!(report.bytes, anticipated);
            assert_eq!(report.item_position, 0);
        }
    }

    #[test]
    fn a_turn_of_a_wheel_keeps_its_direction() {
        let mut report = ReportPending::new();
        report.enqueue(TYPE_RELATIVE, WHEELS[1], -1).unwrap();
        assert_eq!(&report.bytes[16..18], &2_u16.to_ne_bytes());
        assert_eq!(&report.bytes[18..20], &6_u16.to_ne_bytes());
        assert_eq!(&report.bytes[20..24], &(-1_i32).to_ne_bytes());
        assert_eq!(report.bytes[40..], [0; 8]);
    }

    #[test]
    fn short_writes_preserve_prefix_and_reject_next_key() {
        let mut report = ReportPending::new();
        report
            .enqueue(TYPE_KEY, 30, StateKeyVirtual::PressedKey as i32)
            .unwrap();
        let original = report.bytes;
        let mut delivered_value = Vec::new();
        for quantity in [24, 24] {
            let item_position = report.item_position;
            let outcome = report
                .empty_with(|bytes| {
                    assert_eq!(bytes, &original[item_position..]);
                    delivered_value.extend_from_slice(&bytes[..quantity]);
                    Ok(quantity)
                })
                .unwrap();
            if outcome == ResultEmptyingVirtual::Pending {
                assert_eq!(
                    report.enqueue(TYPE_KEY, 31, StateKeyVirtual::ReleasedResource as i32),
                    Err(Errno::BUSY)
                );
                assert_eq!(report.bytes, original);
            }
        }
        assert_eq!(delivered_value, original);
        assert!(!report.there_is_bytes());
        report
            .enqueue(TYPE_KEY, 31, StateKeyVirtual::ReleasedResource as i32)
            .unwrap();
        assert_eq!(&report.bytes[18..20], &31_u16.to_ne_bytes());
    }

    #[test]
    fn eagain_eintr_and_errors_preserve_suffix_without_internal_retry() {
        let mut report = ReportPending::new();
        report
            .enqueue(TYPE_KEY, 30, StateKeyVirtual::PressedKey as i32)
            .unwrap();
        assert_eq!(
            report.empty_with(|_| Ok(24)),
            Ok(ResultEmptyingVirtual::Pending)
        );
        for error in [Errno::AGAIN, Errno::INTR, Errno::NODEV] {
            let mut calls = 0;
            let outcome = report.empty_with(|bytes| {
                calls += 1;
                assert_eq!(bytes.len(), 24);
                Err(error)
            });
            assert_eq!(calls, 1);
            assert_eq!(report.item_position, 24);
            assert_eq!(
                outcome,
                if error == Errno::NODEV {
                    Err(ErrorEmptyingVirtual::Platform(error))
                } else {
                    Ok(ResultEmptyingVirtual::Pending)
                }
            );
        }
        assert_eq!(
            report.empty_with(|bytes| Ok(bytes.len())),
            Ok(ResultEmptyingVirtual::CompleteItem)
        );
        assert_eq!(
            report.empty_with(|_| panic!("no debe escribir sin pendiente")),
            Ok(ResultEmptyingVirtual::CompleteItem)
        );
    }

    #[test]
    fn null_or_impossible_write_invalidates_without_midwrite_retry() {
        for quantity in [0, 1, 23, 25, BYTES_REPORT + 1, BYTES_REPORT + BYTES_EVENT] {
            let mut report = ReportPending::new();
            report
                .enqueue(TYPE_KEY, 30, StateKeyVirtual::PressedKey as i32)
                .unwrap();
            let anticipated = if quantity == 0 {
                ErrorEmptyingVirtual::WritingNull
            } else {
                ErrorEmptyingVirtual::AmountInvalidates { quantity }
            };
            assert_eq!(report.empty_with(|_| Ok(quantity)), Err(anticipated));
            assert_eq!(report.item_position, 0);
            assert!(report.there_is_bytes());
            assert_eq!(
                report.enqueue(TYPE_KEY, 31, StateKeyVirtual::ReleasedResource as i32),
                Err(Errno::BUSY)
            );
            assert_eq!(
                report.empty_with(|_| panic!("salida invalidada no escribe")),
                Err(ErrorEmptyingVirtual::OutputInvalidated)
            );
        }
    }

    #[cfg(feature = "measure_allocations")]
    #[test]
    fn serialization_and_drain_do_not_reserve_on_thread() {
        let ((), reservations) = crate::count_reservations(|| {
            let mut report = ReportPending::new();
            report
                .enqueue(TYPE_KEY, 30, StateKeyVirtual::PressedKey as i32)
                .unwrap();
            assert_eq!(
                report.empty_with(|_| Ok(24)),
                Ok(ResultEmptyingVirtual::Pending)
            );
            assert_eq!(
                report.empty_with(|_| Err(Errno::AGAIN)),
                Ok(ResultEmptyingVirtual::Pending)
            );
            assert_eq!(
                report.enqueue(TYPE_KEY, 31, StateKeyVirtual::ReleasedResource as i32),
                Err(Errno::BUSY)
            );
            assert_eq!(
                report.empty_with(|_| Err(Errno::INTR)),
                Ok(ResultEmptyingVirtual::Pending)
            );
            assert_eq!(
                report.empty_with(|bytes| Ok(bytes.len())),
                Ok(ResultEmptyingVirtual::CompleteItem)
            );
        });
        assert_eq!(reservations, 0);
    }
}
