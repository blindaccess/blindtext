mod heard_line;
mod keys;

use std::error::Error;
use std::fmt::{self, Write as _};
use std::time::{Duration, Instant};

use domain::{ClassAnnouncement, EchoMode, ObjectId, Preferences, Role, TextFixed};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::Mirror;
use infrastructure_speech::ErrorEngineSpeech;
use messages::language::SessionLanguage;
use messages::screen_reader::text_cut;
use messages::speak_focus::CAPACITY_PHRASE_FOCUS;

use super::super::input_entry::EventOfInput;
use super::ReaderLoop;
use super::text_cursor::MASK_CONTROL;

use heard_line::HeardLine;
use keys::TerminalKeys;

const PAUSE_BETWEEN_FRAGMENTS: Duration = Duration::from_millis(45);
const MINIMUM_PAUSE: Duration = Duration::from_millis(20);
const MAXIMUM_PAUSE: Duration = Duration::from_millis(85);
const BURST_LIMIT: Duration = Duration::from_millis(120);
/// Room that a cut word leaves for the notice that there is more.
const CUT_NOTICE_ROOM: usize = 32;

type TerminalPhrase = TextFixed<CAPACITY_PHRASE_FOCUS>;

pub(super) struct OutputPending {
    burst: Option<Burst>,
    batch: Option<TerminalBatch>,
    keys: TerminalKeys,
    cutoff: Option<u64>,
    line_heard: HeardLine,
    adaptive: bool,
}

impl Default for OutputPending {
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

struct TerminalBatch {
    focus: ObjectId,
    focus_from: Option<Instant>,
}

struct Burst {
    accessible_object: ObjectId,
    last_item: Instant,
    deadline: Instant,
    limit: Instant,
    phrase: TerminalPhrase,
    full: bool,
    /// The phrase is only the start of a word that does not fit.
    cut: bool,
}

impl OutputPending {
    pub(super) fn configure(&mut self, adaptive: bool) {
        self.adaptive = adaptive;
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.burst.as_ref().map(|burst| burst.deadline)
    }

    pub(super) fn discard_item(&mut self) {
        self.burst = None;
    }

    fn keep_from_focus(&mut self, navigation_target: Option<ObjectId>) {
        if self
            .burst
            .as_ref()
            .is_some_and(|burst| Some(burst.accessible_object) != navigation_target)
        {
            self.discard_item();
        }
    }

    fn receive<'a>(
        burst: &mut Option<Burst>,
        adaptive: bool,
        accessible_object: ObjectId,
        texts: impl Iterator<Item = &'a str>,
        currently: Instant,
    ) -> fmt::Result {
        let mut words = texts
            .flat_map(str::split_whitespace)
            .filter(|lexical_item| !lexical_item.chars().any(char::is_control))
            .peekable();
        if words.peek().is_none() {
            return Ok(());
        }
        let burst = burst.get_or_insert_with(|| Burst {
            accessible_object,
            last_item: currently,
            deadline: currently,
            limit: currently + BURST_LIMIT,
            phrase: TerminalPhrase::new_item(),
            full: false,
            cut: false,
        });
        burst.lengthen(currently, adaptive);
        if !burst.full {
            burst.full = !append_words(&mut burst.phrase, &mut burst.cut, words, adaptive)?;
        }
        Ok(())
    }
}

impl Burst {
    // Tell that there is more after a word that was cut.
    fn mark_cut(&mut self, language: SessionLanguage) -> fmt::Result {
        if std::mem::take(&mut self.cut) {
            write!(self.phrase, ". {}", text_cut(language))?;
        }
        Ok(())
    }

    fn lengthen(&mut self, currently: Instant, adaptive: bool) {
        let interval = currently.saturating_duration_since(self.last_item);
        let pause = if adaptive && !interval.is_zero() {
            interval
                .saturating_mul(2)
                .clamp(MINIMUM_PAUSE, MAXIMUM_PAUSE)
        } else {
            PAUSE_BETWEEN_FRAGMENTS
        };
        self.last_item = currently;
        self.deadline = (currently + pause).min(self.limit);
    }
}

