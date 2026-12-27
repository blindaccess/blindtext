//! flow of preparing and restoring the session's accessibility keys (f04.005, f04.006).
//!
//! reads, decides with the pure domain rule, writes and returns a receipt to restore. If a write
//! fails, what was already written is undone before reporting the error.

use domain::{
    ChangeSetting, KeySetting, ReasonOmission, RequestSettings, SituacionSettings, decide_settings,
};

use crate::{AutostartOrca, ErrorSettings, SettingsSession};

/// what was written and what was left. With `conservar` the receipt is not restored on exit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackupSettings {
    pub changes: Vec<ChangeSetting>,
    pub skipped_items: Vec<(KeySetting, ReasonOmission)>,
}

/// what happened when restoring a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultRestoration {
    Restored,
    /// something else changed it after writing it: it is not overwritten.
    ChangedPerOther,
    Failure(ErrorSettings),
}

/// Why nothing was prepared, and what happened to each key that had been written by then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedPreparation {
    pub error: ErrorSettings,
    pub restored: Vec<(KeySetting, ResultRestoration)>,
}

/// use case: session accessibility settings.
pub struct SettingsAccessibility<'a, A: SettingsSession, O: AutostartOrca> {
    settings: &'a A,
    orca: &'a O,
}

impl<'a, A: SettingsSession, O: AutostartOrca> SettingsAccessibility<'a, A, O> {
    #[must_use]
    pub const fn new_item(settings: &'a A, orca: &'a O) -> Self {
        Self { settings, orca }
    }

    /// applies what was requested. Does nothing if nothing was requested.
    ///
    /// # Errors
    /// the error of the first write that fails, after undoing the previous ones, with the result of
    /// each one, because a key may keep its new value.
    pub fn prepare(
        &self,
        command_request: RequestSettings,
    ) -> Result<BackupSettings, FailedPreparation> {
        if command_request == RequestSettings::default() {
            return Ok(BackupSettings::default());
        }
        let situacion = SituacionSettings {
            toolkit: self
                .settings
                .read_from(KeySetting::ToolkitAccessibility)
                .ok(),
            screen_reader: self
                .settings
                .read_from(KeySetting::ScreenReaderEnabled)
                .ok(),
            // only matters if the reader was requested.
            orca_would_launch: command_request.screen_reader && self.orca.orca_would_launch(),
        };
        let plan = decide_settings(command_request, situacion);
        let mut made: Vec<ChangeSetting> = Vec::with_capacity(plan.changes.len());
        for change_event in plan.changes {
            if let Err(error) = self
                .settings
                .author(change_event.keycode, change_event.new_item)
            {
                // It may have been written before it failed, so it is also looked at.
                made.push(change_event);
                let restored = self.restore(&BackupSettings {
                    changes: made,
                    skipped_items: Vec::new(),
                });
                return Err(FailedPreparation { error, restored });
            }
            made.push(change_event);
        }
        Ok(BackupSettings {
            changes: made,
            skipped_items: plan.skipped_items,
        })
    }

    /// returns each key to its previous value, in reverse write order: the reader turns off before
    /// `toolkit-accessibility` because gnome-settings-daemon may turn this one off upon seeing that
    /// no reader remains announced. A key that no longer holds what was written is not touched.
    #[must_use]
    pub fn restore(&self, reserve: &BackupSettings) -> Vec<(KeySetting, ResultRestoration)> {
        reserve
            .changes
            .iter()
            .rev()
            .map(|change_event| (change_event.keycode, self.restore_one(*change_event)))
            .collect()
    }

    fn restore_one(&self, change_event: ChangeSetting) -> ResultRestoration {
        match self.settings.read_from(change_event.keycode) {
            Ok(current_item) if current_item != change_event.new_item => {
                ResultRestoration::ChangedPerOther
            }
            Ok(_) => match self
                .settings
                .author(change_event.keycode, change_event.previous)
            {
                Ok(()) => ResultRestoration::Restored,
                Err(error) => ResultRestoration::Failure(error),
            },
            Err(error) => ResultRestoration::Failure(error),
        }
    }
}

