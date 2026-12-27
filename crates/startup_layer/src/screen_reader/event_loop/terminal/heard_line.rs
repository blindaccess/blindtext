//! What a terminal writes and the line of its cursor has already said.

use std::time::{Duration, Instant};

use domain::ObjectId;

use super::super::ReaderLoop;

/// How late an event may tell what the line already had.
const LATE_EVENT: Duration = Duration::from_millis(100);

/// The last cursor line said in a terminal, until the next key.
#[derive(Default)]
pub(super) struct HeardLine(Option<(ObjectId, Instant)>);

impl HeardLine {
    fn note(&mut self, terminal: Option<ObjectId>, currently: Instant) {
        self.0 = terminal.map(|terminal| (terminal, currently));
    }

    // Whether an output that arrived at this moment could be in the line.
    fn covers(&self, terminal: ObjectId, arrival: Instant) -> bool {
        self.0
            .is_some_and(|(heard, said)| heard == terminal && arrival <= said + LATE_EVENT)
    }
}

impl ReaderLoop {
    // Remember that the line of the cursor was said.
    pub(in super::super) fn note_line_heard(&mut self) {
        let terminal = self.focused_terminal();
        self.announcement
            .terminal
            .line_heard
            .note(terminal, Instant::now());
    }

    // A new key brings its own line and its own output.
    pub(in super::super) fn forget_line_heard(&mut self) {
        self.discard_heard_output();
        self.announcement.terminal.line_heard = HeardLine::default();
    }

    // An arrow in a shell writes the same command that its line has just said.
    pub(super) fn discard_heard_output(&mut self) {
        let terminal = &mut self.announcement.terminal;
        let line = self.spoken_text.buffer.as_str();
        if terminal.burst.as_ref().is_some_and(|burst| {
            let covered = terminal
                .line_heard
                .covers(burst.accessible_object, burst.last_item);
            covered && line_says(line, burst.phrase.as_str())
        }) {
            terminal.discard_item();
        }
    }
}

// Whether the line contains the phrase, whose words are joined with one space.
fn line_says(line: &str, phrase: &str) -> bool {
    line.char_indices()
        .any(|(start, _)| starts_with(&line[start..], phrase))
}

// Compare from the start, and take several spaces of the line as one.
fn starts_with(line: &str, phrase: &str) -> bool {
    let mut line = line.chars().peekable();
    phrase.chars().all(|expected| {
        let Some(found) = line.next() else {
            return false;
        };
        if !found.is_whitespace() {
            return found == expected;
        }
        while line.next_if(|next| next.is_whitespace()).is_some() {}
        expected == ' '
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_of_the_history_is_in_its_line() {
        assert!(line_says("ready echo second\n", "echo second"));
        // VTE leaves out the letters that did not change.
        assert!(line_says("ready echo second\n", "secon"));
        assert!(line_says("año  2026\tenero", "año 2026 enero"));
    }

    #[test]
    fn other_output_is_not_in_the_line() {
        assert!(!line_says("ready ls", "ls first.txt"));
        assert!(!line_says("> Reject the change", "Working for 7 seconds"));
        assert!(!line_says("", "first"));
        assert!(!line_says("first second", "firstsecond"));
    }

    #[test]
    fn output_after_the_line_is_new() {
        let [terminal, other] = [1, 2].map(|id| ObjectId::new_item(id).unwrap());
        let said = Instant::now();
        let mut line = HeardLine::default();
        assert!(!line.covers(terminal, said));
        line.note(Some(terminal), said);
        assert!(line.covers(terminal, said + LATE_EVENT));
        assert!(!line.covers(terminal, said + LATE_EVENT * 2));
        assert!(!line.covers(other, said));
        line.note(None, said);
        assert!(!line.covers(terminal, said));
    }
}
