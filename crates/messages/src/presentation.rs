//! Translation of semantic data, without building new strings.

use crate::language::{SessionLanguage, of_value};
use crate::roles::role_text;
use crate::states::{absent_state_text, state_text, unknown_progress};
use crate::{text_state_absent_for_role, text_state_for_role};
use std::fmt;

use domain::{GroupPosition, Language, PresentationData, Profile, Role, State};
/// Borrowed text or numeric template that is written into the caller's storage.
#[derive(Debug, Clone, Copy)]
pub enum PresentationText<'a> {
    Literal(&'a str),
    Position(GroupPosition),
    PositionInEnglish(GroupPosition),
}

impl fmt::Display for PresentationText<'_> {
    fn fmt(&self, destination: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Literal(spoken_text) => destination.write_str(spoken_text),
            Self::PositionInEnglish(position) => {
                write!(destination, "{} of {}", position.number(), position.total())
            }
            Self::Position(item_position) => {
                crate::write_cardinal(i64::from(item_position.number()), destination)?;
                destination.write_str(" de ")?;
                crate::write_cardinal(i64::from(item_position.total()), destination)
            }
        }
    }
}

/// Omits internal states and references to ancestors not yet resolved.
#[must_use]
pub fn text_data(data_record: PresentationData<'_>) -> Option<PresentationText<'_>> {
    data_text(SessionLanguage::Spanish, data_record)
}

// Names and descriptions are provided by the accessible object.
fn data_text(
    language: SessionLanguage,
    data_record: PresentationData<'_>,
) -> Option<PresentationText<'_>> {
    match data_record {
        PresentationData::Name(spoken_text) | PresentationData::Description(spoken_text) => {
            (!spoken_text.is_empty()).then_some(PresentationText::Literal(spoken_text))
        }
        PresentationData::Role(role) => Some(PresentationText::Literal(role_text(language, role))),
        PresentationData::State(current_status) => {
            state_text(language, current_status).map(PresentationText::Literal)
        }
        PresentationData::StateAbsent(current_status) => {
            absent_state_text(language, current_status).map(PresentationText::Literal)
        }
        PresentationData::Position(position) => Some(match language {
            SessionLanguage::Spanish => PresentationText::Position(position),
            SessionLanguage::English => PresentationText::PositionInEnglish(position),
        }),
        PresentationData::Ancestor(_) => None,
    }
}

/// Translates the state with the role's agreement; the other data keep their format.
#[must_use]
pub fn text_data_for_role(
    data_record: PresentationData<'_>,
    role: Role,
) -> Option<PresentationText<'_>> {
    match data_record {
        PresentationData::State(current_status) => {
            unknown_progress(SessionLanguage::Spanish, current_status, role)
                .or_else(|| text_state_for_role(current_status, role))
                .map(PresentationText::Literal)
        }
        PresentationData::StateAbsent(current_status) => {
            text_state_absent_for_role(current_status, role).map(PresentationText::Literal)
        }
        other_item => text_data(other_item),
    }
}

/// Formats a data item with the grammar of the specified language and role.
#[must_use]
pub fn text_data_for_role_in(
    language: SessionLanguage,
    data: PresentationData<'_>,
    role: Role,
) -> Option<PresentationText<'_>> {
    match language {
        SessionLanguage::Spanish => text_data_for_role(data, role),
        SessionLanguage::English => match data {
            PresentationData::State(status) => unknown_progress(language, status, role)
                .map(PresentationText::Literal)
                .or_else(|| data_text(language, data)),
            _ => data_text(language, data),
        },
    }
}

/// Explicit catalog of the available language. It does not simulate languages without a
/// translation.
#[derive(Debug, Clone, Copy)]
pub struct MessageCatalog<'a> {
    language: Language<'a>,
    session: SessionLanguage,
}

impl<'a> MessageCatalog<'a> {
    /// Selects the Spanish or English catalog and preserves the requested tag.
    #[must_use]
    pub fn for_language(language: Language<'a>) -> Option<Self> {
        let session = of_value(language.accessible_label())?;
        Some(Self { language, session })
    }

    /// Selects only the language; other preferences are not applied here yet.
    #[must_use]
    pub fn from_profile(user_profile: Profile<'a>) -> Option<Self> {
        Self::for_language(user_profile.language)
    }

    #[must_use]
    pub const fn language(self) -> Language<'a> {
        self.language
    }

    /// Returns the language used to render the catalog.
    #[must_use]
    pub const fn session_language(self) -> SessionLanguage {
        self.session
    }

    #[must_use]
    pub const fn role(self, role: Role) -> &'static str {
        role_text(self.session, role)
    }

    #[must_use]
    pub const fn current_status(self, current_status: State) -> Option<&'static str> {
        state_text(self.session, current_status)
    }

    #[must_use]
    pub fn data_record(self, data_record: PresentationData<'_>) -> Option<PresentationText<'_>> {
        data_text(self.session, data_record)
    }

    #[must_use]
    pub fn data_for_role(
        self,
        data_record: PresentationData<'_>,
        role: Role,
    ) -> Option<PresentationText<'_>> {
        text_data_for_role_in(self.session, data_record, role)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    // The same state is a half mark in a box, and progress of unknown length in a bar.
    #[test]
    fn an_indeterminate_bar_is_not_partly_checked() {
        let half = PresentationData::State(State::Indeterminate);
        for (language, role, expected) in [
            (
                SessionLanguage::Spanish,
                Role::BarOfProgress,
                "indeterminada",
            ),
            (
                SessionLanguage::English,
                Role::BarOfProgress,
                "indeterminate",
            ),
            (
                SessionLanguage::Spanish,
                Role::CheckboxOfVerification,
                "parcialmente marcada",
            ),
            (
                SessionLanguage::English,
                Role::CheckboxOfVerification,
                "partially checked",
            ),
        ] {
            let text = text_data_for_role_in(language, half, role).unwrap();
            assert_eq!(text.to_string(), expected);
        }
    }

    #[test]
    fn writes_validated_position_and_omits_internal_states() {
        let item_position = GroupPosition::from_index(2, 10).unwrap();
        assert_eq!(
            text_data(PresentationData::Position(item_position))
                .unwrap()
                .to_string(),
            "tres de diez"
        );
        assert!(text_data(PresentationData::State(State::Focused)).is_none());
        assert_eq!(
            text_data_for_role(
                PresentationData::StateAbsent(State::Marked),
                Role::CheckboxOfVerification
            )
            .map(|spoken_text| spoken_text.to_string()),
            Some("no marcada".to_owned())
        );
        assert_eq!(
            text_data(PresentationData::StateAbsent(State::Sensitive))
                .map(|spoken_text| spoken_text.to_string()),
            Some("no disponible".to_owned())
        );
        assert_eq!(
            text_data(PresentationData::State(State::Marked))
                .unwrap()
                .to_string(),
            "marcado"
        );
    }

    #[test]
    fn selects_regional_spanish_without_faking_other_translations() {
        let catalog = MessageCatalog::for_language(Language::new("es-AR").unwrap()).unwrap();
        assert_eq!(catalog.role(Role::ControlButton), "botón");
        assert!(MessageCatalog::for_language(Language::new("fr-FR").unwrap()).is_none());
        assert!(MessageCatalog::for_language(Language::new("ES").unwrap()).is_some());
    }
}
