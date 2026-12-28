//! the reader's default shortcuts, with the names of their actions.
//!
//! The scheme is similar to NVDA's, the one most users know: with the reader key held, the down
//! arrow reads everything from the position, Tab says where I am, and q closes the reader. The
//! reader key is Insert on a desktop and Caps Lock on a laptop; here only the virtual mask that
//! both share is declared, not the physical key.
//!
//! The table lives in the domain and not in the loop so that it can be configurable later: the
//! command line or a preferences file can replace it without touching the run.

use crate::{
    LiveRegionNavigation, NavigationDirection, OperatingMode, ReaderCommand, StructuralElement,
};

/// keysym of the down arrow.
pub const KEY_SAY_ALL: u32 = 0xFF54;
/// keysym of the Tab key.
pub const KEY_WHERE_I_AM: u32 = 0xFF09;
const KEY_ATTRIBUTES_OF_CHARACTER: u32 = 0x66;
const FLAT_AUDIT_KEY: u32 = 0x72;
const AUDIT_LINE_KEY: u32 = 0xFF57;
const REVIEW_TO_FOCUS_KEY: u32 = 0x67;
const FOCUS_TO_REVIEW_KEY: u32 = 0x68;
const KEY_TITLE: u32 = 0x74;
const KEY_CLIPBOARD: u32 = 0x63;
const KEY_STATUS_BAR: u32 = 0x62;
const KEY_DEFAULT_BUTTON: u32 = 0x65;
const KEY_LINK: u32 = 0x6B;
const KEY_SELECTION: u32 = 0x73;
const KEY_SIZE_POSITION: u32 = 0x70;
const KEY_SAY_ALL_FORWARD: u32 = 0xFF53;
const KEY_SAY_ALL_BACKWARD: u32 = 0xFF51;
const KEY_KEYBOARD_LOCKS: u32 = 0xFFC5;
const KEY_TIME: u32 = 0xFFC9;
const KEY_BATTERY: u32 = 0x61;
const KEY_USAGE: u32 = 0x75;
const KEY_VOICE: u32 = 0x30;
const KEY_ACTIONS: u32 = 0x6F;
const KEY_NOTIFICATION_LIST: u32 = 0x6C;
const KEY_LATEST_NOTIFICATION: u32 = 0x6E;
const KEY_PREVIOUS_NOTIFICATION: u32 = 0x6A;
const KEY_NEXT_NOTIFICATION: u32 = 0x6D;
const KEY_PREVIOUS_ACTION: u32 = 0xFFC2;
const KEY_NEXT_ACTION: u32 = 0xFFC3;
const KEY_EXECUTE_ACTION: u32 = 0xFF0D;
const KEY_WEB_NAVIGATION: u32 = 0x20;
/// keysym of the lowercase q.
pub const KEY_EXIT: u32 = 0x71;
/// virtual mask of the reader modifier: set by the follower of Insert and Caps Lock.
pub const MASK_READER: u32 = 1;

/// a default scheme shortcut: the mode, the key that goes with the reader modifier, and the action
/// it triggers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShortcutReader {
    pub operation_mode: OperatingMode,
    pub symbol: u32,
    pub mask: u32,
    pub state_xkb: u32,
    pub reader_command: ReaderCommand,
}

// Review commands share the reader modifier.
const fn review_shortcut(symbol: u32, reader_command: ReaderCommand) -> ShortcutReader {
    ShortcutReader {
        operation_mode: OperatingMode::Focus,
        symbol,
        mask: MASK_READER,
        state_xkb: 0,
        reader_command,
    }
}

// Plain arrows move the web cursor in browse mode.
const fn navigation_shortcut(symbol: u32, reader_command: ReaderCommand) -> ShortcutReader {
    ShortcutReader {
        operation_mode: OperatingMode::Navigation,
        symbol,
        mask: 0,
        state_xkb: 0,
        reader_command,
    }
}

// Use the letter alone to advance and Shift to go back.
const fn structural_shortcut(
    element: StructuralElement,
    letter: u8,
    previous: bool,
) -> ShortcutReader {
    let (symbol, state_xkb, direction_value) = if previous {
        (
            letter.to_ascii_uppercase(),
            1,
            NavigationDirection::Previous,
        )
    } else {
        (letter, 0, NavigationDirection::Next)
    };
    ShortcutReader {
        state_xkb,
        ..navigation_shortcut(
            symbol as u32,
            ReaderCommand::NavigateElementStructural {
                element,
                direction_value,
            },
        )
    }
}