impl ReaderLoop {
    /// Keeps the terminal and the time of its focus for after draining the keyboard.
    pub(super) fn prepare_terminal_batch(&mut self, focus_from: Option<Instant>) {
        let focus = self.focused_terminal();
        let terminal = &mut self.announcement.terminal;
        terminal.keep_from_focus(focus);
        terminal.keys.keep_focus(focus);
        terminal.batch = focus.map(|focus| TerminalBatch { focus, focus_from });
    }

    /// Remembers which key may appear as echo when the reader's echo is off.
    pub(super) fn record_terminal_key(&mut self, input: &EventOfInput) {
        let (Some(focus), Some(key)) = (self.focused_terminal(), self.origin_state.last_key())
        else {
            return;
        };
        let character = input.input_event.character().filter(|character| {
            !character.is_control() && input.input_event.current_status & MASK_CONTROL == 0
        });
        self.announcement
            .terminal
            .keys
            .record(focus, character, key);
    }

    /// Discards the voice accumulated by Control and the older fragments of the same batch.
    pub(super) fn cut_terminal_output(&mut self) {
        let terminal = &mut self.announcement.terminal;
        terminal.discard_item();
        terminal.keys.keep_focus(None);
        terminal.cutoff = self.origin_state.last_key().map(|key| key.arrival_ns);
    }

    /// On reconnecting, keeps the preference and forgets the marks of the previous bus.
    pub(super) fn reset_terminal_output(&mut self) {
        let adaptive = self.announcement.terminal.adaptive;
        self.announcement.terminal = OutputPending {
            adaptive,
            ..OutputPending::default()
        };
    }

    /// Groups insertions that follow the focus and the cut, except the identified echo.
    pub(super) fn receive_terminal_output(&mut self) -> Result<(), Box<dyn Error>> {
        let terminal = &mut self.announcement.terminal;
        let Some(batch) = terminal.batch.take() else {
            return Ok(());
        };
        let source = ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        };
        let cutoff = terminal.cutoff;
        let echo_off = self.reverberation == EchoMode::No;
        let output =
            self.verification_batch
                .displayable_with_time()
                .filter_map(|(event, _, hour)| {
                    let timestamp = self.indicator.nanos_de(hour);
                    (event.accessible_object == source
                        && (event.class_kind, event.value_type, event.detail)
                            == ("Object", "TextChanged", "insert")
                        && batch.focus_from.is_none_or(|focus_from| hour >= focus_from)
                        && cutoff.is_none_or(|cutoff| timestamp > cutoff))
                    .then(|| event.text_of_value().map(|text| (text, timestamp)))
                    .flatten()
                });
        let keys = &mut terminal.keys;
        let says_spaces = matches!(
            self.reverberation,
            EchoMode::ConfirmedItem | EchoMode::Immediate
        );
        let mut spaces = [None; keys::CAPACITY];
        let mut free = spaces.iter_mut();
        let filtered = output.filter_map(|(text, timestamp)| {
            if says_spaces && let Some(cause) = keys.consume_space(text, timestamp) {
                free.next()
                    .into_iter()
                    .for_each(|place| *place = Some(cause));
            }
            (!echo_off || !keys.consume_echo(text, timestamp)).then_some(text)
        });
        OutputPending::receive(
            &mut terminal.burst,
            terminal.adaptive,
            batch.focus,
            filtered,
            Instant::now(),
        )?;
        self.say_typed_spaces(spaces)
    }

    // A space has no word that tells it, so each one is said for its key.
    fn say_typed_spaces(
        &mut self,
        causes: [Option<u32>; keys::CAPACITY],
    ) -> Result<(), Box<dyn Error>> {
        for cause in causes.into_iter().flatten() {
            self.origin_state.claim(cause);
            self.say_echo(' ', cause)?;
        }
        Ok(())
    }

    pub(super) fn advance_terminal_output(&mut self) -> Result<(), Box<dyn Error>> {
        let listing = self
            .announcement
            .terminal
            .deadline()
            .is_some_and(|deadline| Instant::now() >= deadline);
        if !listing || !self.voice.accepts_terminal_output() {
            return Ok(());
        }
        self.discard_heard_output();
        let Some(mut burst) = self.announcement.terminal.burst.take() else {
            return Ok(());
        };
        if !burst.phrase.is_empty() && self.focused_terminal() == Some(burst.accessible_object) {
            burst.mark_cut(self.voice.language())?;
            self.say_output_terminal(burst.phrase.as_str())?;
        }
        Ok(())
    }

    pub(super) fn focused_terminal(&self) -> Option<ObjectId> {
        let mirror = self.live.service_ref().mirror();
        let id = mirror.id_de(self.bus.as_str(), self.file_path.as_str())?;
        is_terminal(mirror, id)
            .then(|| self.focus_current())
            .flatten()
    }

    fn say_output_terminal(&mut self, phrase: &str) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.new_instance();
        self.voice.assign_cause(cause);
        match super::super::speech_output::announce(
            &mut self.voice,
            phrase,
            ClassAnnouncement::OutputTerminal,
        ) {
            Ok(()) => {
                self.journal.note(cause, phrase);
                self.last_order = Instant::now();
            }
            Err(ErrorEngineSpeech::QueueFull) => self.counters.rejections_queue += 1,
            Err(ErrorEngineSpeech::TextLong | ErrorEngineSpeech::TextWithNul) => {
                self.counters.declined_items += 1;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }
}

