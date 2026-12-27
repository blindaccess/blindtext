//! presentation coordination: prepare before cutting, confirm after accepting.

use crate::text_bounded::BoundedText;
use crate::{AccessibleSource, AudioOutput, CutoffImmediate, SpeechEngine};
use domain::{
    ObjectId, PresentationData, Priority, Profile, filter_state_selected, sort_presentation,
};
use messages::language::SessionLanguage;
use thiserror::Error;

/// the cut always attempts both destinations, even if the first one fails.
#[derive(Debug, PartialEq, Eq, Error)]
#[error("presentacion.corte_incompleto")]
pub struct ErrorCutoff<V, A> {
    pub voice: Option<V>,
    pub audio: Option<A>,
}

pub struct CutSpeech;

impl CutSpeech {
    /// # Errors
    /// keeps both failures so the caller can recover each destination.
    pub fn execute<V: SpeechEngine, A: AudioOutput>(
        voice: &mut V,
        audio: &mut A,
    ) -> Result<(), ErrorCutoff<V::Error, A::Error>> {
        cut_destinations(|| voice.cancel(), || audio.cut_off())
    }

    /// cuts audio first and then voice without taking the producers.
    /// # Errors
    /// keeps both failures and always tries to cut the voice even if the audio fails.
    pub fn with_controls<V: CutoffImmediate, A: CutoffImmediate>(
        voice: &V,
        audio: &A,
    ) -> Result<(), ErrorCutoff<V::Error, A::Error>> {
        cut_destinations(|| voice.cut_off(), || audio.cut_off())
    }
}

fn cut_destinations<V, A>(
    cut_speech: impl FnOnce() -> Result<(), V>,
    cut_audio: impl FnOnce() -> Result<(), A>,
) -> Result<(), ErrorCutoff<V, A>> {
    let audio = cut_audio().err();
    let voice = cut_speech().err();
    if voice.is_some() || audio.is_some() {
        Err(ErrorCutoff { voice, audio })
    } else {
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq, Error)]
pub enum PresentationError<F, V, A> {
    #[error("presentacion.fuente")]
    SourceState(F),
    #[error("presentacion.objeto_no_disponible")]
    ObjectNoAvailable(ObjectId),
    #[error("presentacion.idioma_no_disponible")]
    LanguageNoAvailable,
    #[error("presentacion.capacidad_insuficiente")]
    CapacityInsufficient,
    #[error("presentacion.texto_invalido")]
    TextInvalid,
    #[error("presentacion.corte")]
    Cutoff(ErrorCutoff<V, A>),
    /// the previous presentation was already cut; the local state is not confirmed.
    #[error("presentacion.voz")]
    Speech(V),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultPresentation {
    WithoutChange,
    Presented,
    Clear,
}

/// borrowed context from an event; the new routes were already filtered by domain.
#[derive(Debug, Clone, Copy)]
pub struct ChangePresentation<'a> {
    pub destination: Option<ObjectId>,
    /// only the language selects the catalog; the other preferences remain pending.
    pub user_profile: Profile<'a>,
    pub ancestors_new: &'a [ObjectId],
    /// omits redundant selection only if the object also has focus.
    pub selection_continues_focus: bool,
}

pub type ResultChange<F, V, A> = Result<ResultPresentation, PresentationError<F, V, A>>;

/// Tracks the last announced object and language.
#[derive(Debug, Default)]
pub struct PresentFocusChange {
    current_status: StatePresentation,
}

/// the window announcement is coordinated like the focus one, with independent state.
#[derive(Debug, Default)]
pub struct PresentWindowChange {
    current_status: StatePresentation,
}

#[derive(Debug, Default)]
struct StatePresentation {
    last_entry: Option<ConfirmedTarget>,
    current_state: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ConfirmedTarget {
    id: ObjectId,
    language: SessionLanguage,
}

impl StatePresentation {
    fn matches(&self, id: ObjectId, language: SessionLanguage) -> bool {
        self.current_state && self.last_entry == Some(ConfirmedTarget { id, language })
    }