#[cfg(test)]
mod test_suite {
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;

    use super::*;

    /// in-memory settings that record each write; `falla_en` makes that key fail.
    struct FalseValue {
        toolkit: RefCell<Option<bool>>,
        screen_reader: RefCell<Option<bool>>,
        writes: RefCell<Vec<(KeySetting, bool)>>,
        reads: Cell<usize>,
        /// The results of the next writes. Without one, a write succeeds.
        fails: RefCell<VecDeque<bool>>,
        /// A write that fails may have changed the value before.
        writes_and_fails: bool,
    }

    impl FalseValue {
        fn con(toolkit: bool, screen_reader: bool) -> Self {
            Self {
                toolkit: RefCell::new(Some(toolkit)),
                screen_reader: RefCell::new(Some(screen_reader)),
                writes: RefCell::new(Vec::new()),
                reads: Cell::new(0),
                fails: RefCell::new(VecDeque::new()),
                writes_and_fails: false,
            }
        }

        fn grid_cell(&self, keycode: KeySetting) -> &RefCell<Option<bool>> {
            match keycode {
                KeySetting::ToolkitAccessibility => &self.toolkit,
                KeySetting::ScreenReaderEnabled => &self.screen_reader,
            }
        }
    }

    impl SettingsSession for FalseValue {
        fn read_from(&self, keycode: KeySetting) -> Result<bool, ErrorSettings> {
            self.reads.set(self.reads.get() + 1);
            (*self.grid_cell(keycode).borrow()).ok_or(ErrorSettings::NoAvailable)
        }

        fn author(&self, keycode: KeySetting, input_value: bool) -> Result<(), ErrorSettings> {
            let fails = self.fails.borrow_mut().pop_front().unwrap_or_default();
            if !fails || self.writes_and_fails {
                *self.grid_cell(keycode).borrow_mut() = Some(input_value);
            }
            if fails {
                return Err(ErrorSettings::Failure);
            }
            self.writes.borrow_mut().push((keycode, input_value));
            Ok(())
        }
    }

    struct Orca(bool);

    impl AutostartOrca for Orca {
        fn orca_would_launch(&self) -> bool {
            self.0
        }
    }

    /// An Orca that must not be looked at.
    struct NoOrca;

    impl AutostartOrca for NoOrca {
        fn orca_would_launch(&self) -> bool {
            panic!("nobody asked for the reader")
        }
    }

    fn ask_for(toolkit: bool, screen_reader: bool, even_with_orca: bool) -> RequestSettings {
        RequestSettings {
            toolkit,
            screen_reader,
            even_with_orca,
        }
    }

    #[test]
    fn without_request_nothing_is_read_or_written() {
        let false_value = FalseValue::con(false, false);
        let use_case = SettingsAccessibility::new_item(&false_value, &NoOrca);
        let reserve = use_case.prepare(RequestSettings::default()).unwrap();
        assert_eq!(reserve, BackupSettings::default());
        assert!(false_value.writes.borrow().is_empty() && false_value.reads.get() == 0);
        use_case.prepare(ask_for(true, false, false)).unwrap();
        assert!(false_value.reads.get() > 0);
    }

    #[test]
    fn writes_requested_values_and_restores_in_reverse_order() {
        let false_value = FalseValue::con(false, false);
        let use_case = SettingsAccessibility::new_item(&false_value, &Orca(false));
        let reserve = use_case.prepare(ask_for(true, true, false)).unwrap();
        assert_eq!(reserve.changes.len(), 2);
        assert_eq!(*false_value.toolkit.borrow(), Some(true));
        assert_eq!(*false_value.screen_reader.borrow(), Some(true));
        let outcome = use_case.restore(&reserve);
        assert_eq!(
            outcome,
            [
                (KeySetting::ScreenReaderEnabled, ResultRestoration::Restored),
                (
                    KeySetting::ToolkitAccessibility,
                    ResultRestoration::Restored
                ),
            ]
        );
        assert_eq!(*false_value.toolkit.borrow(), Some(false));
        assert_eq!(*false_value.screen_reader.borrow(), Some(false));
        let order: Vec<_> = false_value.writes.borrow().iter().map(|e| e.0).collect();
        assert_eq!(
            order,
            [
                KeySetting::ToolkitAccessibility,
                KeySetting::ScreenReaderEnabled,
                KeySetting::ScreenReaderEnabled,
                KeySetting::ToolkitAccessibility,
            ]
        );
    }