impl ReaderCommand {
    /// Whether holding its key repeats it. Any other command answers once for each press.
    #[must_use]
    pub const fn accepts_repetition(self) -> bool {
        matches!(
            self,
            Self::LinePrevious
                | Self::LineNext
                | Self::WordPrevious
                | Self::WordNext
                | Self::CharacterPrevious
                | Self::CharacterNext
                | Self::NavigateElementStructural { .. }
                | Self::SayAllForward
                | Self::SayAllBackward
                | Self::SiblingPrevious
                | Self::SiblingNext
                | Self::RaiseToTheParent
                | Self::LowerToTheFirstChild
                | Self::CellOfUp
                | Self::SearchReviewNext
                | Self::SearchReviewPrevious
                | Self::MovePerRegionsLive(
                    LiveRegionNavigation::Previous | LiveRegionNavigation::Next
                )
                | Self::ReadTheNotificationPrevious
                | Self::ReadTheNotificationNext
                | Self::SelectPreviousObjectAction
                | Self::SelectNextObjectAction
        )
    }
}

/// the reader's default scheme.
pub const SHORTCUTS_READER: &[ShortcutReader] = &[
    review_shortcut(KEY_SAY_ALL, ReaderCommand::SayAllFromThePosition),
    review_shortcut(KEY_WHERE_I_AM, ReaderCommand::WhereIAmBasic),
    review_shortcut(
        KEY_ATTRIBUTES_OF_CHARACTER,
        ReaderCommand::ReadAttributesOfCharacter,
    ),
    review_shortcut(FLAT_AUDIT_KEY, ReaderCommand::ToggleTheReviewFlat),
    review_shortcut(AUDIT_LINE_KEY, ReaderCommand::ReadLineCurrent),
    review_shortcut(REVIEW_TO_FOCUS_KEY, ReaderCommand::CarryTheReviewToTheFocus),
    review_shortcut(FOCUS_TO_REVIEW_KEY, ReaderCommand::CarryTheFocusTOTheReview),
    review_shortcut(b'd' as u32, ReaderCommand::ToggleTheModeSleeping),
    review_shortcut(0xFF08, ReaderCommand::PassNextKey),
    review_shortcut(0xFFBE, ReaderCommand::ReadTheObjectCurrent),
    review_shortcut(0xFFBF, ReaderCommand::RaiseToTheParent),
    review_shortcut(0xFFC0, ReaderCommand::LowerToTheFirstChild),
    review_shortcut(0xFFC1, ReaderCommand::SiblingPrevious),
    review_shortcut(0xFFC4, ReaderCommand::SiblingNext),
    review_shortcut(0xFFC7, ReaderCommand::Activate),
    review_shortcut(0xFFC8, ReaderCommand::ToggleTheNavigationOfTables),
    review_shortcut(0xFFC6, ReaderCommand::ToggleReadCellORRow),
    review_shortcut(
        b'v' as u32,
        ReaderCommand::MovePerRegionsLive(LiveRegionNavigation::Last),
    ),
    review_shortcut(
        b',' as u32,
        ReaderCommand::MovePerRegionsLive(LiveRegionNavigation::Previous),
    ),
    review_shortcut(
        b'.' as u32,
        ReaderCommand::MovePerRegionsLive(LiveRegionNavigation::Next),
    ),
    review_shortcut(0xFF55, ReaderCommand::ReadTableHeaders),
    review_shortcut(0xFF56, ReaderCommand::SetColumnHeadersRow),
    review_shortcut(0xFF50, ReaderCommand::SetRowHeadersColumn),
    review_shortcut(0xFF52, ReaderCommand::CellOfUp),
    review_shortcut(b'z' as u32, ReaderCommand::SearchReviewClipboard),
    review_shortcut(b'w' as u32, ReaderCommand::SearchReviewNext),
    review_shortcut(b'i' as u32, ReaderCommand::SearchReviewPrevious),
    review_shortcut(b'x' as u32, ReaderCommand::CopyItReviewed),
    review_shortcut(b'y' as u32, ReaderCommand::AppendItReviewedToTheClipboard),
    review_shortcut(b'7' as u32, ReaderCommand::LinePrevious),
    review_shortcut(b'9' as u32, ReaderCommand::LineNext),
    review_shortcut(b'4' as u32, ReaderCommand::WordPrevious),
    review_shortcut(b'5' as u32, ReaderCommand::ReadWordCurrent),
    review_shortcut(b'6' as u32, ReaderCommand::WordNext),
    review_shortcut(b'1' as u32, ReaderCommand::CharacterPrevious),
    review_shortcut(b'2' as u32, ReaderCommand::ReadCharacterCurrent),
    review_shortcut(b'3' as u32, ReaderCommand::CharacterNext),
    review_shortcut(
        KEY_WEB_NAVIGATION,
        ReaderCommand::ToggleModeNavigationANDModeFocus,
    ),
    navigation_shortcut(0xFF51, ReaderCommand::CharacterPrevious),
    navigation_shortcut(0xFF52, ReaderCommand::LinePrevious),
    navigation_shortcut(0xFF53, ReaderCommand::CharacterNext),
    navigation_shortcut(0xFF54, ReaderCommand::LineNext),
    structural_shortcut(StructuralElement::Title, b'h', false),
    structural_shortcut(StructuralElement::Title, b'h', true),
    structural_shortcut(StructuralElement::Link, b'k', false),
    structural_shortcut(StructuralElement::Link, b'k', true),
    structural_shortcut(StructuralElement::FieldOfForm, b'f', false),
    structural_shortcut(StructuralElement::FieldOfForm, b'f', true),
    structural_shortcut(StructuralElement::Grid, b't', false),
    structural_shortcut(StructuralElement::Grid, b't', true),
    navigation_shortcut(
        b'o' as u32,
        ReaderCommand::ShowListStructural(StructuralElement::Title),
    ),
    review_shortcut(KEY_TITLE, ReaderCommand::ReadTheTitle),
    review_shortcut(KEY_CLIPBOARD, ReaderCommand::ReadTheContentOfClipboard),
    review_shortcut(KEY_STATUS_BAR, ReaderCommand::ReadTheBarOfState),
    review_shortcut(KEY_DEFAULT_BUTTON, ReaderCommand::ReadTheButtonPerDefault),
    review_shortcut(KEY_LINK, ReaderCommand::ReadTheLinkCurrent),
    review_shortcut(KEY_SELECTION, ReaderCommand::ReadTheSelectionCurrent),
    review_shortcut(KEY_SIZE_POSITION, ReaderCommand::SaySizeANDPosition),
    review_shortcut(KEY_SAY_ALL_FORWARD, ReaderCommand::SayAllForward),
    review_shortcut(KEY_SAY_ALL_BACKWARD, ReaderCommand::SayAllBackward),
    review_shortcut(KEY_KEYBOARD_LOCKS, ReaderCommand::SayTheStateOfTheModifiers),
    review_shortcut(KEY_TIME, ReaderCommand::SayTheTime),
    review_shortcut(KEY_BATTERY, ReaderCommand::SayTheStateOfTheBattery),
    review_shortcut(KEY_USAGE, ReaderCommand::SayUseOfCpuANDMemory),
    review_shortcut(KEY_VOICE, ReaderCommand::ChangeOfVoice),
    review_shortcut(KEY_ACTIONS, ReaderCommand::ShowTheListOfActionsOfObject),
    review_shortcut(
        KEY_NOTIFICATION_LIST,
        ReaderCommand::ShowTheListOfNotifications,
    ),
    review_shortcut(
        KEY_LATEST_NOTIFICATION,
        ReaderCommand::ReadTheLastNotification,
    ),
    review_shortcut(
        KEY_PREVIOUS_NOTIFICATION,
        ReaderCommand::ReadTheNotificationPrevious,
    ),
    review_shortcut(
        KEY_NEXT_NOTIFICATION,
        ReaderCommand::ReadTheNotificationNext,
    ),
    review_shortcut(
        KEY_PREVIOUS_ACTION,
        ReaderCommand::SelectPreviousObjectAction,
    ),
    review_shortcut(KEY_NEXT_ACTION, ReaderCommand::SelectNextObjectAction),
    review_shortcut(
        KEY_EXECUTE_ACTION,
        ReaderCommand::ExecuteSelectedObjectAction,
    ),
    review_shortcut(KEY_EXIT, ReaderCommand::ExitOfReader),
];

