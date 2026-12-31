//! What Control silenced, which another Control says again.
//!
//! The first press only silences. The second one goes on when it is released, because until then it
//! may be the beginning of a shortcut such as Ctrl+C. Any other key or another focus forgets it.

use std::time::{Duration, Instant};

use domain::ObjectId;

use crate::{spoken_memory::Unheard, waiting_speech::Scope};

/// Where Control is, counted from the press that silenced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Silenced,
    Waiting,
    PressedAgain,
    /// The first phrase waits for room in the voice, and the rest goes after it.
    Following,
}

impl Step {
    // Follow a press or a release of Control.
    const fn after(self, pressed: bool) -> Self {
        match (self, pressed) {
            (Self::Silenced, false) => Self::Waiting,
            (Self::Waiting, true) => Self::PressedAgain,
            (Self::Following, true) => Self::Silenced,
            (step, _) => step,
        }
    }
}

/// The reading that was silenced. The one of a page brings its own state.
#[derive(Debug)]
pub enum HeldReading<P> {
    None,
    Text,
    Page(P),
}

impl<P> HeldReading<P> {
    const fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }
}

/// The phrases and the reading that were silenced, until the user asks for them or leaves them.
#[derive(Debug)]
pub struct HeldSpeech<P> {
    phrases: Vec<Box<str>>,
    reading: HeldReading<P>,
    step: Step,
    since: Instant,
    /// What had the focus when the user asked to go on.
    focus: Option<ObjectId>,
    /// The focus was already private, so it is not what makes the phrases secret.
    was_private: bool,
}

/// What is left to say after the first phrase, and how long it was silenced.
#[derive(Debug)]
pub struct RestOfSpeech<P> {
    pub phrases: Vec<Box<str>>,
    pub reading: HeldReading<P>,
    pub scope: Scope,
    pub pause: Duration,
}

// The phrases that have to be said again, in order. A reading gives its own lines again.
fn phrases_of(unheard: Unheard, is_reading: bool) -> Vec<Box<str>> {
    let current = (!unheard.current.is_empty()).then(|| unheard.current.into());
    let lines = if is_reading {
        Vec::new()
    } else {
        unheard.lines
    };
    current
        .into_iter()
        .chain(unheard.queued)
        .chain(lines)
        .collect()
}

impl<P> HeldSpeech<P> {
    /// Keeps what was silenced, if there was something.
    #[must_use]
    pub fn hold(
        unheard: Unheard,
        reading: HeldReading<P>,
        now: Instant,
        was_private: bool,
    ) -> Option<Self> {
        let phrases = phrases_of(unheard, !reading.is_none());
        (!phrases.is_empty() || !reading.is_none()).then_some(Self {
            phrases,
            reading,
            step: Step::Silenced,
            since: now,
            focus: None,
            was_private,
        })
    }

    /// Takes what was silenced now while this was already waiting. A notice that came during the pause
    /// does not take the place of the reading, and it is given back what is left behind.
    pub fn replace(&mut self, newer: Self) -> Option<Self> {
        if newer.reading.is_none() && !self.reading.is_none() {
            self.step = Step::Silenced;
            return None;
        }
        Some(std::mem::replace(self, newer))
    }

    /// Follows a press or a release of Control. Tells whether the voice has to go on.
    pub const fn follow(&mut self, pressed: bool) -> bool {
        let goes_on = matches!(self.step, Step::PressedAgain) && !pressed;
        self.step = self.step.after(pressed);
        goes_on
    }

    /// Tells whether the phrases may be secret now, because the focus became private after them.
    #[must_use]
    pub const fn is_secret(&self, is_private: bool) -> bool {
        is_private && !self.was_private
    }

    /// Tells whether a page was being read.
    #[must_use]
    pub const fn is_page(&self) -> bool {
        matches!(self.reading, HeldReading::Page(_))
    }

    /// The reading, when nobody wants the rest.
    #[must_use]
    pub fn into_reading(self) -> HeldReading<P> {
        self.reading
    }

    /// The user asks to go on: takes the first phrase, and the rest follows it.
    pub fn resume(&mut self, focus: Option<ObjectId>) -> Option<Box<str>> {
        self.step = Step::Following;
        self.focus = focus;
        (!self.phrases.is_empty()).then(|| self.phrases.remove(0))
    }

