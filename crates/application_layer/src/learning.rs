//! Help presentation already decided: it does not run the described command nor repeat the cut.
use crate::{SpeechEngine, text_bounded::BoundedText};
use domain::{Priority, Profile, ReaderCommand};
use messages::{
    LearningMessage,
    language::{SessionLanguage, of_value},
    write_help_command_in,
};
use std::fmt::Write;
use thiserror::Error;

/// Announcement of a confirmed transition or of a keypress consumed in learn mode.
#[derive(Clone, Copy, Debug)]
pub enum LearningAnnouncement<'a> {
    TurnedOn,
    TurnedOff,
    /// Name provided by the adapter, with its explicit layout; maximum 128 bytes.
    Key {
        object_name: &'a str,
        reader_command: Option<ReaderCommand>,
    },
}

/// Preparation failures without effects and explicit rejection by the voice engine.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum KeyboardHelpError<V> {
    #[error("aprendizaje.idioma_no_disponible")]
    LanguageNoAvailable,
    #[error("aprendizaje.nombre_invalido")]
    NameInvalid,
    #[error("aprendizaje.capacidad_insuficiente")]
    CapacityInsufficient,
    #[error("aprendizaje.voz")]
    Speech(V),
}

/// Prepares a whole announcement in borrowed space and only then requests its voice.
pub struct PresentHelpKeyboard;

impl PresentHelpKeyboard {
    /// The caller confirms the transition and performs the input cut beforehand. An acceptance does
    /// not prove synthesis, playback or execution of the command.
    /// # Errors
    /// Rejects language, name or capability before touching voice; keeps its error at startup.
    pub fn execute<V: SpeechEngine>(
        voice: &mut V,
        announcement: LearningAnnouncement<'_>,
        user_profile: Profile<'_>,
        space: &mut [u8],
    ) -> Result<(), KeyboardHelpError<V::Error>> {
        let language = of_value(user_profile.language.accessible_label())
            .ok_or(KeyboardHelpError::LanguageNoAvailable)?;
        validate_name(announcement).map_err(|()| KeyboardHelpError::NameInvalid)?;
        let mut spoken_text = BoundedText::new_item(space);
        write_announcement(announcement, language, &mut spoken_text)
            .map_err(|_| KeyboardHelpError::CapacityInsufficient)?;
        // Write only appends complete UTF-8 strings: it does not present truncated prefixes.
        let announcement = std::str::from_utf8(&spoken_text.space[..spoken_text.used])
            .map_err(|_| KeyboardHelpError::CapacityInsufficient)?;
        voice
            .launch(announcement, Priority::Enqueue)
            .map_err(KeyboardHelpError::Speech)
    }
}

fn validate_name(announcement: LearningAnnouncement<'_>) -> Result<(), ()> {
    if let LearningAnnouncement::Key { object_name, .. } = announcement
        && (object_name.trim().is_empty()
            || object_name.len() > 128
            || object_name.chars().any(char::is_control))
    {
        return Err(());
    }
    Ok(())
}

fn write_announcement(
    announcement: LearningAnnouncement<'_>,
    language: SessionLanguage,
    destination: &mut impl Write,
) -> std::fmt::Result {
    match announcement {
        LearningAnnouncement::TurnedOn => {
            destination.write_str(LearningMessage::Started.text(language))
        }
        LearningAnnouncement::TurnedOff => {
            destination.write_str(LearningMessage::Ended.text(language))
        }
        LearningAnnouncement::Key {
            object_name,
            reader_command,
        } => {
            destination.write_str(object_name)?;
            destination.write_str(": ")?;
            match reader_command {
                Some(reader_command) => {
                    write_help_command_in(language, reader_command, destination)
                }
                None => destination.write_str(LearningMessage::Unassigned.text(language)),
            }
        }
    }
}