#[cfg(test)]
mod test_suite {
    use super::{
        AUDIT_LINE_KEY, FLAT_AUDIT_KEY, KEY_ACTIONS, KEY_ATTRIBUTES_OF_CHARACTER, KEY_BATTERY,
        KEY_DEFAULT_BUTTON, KEY_EXIT, KEY_LINK, KEY_SAY_ALL, KEY_SAY_ALL_BACKWARD,
        KEY_SAY_ALL_FORWARD, KEY_SELECTION, KEY_SIZE_POSITION, KEY_STATUS_BAR, KEY_TIME, KEY_TITLE,
        KEY_USAGE, KEY_WHERE_I_AM, MASK_READER, SHORTCUTS_READER,
    };
    use crate::{OperatingMode, ReaderCommand};

    // Each mode keeps its own keys and masks.
    #[test]
    fn schema_includes_reader_actions() {
        assert_eq!(SHORTCUTS_READER.len(), 74);
        let focus = SHORTCUTS_READER
            .iter()
            .filter(|shortcut| shortcut.operation_mode == OperatingMode::Focus)
            .filter(|shortcut| shortcut.mask == MASK_READER);
        assert_eq!(focus.count(), 61);
        let navigation = SHORTCUTS_READER.iter().filter(|shortcut| {
            shortcut.operation_mode == OperatingMode::Navigation && shortcut.mask == 0
        });
        assert_eq!(navigation.count(), 13);
    }