    /// Tells whether the first phrase was given and the rest waits for room in the voice.
    #[must_use]
    pub const fn is_following(&self) -> bool {
        matches!(self.step, Step::Following)
    }

    /// What goes after the first phrase. It belongs to the control where the user asked to go on.
    #[must_use]
    pub fn into_rest(self, now: Instant) -> RestOfSpeech<P> {
        let scope = if self.was_private {
            Scope::Object
        } else {
            Scope::Echo
        };
        RestOfSpeech {
            phrases: self.phrases,
            reading: self.reading,
            scope: self.focus.map_or(Scope::Anywhere, scope),
            pause: now.duration_since(self.since),
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // The key that silences does not go on when it is released or repeated; the next one does.
    #[test]
    fn only_the_second_control_goes_on() {
        let mut step = Step::Silenced;
        for (pressed, expected) in [
            (true, Step::Silenced),
            (false, Step::Waiting),
            (true, Step::PressedAgain),
            (true, Step::PressedAgain),
        ] {
            step = step.after(pressed);
            assert_eq!(step, expected);
        }
        // while the rest waits for the first phrase, a release changes nothing and a press silences
        assert_eq!(Step::Following.after(false), Step::Following);
        assert_eq!(Step::Following.after(true), Step::Silenced);
    }

    // A reading gives its lines again, and what somebody else said is kept.
    #[test]
    fn the_phrases_that_waited_are_kept_apart() {
        let unheard = || Unheard {
            current: "Guardar".into(),
            queued: vec!["Correo nuevo".into()],
            lines: vec!["Segunda línea".into()],
        };
        let texts = |is_reading| phrases_of(unheard(), is_reading).join("|");
        assert_eq!(texts(false), "Guardar|Correo nuevo|Segunda línea");
        assert_eq!(texts(true), "Guardar|Correo nuevo");
        assert_eq!(
            phrases_of(Unheard::default(), false),
            [] as [std::boxed::Box<str>; 0]
        );
    }

    fn held(text: &str, reading: HeldReading<u8>) -> HeldSpeech<u8> {
        let unheard = Unheard {
            current: text.into(),
            queued: vec!["Correo nuevo".into()],
            lines: Vec::new(),
        };
        HeldSpeech::hold(unheard, reading, Instant::now(), false).unwrap()
    }

    // The first phrase comes alone, and the rest belongs to the control where the user goes on.
    #[test]
    fn the_rest_goes_after_the_first_phrase() {
        let focus = ObjectId::new(3);
        let mut speech = held("Guardar", HeldReading::Page(9));
        assert!(!speech.follow(false) && !speech.follow(true) && speech.follow(false));
        assert_eq!(speech.resume(focus).as_deref(), Some("Guardar"));
        assert!(speech.is_following());
        let rest = speech.into_rest(Instant::now());
        assert_eq!(rest.phrases.join("|"), "Correo nuevo");
        assert_eq!(rest.scope, Scope::Echo(focus.unwrap()));
        assert!(matches!(rest.reading, HeldReading::Page(9)));
        assert!(
            HeldSpeech::hold(
                Unheard::default(),
                HeldReading::<u8>::None,
                Instant::now(),
                false
            )
            .is_none()
        );
    }

    // What was silenced in a public field is not said once it is a password. In one that already was,
    // the reader had only said what can be heard.
    #[test]
    fn a_focus_that_becomes_private_keeps_its_phrases_secret() {
        for (was_private, is_private, is_secret) in [
            (false, true, true),
            (false, false, false),
            (true, true, false),
        ] {
            let unheard = Unheard {
                current: "secreto".into(),
                ..Unheard::default()
            };
            let reading = HeldReading::<u8>::None;
            let held = HeldSpeech::hold(unheard, reading, Instant::now(), was_private).unwrap();
            assert_eq!(held.is_secret(is_private), is_secret);
        }
    }

    // A notice silenced during the pause leaves the reading, and another reading takes its place.
    #[test]
    fn a_notice_does_not_take_the_place_of_the_reading() {
        let mut speech = held("Página", HeldReading::Page(9));
        assert!(speech.replace(held("Aviso", HeldReading::None)).is_none());
        assert!(speech.is_page());
        let before = speech.replace(held("Texto", HeldReading::Text)).unwrap();
        assert!(before.is_page() && !speech.is_page());
    }
}
