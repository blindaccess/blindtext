//! What a terminal writes, joined in bursts that are said when it rests.
//!
//! The echo of the keys and what the line of the cursor has already said are left out. These pieces only
//! decide: the voice, the mirror and the clock are of the caller.

mod burst;
mod heard_line;
mod keys;
mod words;

use std::{fmt, time::Instant};

use domain::{EchoMode, ObjectId, Preferences, TextFixed};
use messages::{language::SessionLanguage, speak_focus::CAPACITY_PHRASE_FOCUS};

use crate::marks::Key;
use burst::Burst;
use heard_line::HeardLine;
use keys::TerminalKeys;

/// The words of a terminal that are said together.
pub type TerminalPhrase = TextFixed<CAPACITY_PHRASE_FOCUS>;

/// The cause of each typed space that the terminal has just written.
pub type TypedSpaces = [Option<u32>; keys::CAPACITY];

/// A text that the focused terminal has just written.
#[derive(Clone, Copy, Debug)]
pub struct WrittenOutput<'a> {
    pub text: &'a str,
    pub hour: Instant,
    /// The same moment, in the clock of the keys.
    pub timestamp: u64,
}

/// The output of the focused terminal that has not been said.
#[derive(Debug)]
pub struct TerminalOutput {
    burst: Option<Burst>,
    batch: Option<TerminalBatch>,
    keys: TerminalKeys,
    cutoff: Option<u64>,
    line_heard: HeardLine,
    adaptive: bool,
}

/// The terminal that the user is in while a batch of events is read, and since when.
#[derive(Clone, Copy, Debug)]
struct TerminalBatch {
    focus: ObjectId,
    focus_from: Option<Instant>,
}

impl Default for TerminalOutput {
    // Start with the preference of a new installation.
    fn default() -> Self {
        Self {
            burst: None,
            batch: None,
            keys: TerminalKeys::default(),
            cutoff: None,
            line_heard: HeardLine::default(),
            adaptive: Preferences::default().adaptive_terminal_output,
        }
    }
}

impl TerminalOutput {
    /// Starts again without what is known of the terminal. The pause follows its pace if the user chose
    /// so now, or before.
    pub fn restart(&mut self, adaptive: Option<bool>) {
        *self = Self {
            adaptive: adaptive.unwrap_or(self.adaptive),
            ..Self::default()
        };
    }

    /// When the burst has to be said.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.burst.as_ref().map(Burst::deadline)
    }

    /// Takes the terminal of the focus, if it is one, for the batch of events that comes.
    pub fn follow_focus(&mut self, focus: Option<ObjectId>, focus_from: Option<Instant>) {
        self.burst.take_if(|burst| Some(burst.terminal()) != focus);
        self.keys.keep_focus(focus);
        self.batch = focus.map(|focus| TerminalBatch { focus, focus_from });
    }

    /// Keeps a key whose letter the terminal may write. A command has no letter.
    pub fn note_key(&mut self, focus: ObjectId, character: Option<char>, key: Key) {
        self.keys.record(focus, character, key);
    }

    /// The user silenced the reader: what was written until this moment is not said.
    pub fn cut(&mut self, moment: Option<u64>) {
        self.burst = None;
        self.keys.keep_focus(None);
        self.cutoff = moment;
    }

    /// Remembers that the line of the cursor was said in this terminal.
    pub fn note_line_heard(&mut self, terminal: Option<ObjectId>, now: Instant) {
        self.line_heard.note(terminal, now);
    }

    /// A new key brings its own line and its own output.
    pub fn forget_line_heard(&mut self, line: &str) {
        self.discard_heard(line);
        self.line_heard = HeardLine::default();
    }

    /// Joins what the terminal wrote after the focus and the cut, except the echo of the keys.
    ///
    /// # Errors
    ///
    /// If a word does not fit where it was measured that it does.
    pub fn receive<'a>(
        &mut self,
        echo: EchoMode,
        written: impl Iterator<Item = WrittenOutput<'a>>,
        now: Instant,
    ) -> Result<TypedSpaces, fmt::Error> {
        let mut spaces = TypedSpaces::default();
        let Some(batch) = self.batch.take() else {
            return Ok(spaces);
        };
        let says_spaces = matches!(echo, EchoMode::ConfirmedItem | EchoMode::Immediate);
        let cutoff = self.cutoff;
        let keys = &mut self.keys;
        let mut free = spaces.iter_mut();
        let texts = written
            .filter(|output| batch.focus_from.is_none_or(|from| output.hour >= from))
            .filter(|output| cutoff.is_none_or(|cutoff| output.timestamp > cutoff))
            .filter_map(
                |WrittenOutput {
                     text, timestamp, ..
                 }| {
                    if says_spaces && let Some(cause) = keys.consume_space(text, timestamp) {
                        free.next()
                            .into_iter()
                            .for_each(|place| *place = Some(cause));
                    }
                    (echo != EchoMode::No || !keys.consume_echo(text, timestamp)).then_some(text)
                },
            );
        Burst::receive(&mut self.burst, self.adaptive, batch.focus, texts, now)?;
        Ok(spaces)
    }

    /// Takes the phrase of a burst that has rested, if the user is still in its terminal and the line of
    /// the cursor did not say it.
    ///
    /// # Errors
    ///
    /// If the notice of a cut word does not fit in the room that is left for it.
    pub fn take(
        &mut self,
        focus: Option<ObjectId>,
        line: &str,
        language: SessionLanguage,
    ) -> Result<Option<TerminalPhrase>, fmt::Error> {
        self.discard_heard(line);
        self.burst
            .take()
            .filter(|burst| Some(burst.terminal()) == focus)
            .map(|burst| burst.into_phrase(language, self.adaptive))
            .transpose()
            .map(Option::flatten)
    }

    // An arrow in a shell writes the same command that its line has just said.
    fn discard_heard(&mut self, line: &str) {
        let heard = &self.line_heard;
        self.burst.take_if(|burst| {
            heard.covers(burst.terminal(), burst.last_item()) && burst.is_said_by(line)
        });
    }
}

#[cfg(test)]
mod test_suite;