    /// the command that Insert triggers with that key.
    fn reader_command(symbol: u32) -> Option<ReaderCommand> {
        SHORTCUTS_READER
            .iter()
            .find(|shortcut| {
                shortcut.operation_mode == OperatingMode::Focus && shortcut.symbol == symbol
            })
            .map(|shortcut| shortcut.reader_command)
    }

    #[test]
    fn each_key_triggers_its_action() {
        assert_eq!(
            reader_command(u32::from(b'd')),
            Some(ReaderCommand::ToggleTheModeSleeping)
        );
        assert_eq!(
            reader_command(KEY_SAY_ALL),
            Some(ReaderCommand::SayAllFromThePosition)
        );
        assert_eq!(
            reader_command(KEY_WHERE_I_AM),
            Some(ReaderCommand::WhereIAmBasic)
        );
        assert_eq!(
            reader_command(KEY_ATTRIBUTES_OF_CHARACTER),
            Some(ReaderCommand::ReadAttributesOfCharacter)
        );
        assert_eq!(
            reader_command(FLAT_AUDIT_KEY),
            Some(ReaderCommand::ToggleTheReviewFlat)
        );
        assert_eq!(
            reader_command(AUDIT_LINE_KEY),
            Some(ReaderCommand::ReadLineCurrent)
        );
        assert_eq!(reader_command(KEY_TITLE), Some(ReaderCommand::ReadTheTitle));
        assert_eq!(
            reader_command(KEY_STATUS_BAR),
            Some(ReaderCommand::ReadTheBarOfState)
        );
        assert_eq!(
            reader_command(KEY_DEFAULT_BUTTON),
            Some(ReaderCommand::ReadTheButtonPerDefault)
        );
        assert_eq!(
            reader_command(KEY_LINK),
            Some(ReaderCommand::ReadTheLinkCurrent)
        );
        assert_eq!(
            reader_command(KEY_SELECTION),
            Some(ReaderCommand::ReadTheSelectionCurrent)
        );
        assert_eq!(
            reader_command(KEY_SIZE_POSITION),
            Some(ReaderCommand::SaySizeANDPosition)
        );
        assert_eq!(reader_command(KEY_EXIT), Some(ReaderCommand::ExitOfReader));
    }

    #[test]
    fn insert_and_the_arrows_skip_through_say_all() {
        assert_eq!(
            reader_command(KEY_SAY_ALL_FORWARD),
            Some(ReaderCommand::SayAllForward)
        );
        assert_eq!(
            reader_command(KEY_SAY_ALL_BACKWARD),
            Some(ReaderCommand::SayAllBackward)
        );
    }

    #[test]
    fn system_keys_say_time_battery_and_usage() {
        assert_eq!(reader_command(KEY_TIME), Some(ReaderCommand::SayTheTime));
        assert_eq!(
            reader_command(KEY_BATTERY),
            Some(ReaderCommand::SayTheStateOfTheBattery)
        );
        assert_eq!(
            reader_command(KEY_USAGE),
            Some(ReaderCommand::SayUseOfCpuANDMemory)
        );
        assert_eq!(
            reader_command(KEY_ACTIONS),
            Some(ReaderCommand::ShowTheListOfActionsOfObject)
        );
    }

    #[test]
    fn duplicate_keys_and_actions_are_rejected() {
        for (item_index, shortcut) in SHORTCUTS_READER.iter().enumerate() {
            assert!(shortcut.symbol != 0, "una tecla sin keysym no vale");
            assert!(
                !SHORTCUTS_READER[..item_index].iter().any(|previous| {
                    previous.operation_mode == shortcut.operation_mode
                        && previous.symbol == shortcut.symbol
                        && previous.mask == shortcut.mask
                        && previous.state_xkb == shortcut.state_xkb
                }),
                "tecla repetida"
            );
            assert!(
                !SHORTCUTS_READER[..item_index].iter().any(|previous| {
                    previous.operation_mode == shortcut.operation_mode
                        && previous.reader_command == shortcut.reader_command
                }),
                "acción repetida"
            );
        }
    }
}