// Tell whether an object is a terminal now, because one that changes may become a password.
fn is_terminal(mirror: &Mirror, object: ObjectId) -> bool {
    mirror
        .accessible_object(object)
        .is_some_and(|view| view.as_domain().role == Role::Terminal)
}

// Add the words in order, and tell whether all of them were taken.
fn append_words<'a>(
    phrase: &mut TerminalPhrase,
    cut: &mut bool,
    words: impl Iterator<Item = &'a str>,
    adaptive: bool,
) -> Result<bool, fmt::Error> {
    for lexical_item in words {
        if lexical_item.len() > CAPACITY_PHRASE_FOCUS {
            keep_start(phrase, cut, lexical_item)?;
        } else if !add_word(phrase, cut, lexical_item, adaptive)? {
            return Ok(false);
        }
    }
    Ok(true)
}

// Without any other word, keep the start of one that does not fit.
fn keep_start(phrase: &mut TerminalPhrase, cut: &mut bool, word: &str) -> fmt::Result {
    if phrase.is_empty() {
        phrase.write_str(start_of(word))?;
        *cut = true;
    }
    Ok(())
}

// Add a word that fits, which takes the place of a cut one; a fixed output stops when full.
fn add_word(
    phrase: &mut TerminalPhrase,
    cut: &mut bool,
    word: &str,
    adaptive: bool,
) -> Result<bool, fmt::Error> {
    if std::mem::take(cut) {
        phrase.clear();
    }
    let space = CAPACITY_PHRASE_FOCUS - word.len();
    if !phrase.is_empty() && space <= phrase.len() {
        if !adaptive {
            return Ok(false);
        }
        keep_end(phrase, space.saturating_sub(1))?;
    }
    if !phrase.is_empty() {
        phrase.write_char(' ')?;
    }
    phrase.write_str(word)?;
    Ok(true)
}

// The start of a long word, up to a whole character.
fn start_of(word: &str) -> &str {
    let mut end = word.len().min(CAPACITY_PHRASE_FOCUS - CUT_NOTICE_ROOM);
    while !word.is_char_boundary(end) {
        end -= 1;
    }
    &word[..end]
}

