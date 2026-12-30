//! What the user prefers to hear of the texts, which the loop shares among its parts.

use std::sync::Arc;

use domain::EchoMode;

use super::ReaderLoop;
use super::commands::voice_choice::VoiceChoice;
use application_layer::marks::NoticeFrame;

/// What the user prefers to hear of the texts.
// Each boolean is a preference of its own.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug)]
pub struct TextPreferences {
    /// What is said of each letter that is typed.
    pub echo: EchoMode,
    pub indentation: bool,
    pub programming_profile: bool,
    /// How a capital letter read alone is marked.
    pub capitals: domain::StyleUppercase,
    /// How a change of mode in a web page is told.
    pub web_mode: domain::WebModeNotice,
    pub announces_format: bool,
    pub voice: domain::ReaderVoice,
    pub say_all_on_page_load: bool,
    pub adaptive_terminal: bool,
}

impl ReaderLoop {
    /// Gives each part what the user prefers, and the notice of the first sound of the echo.
    #[must_use]
    pub fn with_preferences_of_text(
        mut self,
        preferences: &TextPreferences,
        notice: Arc<NoticeFrame>,
    ) -> Self {
        self.writing.mode = preferences.echo;
        self.cursor_text.indentation = preferences.indentation;
        self.cursor_text.programming_profile = preferences.programming_profile;
        self.cursor_text.capitals = preferences.capitals;
        self.commands.web_navigation.notice = preferences.web_mode;
        self.commands.character_attributes.announce_changes = preferences.announces_format;
        self.commands.voice = VoiceChoice::starting(preferences.voice);
        self.commands.say_all_on_page_load = preferences.say_all_on_page_load;
        self.announcement
            .terminal
            .restart(Some(preferences.adaptive_terminal));
        self.voice.watch_first_sound(Arc::clone(&notice));
        self.writing.notice = notice;
        self
    }
}
