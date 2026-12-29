//! The default shortcuts of the reader (f11.015).
//!
//! The monitor delivers all keys, also the captured ones that the application does not see. The same
//! tracking of the reader key serves to capture them and to know the command of each one.

use domain::{OperatingMode, ReaderKey, SHORTCUTS_READER};

use super::ErrorReaderKeys;
use super::modifiers::{
    ErrorModifiersVirtual, PreparationModifiersReader, ProfileKeyboard, prepare_modifiers_reader,
};
use super::shortcut_processor::ProcessorShortcuts;
use super::shortcut_table::{AssociationShortcut, TableShortcuts};

/// The profile of the chosen reader key (decision 0064).
const fn profile_of(key_button: ReaderKey) -> ProfileKeyboard {
    match key_button {
        ReaderKey::Insert => ProfileKeyboard::Desktop,
        ReaderKey::LockUppercase => ProfileKeyboard::Laptop,
        ReaderKey::BothFeminine => ProfileKeyboard::BothMasculine,
    }
}

/// Prepares the tracking of the reader key that the user prefers.
///
/// The Insert of the keypad goes with Insert, but it is captured as a key of its own and never as a
/// modifier of the compositor (decision 0111).
///
/// # Errors
/// The symbols of the profile do not make a valid set, which only a mistake in this table could do.
pub fn track_reader_key(
    key_button: ReaderKey,
) -> Result<PreparationModifiersReader, ErrorModifiersVirtual> {
    prepare_modifiers_reader(
        profile_of(key_button),
        key_button != ReaderKey::LockUppercase,
        &[],
    )
}

/// the default scheme's associations, in a static table for the processor.
static ASSOCIATIONS: [AssociationShortcut; SHORTCUTS_READER.len()] = associations_per_omission();

/// builds the default scheme's associations from the domain table.
const fn associations_per_omission() -> [AssociationShortcut; SHORTCUTS_READER.len()] {
    let empties = AssociationShortcut {
        operation_mode: OperatingMode::Focus,
        symbol: 0,
        modifiers_virtual: 0,
        state_xkb: 0,
        reader_command: domain::ReaderCommand::ExitOfReader,
    };
    let mut associations = [empties; SHORTCUTS_READER.len()];
    let mut item_index = 0;
    while item_index < SHORTCUTS_READER.len() {
        let shortcut = SHORTCUTS_READER[item_index];
        associations[item_index] = AssociationShortcut {
            operation_mode: shortcut.operation_mode,
            symbol: shortcut.symbol,
            modifiers_virtual: shortcut.mask,
            state_xkb: shortcut.state_xkb,
            reader_command: shortcut.reader_command,
        };
        item_index += 1;
    }
    associations
}

