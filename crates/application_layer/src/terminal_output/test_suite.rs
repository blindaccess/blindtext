use std::time::Duration;

use super::*;

const LANGUAGE: SessionLanguage = SessionLanguage::English;

fn terminal(id: u32) -> ObjectId {
    ObjectId::new(id).unwrap()
}

fn written(text: &str, hour: Instant, timestamp: u64) -> WrittenOutput<'_> {
    WrittenOutput {
        text,
        hour,
        timestamp,
    }
}

fn said(output: &mut TerminalOutput, focus: Option<ObjectId>, line: &str) -> Option<String> {
    let phrase = output.take(focus, line, LANGUAGE).unwrap();
    phrase.map(|phrase| phrase.as_str().to_owned())
}

// Only what comes after the focus and after the cut of the user is said, and only there.
#[test]
fn old_output_and_that_of_another_terminal_are_not_said() {
    let start = Instant::now();
    let before = start.checked_sub(Duration::from_millis(1)).unwrap();
    let mut output = TerminalOutput::default();
    output.cut(Some(100));
    let texts = || {
        [
            written("old", before, 200),
            written("cut", start, 100),
            written("new", start, 101),
        ]
        .into_iter()
    };
    // nothing is kept without a terminal in the focus
    output.receive(EchoMode::No, texts(), start).unwrap();
    assert_eq!(output.deadline(), None);
    output.follow_focus(Some(terminal(1)), Some(start));
    output.receive(EchoMode::No, texts(), start).unwrap();
    assert!(output.deadline().is_some_and(|deadline| deadline > start));
    assert_eq!(said(&mut output, Some(terminal(1)), ""), Some("new".into()));
    output.follow_focus(Some(terminal(1)), Some(start));
    output.receive(EchoMode::No, texts(), start).unwrap();
    assert_eq!(said(&mut output, Some(terminal(2)), ""), None);
    assert_eq!(output.deadline(), None);
}

// The line of the cursor says the command of an arrow, and a new key leaves that line behind.
#[test]
fn what_the_line_said_is_not_repeated() {
    let now = Instant::now();
    let focus = Some(terminal(1));
    let mut output = TerminalOutput::default();
    for (forgets, expected) in [(false, None), (true, Some("echo two".to_owned()))] {
        output.note_line_heard(focus, now);
        if forgets {
            output.forget_line_heard("ready echo two");
        }
        output.follow_focus(focus, None);
        let texts = [written("echo two", now, 1)].into_iter();
        output.receive(EchoMode::No, texts, now).unwrap();
        assert_eq!(said(&mut output, focus, "ready echo two"), expected);
    }
}

// With the echo off its letter is not said, and with the echo on its space is told by its cause.
#[test]
fn the_keys_of_the_user_are_told_apart() {
    let now = Instant::now();
    let focus = terminal(1);
    let key = |cause| Key {
        cause,
        arrival_ns: 100,
        answered: false,
    };
    for (mode, letter, phrase, space) in [
        (EchoMode::No, 'a', None, None),
        (EchoMode::Immediate, ' ', None, Some(7)),
        (EchoMode::Immediate, 'a', Some("a".to_owned()), None),
    ] {
        let mut output = TerminalOutput::default();
        output.follow_focus(Some(focus), None);
        output.note_key(focus, Some(letter), key(7));
        let mut bytes = [0; 4];
        let text = &*letter.encode_utf8(&mut bytes);
        let spaces = output
            .receive(mode, [written(text, now, 110)].into_iter(), now)
            .unwrap();
        assert_eq!(spaces[0], space);
        assert_eq!(said(&mut output, Some(focus), ""), phrase);
    }
}

// The marks of the previous bus are gone, and the choice of the user is not.
#[test]
fn a_new_bus_keeps_only_the_preference() {
    let now = Instant::now();
    let mut output = TerminalOutput::default();
    output.restart(Some(!output.adaptive));
    let chosen = output.adaptive;
    output.cut(Some(u64::MAX));
    output.restart(None);
    assert_eq!(output.adaptive, chosen);
    output.follow_focus(Some(terminal(1)), None);
    let texts = [written("hello", now, 1)].into_iter();
    output.receive(EchoMode::No, texts, now).unwrap();
    assert!(output.deadline().is_some());
}
