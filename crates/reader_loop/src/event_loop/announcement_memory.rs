//! The memories that the sources of announcements keep between two batches.

use std::time::Instant;

use application_layer::{
    hidden_controls::HiddenControls, shell_overview::ShellOverview, spoken_focus::SpokenFocus,
    spoken_states::SpokenStates, waiting_speech::WaitingSpeech,
};

/// What each source of announcements remembers.
pub(super) struct AnnouncementMemory {
    /// The last focus that was said, and the window that the user left.
    pub(super) last_focus: SpokenFocus,
    /// The controls before the focus, while nobody knows what has the focus.
    pub(super) displaced: HiddenControls,
    /// When the last focus or the last key with an echo came: what they change goes after them.
    pub(super) answered_ns: u64,
    /// The window whose title was said from its activation, before the mirror knew where it is.
    pub(super) titled: Option<domain::ObjectAddress>,
    /// the states with which the last focus announcement was built, to say only what changed.
    pub(super) spoken: Option<SpokenStates>,
    pub(super) relations: super::relations::RelationsSpoken,
    pub(super) rescue_focus: super::rescue_focus::RescueFocus,
    pub(super) initial_focus: super::initial_focus::InitialFocus,
    pub(super) input_value: super::input_value::ChangeValue,
    pub(super) index_card: super::properties::CardChanges,
    pub(super) table: super::property_table::ChangesTable,
    pub(super) descendant: super::descendant::DescendantActive,
    pub(super) hyperlink: super::hyperlink::SelectionOfLink,
    pub(super) selection: super::selection_text::SelectionText,
    pub(super) overview: ShellOverview,
    pub(super) progress: super::source_items::progress_bar::ProgressBars,
    pub(super) notifications: super::source_items::desktop_notification::Notifications,
    pub(super) live_regions: super::source_items::live_regions::LiveRegions,
    pub(super) unknown_sources: super::source_items::object_announcement::UnknownSources,
    pub(super) unsaid: WaitingSpeech,
    pub(super) switcher: super::source_items::app_switcher::AppSwitcher,
    pub(super) selection_change: super::source_items::selection_change::SelectionChange,
    pub(super) terminal: application_layer::terminal_output::TerminalOutput,
    pub(super) confirmed_attributes: super::gecko::ConfirmedAttributes,
    /// The last answer, while the voice has no room for it.
    pub(super) refused: Option<super::refused_answer::RefusedAnswer>,
}

impl AnnouncementMemory {
    // The empty memory of a loop that is starting.
    pub(super) fn new() -> Self {
        Self {
            last_focus: SpokenFocus::starting(Instant::now()),
            displaced: HiddenControls::default(),
            answered_ns: 0,
            titled: None,
            spoken: None,
            relations: super::relations::RelationsSpoken::new(),
            rescue_focus: super::rescue_focus::RescueFocus::new(),
            initial_focus: super::initial_focus::InitialFocus::new(),
            input_value: super::input_value::ChangeValue::new(),
            index_card: super::properties::CardChanges::new(),
            table: super::property_table::ChangesTable::default(),
            descendant: super::descendant::DescendantActive::default(),
            hyperlink: super::hyperlink::SelectionOfLink::new(),
            selection: super::selection_text::SelectionText::new(),
            overview: ShellOverview::default(),
            progress: super::source_items::progress_bar::ProgressBars::new(),
            notifications: super::source_items::desktop_notification::Notifications::default(),
            live_regions: super::source_items::live_regions::LiveRegions::default(),
            unknown_sources: super::source_items::object_announcement::UnknownSources::default(),
            unsaid: WaitingSpeech::default(),
            switcher: super::source_items::app_switcher::AppSwitcher::default(),
            selection_change: super::source_items::selection_change::SelectionChange::default(),
            terminal: application_layer::terminal_output::TerminalOutput::default(),
            confirmed_attributes: super::gecko::ConfirmedAttributes::default(),
            refused: None,
        }
    }
}
