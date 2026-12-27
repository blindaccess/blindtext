//! Synchronous resolution of grabs in the consumer, with persistent virtual presses.
//!
//! The mode applies when each event is processed; changing it does not drain nor reorder an
//! external queue. Does not modify the compositor's captures nor execute commands. The caller must
//! restart tracking on event loss, disconnection or session change.

use domain::{OperatingMode, ReaderCommand};

use crate::keyboard::EventKeyboard;
use crate::modifiers::{ErrorModifiersVirtual, EventWithModifiers, PreparationModifiersReader};
use crate::shortcut_table::TableShortcuts;

/// Event kept together with the mode used to resolve its optional command.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EventResolved {
    pub input_event: EventWithModifiers,
    pub operation_mode: OperatingMode,
    pub reader_command: Option<ReaderCommand>,
}

/// Joins the validated table and the modifier tracker of a single consumer.
#[derive(Debug)]
pub struct ProcessorShortcuts<'a> {
    table: TableShortcuts<'a>,
    modifiers: PreparationModifiersReader,
    operation_mode: OperatingMode,
}

impl<'a> ProcessorShortcuts<'a> {
    /// Receives an already-prepared configuration; installs no captures and reserves no memory.
    #[must_use]
    pub const fn new_item(
        table: TableShortcuts<'a>,
        modifiers: PreparationModifiersReader,
        operation_mode: OperatingMode,
    ) -> Self {
        Self {
            table,
            modifiers,
            operation_mode,
        }
    }

    /// Tracks press and release before resolving the event with the current mode.
    ///
    /// # Errors
    /// Propagates tracking errors without resolving a command for that event.
    pub fn execute_processing(
        &mut self,
        input_event: EventKeyboard,
    ) -> Result<EventResolved, ErrorModifiersVirtual> {
        let input_event = self.modifiers.execute_processing(input_event)?;
        let reader_command = self
            .table
            .resolve_value(self.operation_mode, input_event)
            .or_else(|| {
                (self.operation_mode == OperatingMode::Navigation)
                    .then(|| self.table.resolve_value(OperatingMode::Focus, input_event))
                    .flatten()
            });
        Ok(EventResolved {
            input_event,
            operation_mode: self.operation_mode,
            reader_command,
        })
    }

    /// Changes the mode for the next `procesar` call, keeping held keys.
    ///
    /// Also affects events already waiting in an external queue and not yet processed. Does not
    /// confirm a capture change nor establish a physical reception boundary.
    pub fn change_mode(&mut self, operation_mode: OperatingMode) {
        self.operation_mode = operation_mode;
    }

    /// Mode to be used for the next processed event.
    #[must_use]
    pub const fn operation_mode(&self) -> OperatingMode {
        self.operation_mode
    }

    /// Profile symbols that the caller must capture to track press and release.
    #[must_use]
    pub fn symbols_captured(&self) -> &[u32] {
        self.modifiers.symbols_captured()
    }

    /// Virtual mask after the last successfully processed event.
    #[must_use]
    pub const fn current_items(&self) -> u32 {
        self.modifiers.current_items()
    }

    /// Clears presses after a discontinuity; keeps the table, profile and mode.
    pub fn restart_service(&mut self) {
        self.modifiers.restart_service();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;
    use crate::modifiers::{ProfileKeyboard, prepare_modifiers_reader};
    use crate::shortcut_table::AssociationShortcut;

    const ASSOCIATIONS: [AssociationShortcut; 2] = [
        AssociationShortcut {
            operation_mode: OperatingMode::Focus,
            symbol: 97,
            modifiers_virtual: 1,
            state_xkb: 0x20,
            reader_command: ReaderCommand::GoToTheCharacterNext,
        },
        AssociationShortcut {
            operation_mode: OperatingMode::Navigation,
            symbol: 97,
            modifiers_virtual: 1,
            state_xkb: 0x20,
            reader_command: ReaderCommand::GoTOTheWordNext,
        },
    ];

    fn processor() -> ProcessorShortcuts<'static> {
        ProcessorShortcuts::new_item(
            TableShortcuts::new_instance(&ASSOCIATIONS).unwrap(),
            prepare_modifiers_reader(ProfileKeyboard::Desktop, false, &[]).unwrap(),
            OperatingMode::Focus,
        )
    }

    fn input_event(symbol: u32, source_code: u16, released_resource: bool) -> EventKeyboard {
        EventKeyboard {
            symbol,
            source_code,
            released_resource,
            current_status: 0x20,
            unichar: 0xd800,
        }
    }

