//! What a terminal writes until it rests, joined in one phrase.

use std::fmt::{self, Write as _};
use std::time::{Duration, Instant};

use domain::{ObjectId, whole_words};
use messages::{
    language::SessionLanguage, screen_reader::text_cut, speak_focus::CAPACITY_PHRASE_FOCUS,
};

use super::TerminalPhrase;
use super::heard_line::line_says;
use super::words::{CUT_NOTICE_ROOM, Missing, append_words, keep_end_or_start, start_of};

const PAUSE_BETWEEN_FRAGMENTS: Duration = Duration::from_millis(45);
const MINIMUM_PAUSE: Duration = Duration::from_millis(20);
const MAXIMUM_PAUSE: Duration = Duration::from_millis(85);
const BURST_LIMIT: Duration = Duration::from_millis(120);

/// The texts that a terminal writes one after the other.
#[derive(Debug)]
pub(super) struct Burst {
    terminal: ObjectId,
    last_item: Instant,
    deadline: Instant,
    limit: Instant,
    phrase: TerminalPhrase,
    full: bool,
    missing: Missing,
}

impl Burst {
    pub(super) const fn terminal(&self) -> ObjectId {
        self.terminal
    }

    pub(super) const fn last_item(&self) -> Instant {
        self.last_item
    }

    pub(super) const fn deadline(&self) -> Instant {
        self.deadline
    }

    // Whether the line of the cursor already has these words.
    pub(super) fn is_said_by(&self, line: &str) -> bool {
        line_says(line, self.phrase.as_str())
    }