    #[test]
    fn reader_does_not_write_when_orca_starts_alone() {
        let false_value = FalseValue::con(false, false);
        let use_case = SettingsAccessibility::new_item(&false_value, &Orca(true));
        let reserve = use_case.prepare(ask_for(false, true, false)).unwrap();
        assert_eq!(reserve.changes.len(), 0);
        assert_eq!(
            reserve.skipped_items,
            [(
                KeySetting::ScreenReaderEnabled,
                ReasonOmission::OrcaWouldLaunch
            )]
        );
        assert_eq!(*false_value.screen_reader.borrow(), Some(false));
    }

    #[test]
    fn write_failure_rolls_back_previous_changes() {
        use KeySetting::{ScreenReaderEnabled, ToolkitAccessibility};
        use ResultRestoration::{ChangedPerOther, Failure, Restored};
        // the second write fails, and then the way back too in the last case
        for (results, writes_and_fails, expected) in [
            (vec![false, true], false, (ChangedPerOther, Restored, false)),
            (vec![false, true], true, (Restored, Restored, false)),
            (
                vec![false, true, true],
                false,
                (ChangedPerOther, Failure(ErrorSettings::Failure), true),
            ),
        ] {
            let mut false_value = FalseValue::con(false, false);
            false_value.writes_and_fails = writes_and_fails;
            *false_value.fails.borrow_mut() = results.into();
            let use_case = SettingsAccessibility::new_item(&false_value, &Orca(false));
            let failed = use_case.prepare(ask_for(true, true, false)).unwrap_err();
            assert_eq!(failed.error, ErrorSettings::Failure);
            let (reader, toolkit, is_left_on) = expected;
            let restored = [
                (ScreenReaderEnabled, reader),
                (ToolkitAccessibility, toolkit),
            ];
            assert_eq!(failed.restored, restored);
            assert_eq!(*false_value.screen_reader.borrow(), Some(false));
            assert_eq!(*false_value.toolkit.borrow(), Some(is_left_on));
        }
    }

    #[test]
    fn restore_does_not_overwrite_key_changed_elsewhere() {
        let false_value = FalseValue::con(false, false);
        let use_case = SettingsAccessibility::new_item(&false_value, &Orca(false));
        let reserve = use_case.prepare(ask_for(true, false, false)).unwrap();
        // otro proceso la vuelve a apagar
        *false_value.toolkit.borrow_mut() = Some(false);
        let before = false_value.writes.borrow().len();
        let outcome = use_case.restore(&reserve);
        assert_eq!(
            outcome,
            [(
                KeySetting::ToolkitAccessibility,
                ResultRestoration::ChangedPerOther
            )]
        );
        assert_eq!(false_value.writes.borrow().len(), before);
    }

    #[test]
    fn unreadable_key_is_not_written() {
        let false_value = FalseValue::con(false, false);
        *false_value.toolkit.borrow_mut() = None;
        let use_case = SettingsAccessibility::new_item(&false_value, &Orca(false));
        let reserve = use_case.prepare(ask_for(true, false, false)).unwrap();
        assert_eq!(reserve.changes.len(), 0);
        assert_eq!(
            reserve.skipped_items,
            [(
                KeySetting::ToolkitAccessibility,
                ReasonOmission::NoCouldRead
            )]
        );
    }
}