/// builds the default scheme processor for the chosen reader key.
///
/// # Errors
/// preparing the reader modifier failed (it should not with the default scheme).
pub fn processor_for(
    key_button: ReaderKey,
) -> Result<ProcessorShortcuts<'static>, ErrorReaderKeys> {
    let preparation = track_reader_key(key_button)?;
    let table = TableShortcuts::new(&ASSOCIATIONS)?;
    Ok(ProcessorShortcuts::new(
        table,
        preparation,
        OperatingMode::Focus,
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use domain::{
        KEY_EXIT, KEY_SAY_ALL, KEY_WHERE_I_AM, KeyEvent, MASK_READER, ReaderCommand, ReaderKey,
    };

    use super::*;

    const LOCK_UPPERCASE: u32 = 0xFFE5;
    const INSERT: u32 = 0xFF63;
    const CODE_CAPS: u16 = 58;
    const CODE_INSERT: u16 = 110;

    fn key_button(released_resource: bool, symbol: u32, source_code: u16) -> KeyEvent {
        KeyEvent {
            released_resource,
            current_status: 0,
            symbol,
            unichar: 0,
            source_code,
        }
    }

    /// presses the reader key, one more key, and releases them; returns the second one's command.
    fn with_reader(
        processor: &mut ProcessorShortcuts<'static>,
        screen_reader: (u32, u16),
        symbol: u32,
    ) -> Option<ReaderCommand> {
        processor
            .execute_processing(key_button(false, screen_reader.0, screen_reader.1))
            .unwrap();
        let solved_state = processor
            .execute_processing(key_button(false, symbol, 99))
            .unwrap();
        processor
            .execute_processing(key_button(true, symbol, 99))
            .unwrap();
        processor
            .execute_processing(key_button(true, screen_reader.0, screen_reader.1))
            .unwrap();
        solved_state.reader_command
    }

    #[test]
    fn each_reader_key_uses_its_profile() {
        assert_eq!(profile_of(ReaderKey::Insert), ProfileKeyboard::Desktop);
        assert_eq!(
            profile_of(ReaderKey::LockUppercase),
            ProfileKeyboard::Laptop
        );
        assert_eq!(
            profile_of(ReaderKey::BothFeminine),
            ProfileKeyboard::BothMasculine
        );
    }

    #[test]
    fn caps_lock_triggers_same_shortcuts_as_insert() {
        let mut laptop = processor_for(ReaderKey::LockUppercase).unwrap();
        let caps = (LOCK_UPPERCASE, CODE_CAPS);
        assert_eq!(
            with_reader(&mut laptop, caps, KEY_SAY_ALL),
            Some(ReaderCommand::SayAllFromThePosition)
        );
        assert_eq!(
            with_reader(&mut laptop, caps, KEY_WHERE_I_AM),
            Some(ReaderCommand::WhereIAmBasic)
        );
        assert_eq!(
            with_reader(&mut laptop, caps, KEY_EXIT),
            Some(ReaderCommand::ExitOfReader)
        );
        // the arrow alone, with the key already released, triggers nothing
        assert_eq!(
            laptop
                .execute_processing(key_button(false, KEY_SAY_ALL, 99))
                .unwrap()
                .reader_command,
            None
        );
    }

    #[test]
    fn each_profile_ignores_the_other_profile_key() {
        let mut desktop = processor_for(ReaderKey::Insert).unwrap();
        assert_eq!(
            with_reader(&mut desktop, (LOCK_UPPERCASE, CODE_CAPS), KEY_SAY_ALL),
            None
        );
        let mut laptop = processor_for(ReaderKey::LockUppercase).unwrap();
        assert_eq!(
            with_reader(&mut laptop, (INSERT, CODE_INSERT), KEY_SAY_ALL),
            None
        );
    }

    #[test]
    fn both_profile_accepts_both_keys() {
        let mut both = processor_for(ReaderKey::BothFeminine).unwrap();
        for screen_reader in [(LOCK_UPPERCASE, CODE_CAPS), (INSERT, CODE_INSERT)] {
            assert_eq!(
                with_reader(&mut both, screen_reader, KEY_SAY_ALL),
                Some(ReaderCommand::SayAllFromThePosition)
            );
        }
    }

    #[test]
    fn single_tap_does_not_leave_modifier_stuck() {
        let mut laptop = processor_for(ReaderKey::LockUppercase).unwrap();
        let cramped = laptop
            .execute_processing(key_button(false, LOCK_UPPERCASE, CODE_CAPS))
            .unwrap();
        assert_eq!(cramped.reader_command, None);
        assert_eq!(laptop.current_items(), MASK_READER);
        let released_control = laptop
            .execute_processing(key_button(true, LOCK_UPPERCASE, CODE_CAPS))
            .unwrap();
        assert_eq!(released_control.reader_command, None);
        assert_eq!(laptop.current_items(), 0);
        // the arrow that comes after, without the reader key, is not a shortcut
        assert_eq!(
            laptop
                .execute_processing(key_button(false, KEY_SAY_ALL, 99))
                .unwrap()
                .reader_command,
            None
        );
    }
}