    fn confirm(&mut self, id: ObjectId, language: SessionLanguage) {
        self.last_entry = Some(ConfirmedTarget { id, language });
        self.current_state = true;
    }
}

macro_rules! case_presentation {
    ($use_case:ty) => {
        impl $use_case {
            #[must_use]
            pub const fn last_entry(&self) -> Option<ObjectId> {
                match self.current_status.last_entry {
                    Some(confirmed) => Some(confirmed.id),
                    None => None,
                }
            }

            /// Announces a new target using the caller's filtered ancestors and reusable buffer.
            /// A missing target clears the announcement and a language change repeats it.
            ///
            /// # Errors
            ///
            /// Returns preparation, cutoff, or speech errors without confirming the new target.
            pub fn execute<F: AccessibleSource, V: SpeechEngine, A: AudioOutput>(
                &mut self,
                source_object: &F,
                voice: &mut V,
                audio: &mut A,
                change_event: ChangePresentation<'_>,
                space: &mut [u8],
            ) -> ResultChange<F::Error, V::Error, A::Error> {
                present_change(
                    &mut self.current_status,
                    source_object,
                    voice,
                    audio,
                    change_event,
                    space,
                )
            }
        }
    };
}

case_presentation!(PresentFocusChange);
case_presentation!(PresentWindowChange);

fn present_change<F: AccessibleSource, V: SpeechEngine, A: AudioOutput>(
    current_status: &mut StatePresentation,
    source_object: &F,
    voice: &mut V,
    audio: &mut A,
    change_event: ChangePresentation<'_>,
    space: &mut [u8],
) -> ResultChange<F::Error, V::Error, A::Error> {
    let destination = change_event.destination;
    let Some(id) = destination else {
        // losing focus does not require a catalog: even an unavailable language allows cutting.
        if current_status.current_state && current_status.last_entry.is_none() {
            return Ok(ResultPresentation::WithoutChange);
        }
        current_status.current_state = false;
        CutSpeech::execute(voice, audio).map_err(PresentationError::Cutoff)?;
        current_status.last_entry = None;
        current_status.current_state = true;
        return Ok(ResultPresentation::Clear);
    };
    // validating before deduplicating avoids hiding an unavailable language with the same id.
    let catalog = messages::MessageCatalog::from_profile(change_event.user_profile)
        .ok_or(PresentationError::LanguageNoAvailable)?;
    if current_status.matches(id, catalog.session_language()) {
        return Ok(ResultPresentation::WithoutChange);
    }
    let mut accessible_object = source_object
        .accessible_object(id)
        .map_err(PresentationError::SourceState)?
        .ok_or(PresentationError::ObjectNoAvailable(id))?;
    let mut spoken_text = BoundedText::new_item(space);
    accessible_object.states = filter_state_selected(
        accessible_object.states,
        change_event.selection_continues_focus,
    );
    for data_record in sort_presentation(change_event.ancestors_new, accessible_object) {
        if let PresentationData::Ancestor(id_ancestor) = data_record {
            let ancestor = source_object
                .accessible_object(id_ancestor)
                .map_err(PresentationError::SourceState)?
                .ok_or(PresentationError::ObjectNoAvailable(id_ancestor))?;
            if let Some(object_name) = ancestor
                .object_name
                .filter(|object_name| !object_name.is_empty())
            {
                spoken_text
                    .add_to_end(object_name)
                    .map_err(|_| PresentationError::CapacityInsufficient)?;
            }
        } else if let Some(data_record) = catalog.data_for_role(data_record, accessible_object.role)
        {
            spoken_text
                .add_to_end(data_record)
                .map_err(|_| PresentationError::CapacityInsufficient)?;
        }
    }
    // the view is only published when all preparation finished without truncation.
    let announcement = std::str::from_utf8(&spoken_text.space[..spoken_text.used])
        .map_err(|_| PresentationError::TextInvalid)?;
    current_status.current_state = false;
    CutSpeech::execute(voice, audio).map_err(PresentationError::Cutoff)?;
    voice
        .launch(announcement, Priority::Interrupt)
        .map_err(PresentationError::Speech)?;
    current_status.confirm(id, catalog.session_language());
    Ok(ResultPresentation::Presented)
}
