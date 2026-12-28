//! Control silences the voice, and Control again goes on from there.
//!
//! The first press only silences. The second one goes on when it is released, because until then it
//! may be the beginning of a shortcut such as Ctrl+C. Any other key or another focus forgets it.

use std::error::Error;
use std::fmt::Write as _;
use std::time::Instant;

use domain::{ClassAnnouncement, ObjectId};
use infrastructure_wayland::keyboard::EventKeyboard;

use super::super::super::speech_output::Unheard;
use super::super::ReaderLoop;
use super::super::continuous_reading::WebSayAll;
use super::super::source_items::unsaid::Scope;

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

/// The reading that was silenced.
enum Reading {
    None,
    Text,
    Page(Box<WebSayAll>),
}

pub(in super::super) struct HeldSpeech {
    phrases: Vec<Box<str>>,
    reading: Reading,
    step: Step,
    since: Instant,
    /// What had the focus when the user asked to go on.
    focus: Option<ObjectId>,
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

impl ReaderLoop {
    // Follow a key before it ends the reading, and tell whether the voice has to go on.
    pub(in super::super) fn follow_speech_pause(&mut self, key: EventKeyboard, cut: bool) -> bool {
        if !key.control_check() {
            if key.pressed_key() {
                self.forget_held_speech();
            }
            if cut {
                self.voice.forget_unheard();
            }
            return false;
        }
        if cut && self.hold_speech() {
            return false;
        }
        let Some(held) = self.commands.held.as_mut() else {
            return false;
        };
        let goes_on = held.step == Step::PressedAgain && !key.pressed_key();
        held.step = held.step.after(key.pressed_key());
        goes_on
    }

    // Keep what Control has just silenced, and tell whether there was something.
    fn hold_speech(&mut self) -> bool {
        let unheard = self.voice.take_unheard();
        let reading = if self.commands.say_all.is_some() {
            Reading::Text
        } else if let Some(mut page) = self.commands.web_say_all.take() {
            page.stop_line();
            Reading::Page(Box::new(page))
        } else {
            Reading::None
        };
        let is_reading = !matches!(reading, Reading::None);
        let phrases = phrases_of(unheard, is_reading);
        if phrases.is_empty() && !is_reading {
            return false;
        }
        if let Some(held) = self.commands.held.as_mut()
            && !is_reading
            && !matches!(held.reading, Reading::None)
        {
            // a notice that came during the pause does not take the place of the reading
            held.step = Step::Silenced;
            return true;
        }
        self.forget_held_speech();
        self.commands.held = Some(HeldSpeech {
            phrases,
            reading,
            step: Step::Silenced,
            since: Instant::now(),
            focus: None,
        });
        true
    }

    pub(in super::super) fn forget_held_speech(&mut self) {
        let held = self.commands.held.take();
        if let Some(Reading::Page(page)) = held.map(|held| held.reading) {
            self.discard_page_reading(*page);
        }
    }

    // The page loads again, so what was read of it is old.
    pub(in super::super) fn forget_held_page(&mut self) {
        let is_page = |held: &HeldSpeech| matches!(held.reading, Reading::Page(_));
        if self.commands.held.as_ref().is_some_and(is_page) {
            self.forget_held_speech();
        }
    }

    // Say what was left, and go on with the reading after it.
    pub(in super::super) fn resume_speech(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(held) = self.commands.held.take() else {
            return Ok(());
        };
        let mut phrases = held.phrases.into_iter();
        if let Some(first) = phrases.next() {
            self.phrase.clear();
            let _ = self.phrase.write_str(&first);
            self.commands.cause = self.origin_state.of_source(self.indicator.now_ns());
            self.say_response_command(self.commands.cause)?;
        }
        self.commands.held = Some(HeldSpeech {
            phrases: phrases.collect(),
            step: Step::Following,
            focus: self.focus_current(),
            ..held
        });
        self.follow_resumed_speech()
    }

    // Say the rest once the voice has taken the first phrase, or something newer replaced it.
    pub(in super::super) fn follow_resumed_speech(&mut self) -> Result<(), Box<dyn Error>> {
        let is_next = |held: &mut HeldSpeech| held.step == Step::Following;
        if self.announcement.refused.is_some() {
            return Ok(());
        }
        let Some(held) = self.commands.held.take_if(is_next) else {
            return Ok(());
        };
        // what waits for its turn belongs to the control where the user asked to go on
        let scope = held.focus.map_or(Scope::Anywhere, Scope::Object);
        for phrase in held.phrases {
            self.speak_in(scope, &phrase, ClassAnnouncement::Notification)?;
        }
        match held.reading {
            Reading::None => {}
            Reading::Text => self.resume_say_all(),
            // another reading of the page may have started meanwhile
            Reading::Page(page) if self.commands.web_say_all.is_some() => {
                self.discard_page_reading(*page);
            }
            Reading::Page(mut page) => {
                page.add_pause(held.since.elapsed());
                self.commands.web_say_all = Some(*page);
            }
        }
        Ok(())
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
}