    // Add the words of the texts, and start a burst with the first one.
    pub(super) fn receive<'a>(
        burst: &mut Option<Self>,
        adaptive: bool,
        terminal: ObjectId,
        texts: impl Iterator<Item = &'a str>,
        now: Instant,
    ) -> fmt::Result {
        let mut words = texts
            .flat_map(str::split_whitespace)
            .filter(|word| !word.chars().any(char::is_control))
            .peekable();
        if words.peek().is_none() {
            return Ok(());
        }
        let burst = burst.get_or_insert_with(|| Self {
            terminal,
            last_item: now,
            deadline: now,
            limit: now + BURST_LIMIT,
            phrase: TerminalPhrase::new(),
            full: false,
            missing: Missing::Nothing,
        });
        burst.lengthen(now, adaptive);
        if !burst.full {
            burst.full = !append_words(&mut burst.phrase, &mut burst.missing, words, adaptive)?;
        }
        Ok(())
    }

    // What is said of the burst, if it has something.
    pub(super) fn into_phrase(
        mut self,
        language: SessionLanguage,
        adaptive: bool,
    ) -> Result<Option<TerminalPhrase>, fmt::Error> {
        if self.phrase.is_empty() {
            return Ok(None);
        }
        self.mark_cut(language, adaptive)?;
        Ok(Some(self.phrase))
    }

    // Tell that there is more than what is said, because a word was cut or left out.
    fn mark_cut(&mut self, language: SessionLanguage, adaptive: bool) -> fmt::Result {
        if std::mem::take(&mut self.missing) == Missing::Nothing {
            return Ok(());
        }
        let room = CAPACITY_PHRASE_FOCUS - CUT_NOTICE_ROOM;
        if self.phrase.len() > room && adaptive {
            keep_end_or_start(&mut self.phrase, room)?;
        } else if self.phrase.len() > room {
            let kept = whole_words(start_of(self.phrase.as_str())).to_owned();
            self.phrase.clear();
            self.phrase.write_str(&kept)?;
        }
        write!(self.phrase, ". {}", text_cut(language))
    }

    // Wait for the next text as long as this one took, within the limit of the burst.
    fn lengthen(&mut self, now: Instant, adaptive: bool) {
        let interval = now.saturating_duration_since(self.last_item);
        let pause = if adaptive && !interval.is_zero() {
            interval
                .saturating_mul(2)
                .clamp(MINIMUM_PAUSE, MAXIMUM_PAUSE)
        } else {
            PAUSE_BETWEEN_FRAGMENTS
        };
        self.last_item = now;
        self.deadline = (now + pause).min(self.limit);
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn combines_lines_without_controls_or_partial_words() {
        let overflowed = "ñ".repeat(CAPACITY_PHRASE_FOCUS);
        let parts = ["\nuna salida", "con\ttexto", "con\0trol", &overflowed];
        let mut burst = None;
        Burst::receive(
            &mut burst,
            true,
            ObjectId::new(1).unwrap(),
            parts.into_iter(),
            Instant::now(),
        )
        .unwrap();
        assert_eq!(
            burst.as_ref().unwrap().phrase.as_str(),
            "una salida con texto"
        );
    }

    #[test]
    fn keeps_whole_words_when_buffer_overflows() {
        let previous = "á".repeat(120);
        let mut phrase = TerminalPhrase::new();
        append_words(
            &mut phrase,
            &mut Missing::Nothing,
            [previous.as_str(), "última", "palabra completa"].into_iter(),
            true,
        )
        .unwrap();
        assert_eq!(phrase.as_str(), "última palabra completa");
    }

    // A long path alone is still said, in part and with a notice, with both kinds of output.
    #[test]
    fn a_word_that_does_not_fit_alone_is_cut_and_told() {
        let path = "/ñ".repeat(CAPACITY_PHRASE_FOCUS);
        for adaptive in [true, false] {
            let mut burst = None;
            let object = ObjectId::new(1).unwrap();
            let texts = [path.as_str()].into_iter();
            Burst::receive(&mut burst, adaptive, object, texts, Instant::now()).unwrap();
            let mut burst = burst.unwrap();
            burst.mark_cut(SessionLanguage::English, adaptive).unwrap();
            let phrase = burst.phrase.as_str();
            assert!(phrase.starts_with("/ñ/ñ"), "{adaptive}");
            assert!(phrase.ends_with(". There is more text."), "{adaptive}");
        }
    }

    // A path that is left out beside other words is told, wherever it is.
    #[test]
    fn a_word_left_out_beside_others_is_told() {
        let path = "/ñ".repeat(CAPACITY_PHRASE_FOCUS);
        let long = "uno ".repeat(CAPACITY_PHRASE_FOCUS / 4);
        for adaptive in [true, false] {
            for (texts, start) in [
                (["Error", path.as_str()], "Error. Hay más texto."),
                ([path.as_str(), "error"], "error. Hay más texto."),
                ([long.as_str(), path.as_str()], "uno uno"),
            ] {
                let mut burst = None;
                let object = ObjectId::new(1).unwrap();
                let words = texts.into_iter();
                Burst::receive(&mut burst, adaptive, object, words, Instant::now()).unwrap();
                let mut burst = burst.unwrap();
                burst.mark_cut(SessionLanguage::Spanish, adaptive).unwrap();
                let phrase = burst.phrase.as_str();
                assert!(phrase.starts_with(start), "{adaptive} {phrase}");
                assert!(phrase.ends_with(". Hay más texto."), "{adaptive} {phrase}");
            }
        }
    }

    #[test]
    fn burst_interval_follows_cadence_with_limits() {
        let startup_state = Instant::now();
        let navigation_target = ObjectId::new(1).unwrap();
        let brief = startup_state + Duration::from_millis(8);
        let mut burst = None;
        Burst::receive(
            &mut burst,
            true,
            navigation_target,
            ["Ana"].into_iter(),
            startup_state,
        )
        .unwrap();
        Burst::receive(
            &mut burst,
            true,
            navigation_target,
            ["Luz"].into_iter(),
            brief,
        )
        .unwrap();
        assert_eq!(
            burst.as_ref().map(Burst::deadline),
            Some(brief + MINIMUM_PAUSE)
        );
    }

    #[test]
    fn burst_extends_to_its_limit() {
        let mut burst = None;
        let startup_state = Instant::now();
        let navigation_target = ObjectId::new(1).unwrap();
        for milliseconds in [0, 40, 80, 110] {
            Burst::receive(
                &mut burst,
                true,
                navigation_target,
                ["faro"].into_iter(),
                startup_state + Duration::from_millis(milliseconds),
            )
            .unwrap();
        }
        assert_eq!(
            burst.as_ref().map(Burst::deadline),
            Some(startup_state + BURST_LIMIT)
        );
        assert_eq!(
            burst.as_ref().unwrap().phrase.as_str(),
            "faro faro faro faro"
        );
    }
}