fn keep_end(phrase: &mut TerminalPhrase, space: usize) -> fmt::Result {
    let mut pending_queue = phrase.as_str();
    while pending_queue.len() > space {
        pending_queue = pending_queue
            .split_once(' ')
            .map_or("", |(_, remainder)| remainder);
    }
    let mut new_instance = TerminalPhrase::new_item();
    new_instance.write_str(pending_queue)?;
    *phrase = new_instance;
    Ok(())
}

#[cfg(test)]
mod test_suite {
    use super::super::test_events::{declare_old, mirror_with};
    use super::*;

    // Nothing that it writes is said once the application tells that it has another role.
    #[test]
    fn an_object_that_changes_is_no_longer_a_terminal() {
        let mut mirror = mirror_with(":1.7", "/terminal", "", Role::Terminal);
        let object = mirror.id_de(":1.7", "/terminal").unwrap();
        assert!(is_terminal(&mirror, object));
        declare_old(&mut mirror, ":1.7", "/terminal", "accessible-role");
        assert!(!is_terminal(&mirror, object));
    }

    #[test]
    fn combines_lines_without_controls_or_partial_words() {
        let overflowed = "ñ".repeat(CAPACITY_PHRASE_FOCUS);
        let parts = ["\nuna salida", "con\ttexto", "con\0trol", &overflowed];
        let mut pending = OutputPending::default();
        OutputPending::receive(
            &mut pending.burst,
            pending.adaptive,
            ObjectId::new_item(1).unwrap(),
            parts.into_iter(),
            Instant::now(),
        )
        .unwrap();
        assert_eq!(
            pending.burst.unwrap().phrase.as_str(),
            "una salida con texto"
        );
    }

    #[test]
    fn keeps_whole_words_when_buffer_overflows() {
        let previous = "á".repeat(120);
        let mut phrase = TerminalPhrase::new_item();
        append_words(
            &mut phrase,
            &mut false,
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
            let object = ObjectId::new_item(1).unwrap();
            let texts = [path.as_str()].into_iter();
            OutputPending::receive(&mut burst, adaptive, object, texts, Instant::now()).unwrap();
            let mut burst = burst.unwrap();
            burst.mark_cut(SessionLanguage::English).unwrap();
            let phrase = burst.phrase.as_str();
            assert!(phrase.starts_with("/ñ/ñ"), "{adaptive}");
            assert!(phrase.ends_with(". There is more text."), "{adaptive}");
        }
    }

    #[test]
    fn burst_interval_follows_cadence_with_limits() {
        let startup_state = Instant::now();
        let navigation_target = ObjectId::new_item(1).unwrap();
        let brief = startup_state + Duration::from_millis(8);
        let mut pending = OutputPending::default();
        OutputPending::receive(
            &mut pending.burst,
            pending.adaptive,
            navigation_target,
            ["Ana"].into_iter(),
            startup_state,
        )
        .unwrap();
        OutputPending::receive(
            &mut pending.burst,
            pending.adaptive,
            navigation_target,
            ["Luz"].into_iter(),
            brief,
        )
        .unwrap();
        assert_eq!(pending.deadline(), Some(brief + MINIMUM_PAUSE));
    }

    #[test]
    fn burst_extends_to_its_limit() {
        let mut pending = OutputPending::default();
        let startup_state = Instant::now();
        let navigation_target = ObjectId::new_item(1).unwrap();
        for milliseconds in [0, 40, 80, 110] {
            OutputPending::receive(
                &mut pending.burst,
                pending.adaptive,
                navigation_target,
                ["faro"].into_iter(),
                startup_state + Duration::from_millis(milliseconds),
            )
            .unwrap();
        }
        assert_eq!(pending.deadline(), Some(startup_state + BURST_LIMIT));
        assert_eq!(
            pending.burst.unwrap().phrase.as_str(),
            "faro faro faro faro"
        );
    }
}