    #[test]
    fn preserves_event_and_resolves_press_but_not_release() {
        let mut processor = processor();
        assert_eq!(processor.symbols_captured(), &[0xff63]);
        processor
            .execute_processing(input_event(0xff63, 110, false))
            .unwrap();
        let press = input_event(97, 30, false);
        let solved_state = processor.execute_processing(press).unwrap();
        assert_eq!(solved_state.input_event.input_event, press);
        assert_eq!(solved_state.input_event.modifiers_virtual, 1);
        assert_eq!(solved_state.operation_mode, OperatingMode::Focus);
        assert_eq!(
            solved_state.reader_command,
            Some(ReaderCommand::GoToTheCharacterNext)
        );
        let release = input_event(97, 30, true);
        let solved_state = processor.execute_processing(release).unwrap();
        assert_eq!(solved_state.input_event.input_event, release);
        assert_eq!(solved_state.reader_command, None);
    }

    #[test]
    fn rebinds_same_key_without_releasing_modifier() {
        let mut processor = processor();
        processor
            .execute_processing(input_event(0xff63, 110, false))
            .unwrap();
        let key_button = input_event(97, 30, false);
        // Entries already available before changing mode: they are resolved when consumed.
        let mut pending_items = [key_button; 3].into_iter();
        assert_eq!(
            processor
                .execute_processing(pending_items.next().unwrap())
                .unwrap()
                .reader_command,
            Some(ReaderCommand::GoToTheCharacterNext)
        );
        processor.change_mode(OperatingMode::Navigation);
        let solved_state = processor
            .execute_processing(pending_items.next().unwrap())
            .unwrap();
        assert_eq!(
            solved_state.reader_command,
            Some(ReaderCommand::GoTOTheWordNext)
        );
        assert_eq!(solved_state.operation_mode, OperatingMode::Navigation);
        assert_eq!(processor.current_items(), 1);
        processor.change_mode(OperatingMode::Focus);
        assert_eq!(
            processor
                .execute_processing(pending_items.next().unwrap())
                .unwrap()
                .reader_command,
            Some(ReaderCommand::GoToTheCharacterNext)
        );
        // Release keeps identification by code even if the symbol changes.
        let release = processor
            .execute_processing(input_event(0xffe5, 110, true))
            .unwrap();
        assert_eq!(release.input_event.modifiers_virtual, 0);
        assert_eq!(processor.current_items(), 0);
        assert_eq!(
            processor
                .execute_processing(key_button)
                .unwrap()
                .reader_command,
            None
        );
    }

    #[test]
    fn unassociated_mode_preserves_events_and_presses() {
        let mut processor = processor();
        processor
            .execute_processing(input_event(0xff63, 110, false))
            .unwrap();
        processor.change_mode(OperatingMode::Sleeping);
        let key_button = input_event(97, 30, false);
        let solved_state = processor.execute_processing(key_button).unwrap();
        assert_eq!(solved_state.input_event.input_event, key_button);
        assert_eq!(solved_state.operation_mode, OperatingMode::Sleeping);
        assert_eq!(solved_state.reader_command, None);
        assert_eq!(processor.current_items(), 1);
        processor
            .execute_processing(input_event(0xff63, 110, true))
            .unwrap();
        assert_eq!(processor.current_items(), 0);
    }

    #[test]
    fn explicit_reset_clears_presses_without_changing_mode_or_map() {
        let mut processor = processor();
        processor
            .execute_processing(input_event(0xff63, 110, false))
            .unwrap();
        processor.change_mode(OperatingMode::Navigation);
        processor.restart_service();
        assert_eq!(processor.current_items(), 0);
        assert_eq!(processor.operation_mode(), OperatingMode::Navigation);
        assert_eq!(processor.symbols_captured(), &[0xff63]);
        assert_eq!(
            processor
                .execute_processing(input_event(97, 30, false))
                .unwrap()
                .reader_command,
            None
        );
        processor
            .execute_processing(input_event(0xff63, 110, false))
            .unwrap();
        assert_eq!(
            processor
                .execute_processing(input_event(97, 30, false))
                .unwrap()
                .reader_command,
            Some(ReaderCommand::GoTOTheWordNext)
        );
    }

    #[test]
    fn modifier_error_propagates_without_resolving_command() {
        let mut processor = processor();
        assert_eq!(
            processor.execute_processing(input_event(0xff63, 0, false)),
            Err(ErrorModifiersVirtual::CodeAbsent)
        );
        assert_eq!(processor.current_items(), 0);
    }
}
