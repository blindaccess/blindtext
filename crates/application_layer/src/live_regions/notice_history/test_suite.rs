use std::fmt::Write as _;

use super::*;

// Arms a test phrase.
fn phrase(text: &str) -> NoticeText {
    let mut phrase = NoticeText::new();
    phrase.write_str(text).unwrap();
    phrase
}

// Build a notice without a keyboard cause for the history tests.
fn notice(object: ObjectId, text: &str, when: Instant) -> Notice {
    Notice {
        object,
        part: object,
        text: phrase(text),
        expansion: None,
        when,
        key: None,
    }
}

// No object of these tests contains another.
fn apart(_outer: ObjectId, _inner: ObjectId) -> bool {
    false
}

// Chromium reports a new message of a chat from the log, the message and each of its parts.
#[test]
fn a_message_is_not_said_again_by_its_parts() {
    let object = |id| ObjectId::new(id).unwrap();
    let (log, message, author) = (object(1), object(2), object(3));
    // The smaller identifier contains the greater one.
    let holds = |outer: ObjectId, inner: ObjectId| outer < inner;
    let start = Instant::now();
    let mut history = NoticeHistory::default();
    assert!(history.remember(notice(log, "Ana: hello.", start), holds));
    assert!(!history.remember(notice(message, "Ana: hello.", start), holds));
    assert!(!history.remember(notice(author, "Ana:", start), holds));
    assert!(history.remember(notice(log, "Luis: hello.", start), holds));
    let mut history = NoticeHistory::default();
    assert!(history.remember(notice(message, "Ana: hello.", start), holds));
    assert!(!history.remember(notice(log, "Ana: hello.", start), holds));
}

// Chromium tells of each part of a paragraph after its whole text. Two lines of a chat are not
// parts of each other.
#[test]
fn a_text_is_not_said_again_by_what_was_added_to_it() {
    let object = |id| ObjectId::new(id).unwrap();
    let start = Instant::now();
    let added = |region, part, text| Notice {
        part,
        ..notice(region, text, start)
    };
    let (paragraph, link) = (object(4), object(5));
    let holds = |outer: ObjectId, inner: ObjectId| outer == object(4) && inner == object(5);
    let mut history = NoticeHistory::default();
    assert!(history.remember(notice(paragraph, "Quedan tres lugares.", start), holds));
    assert!(!history.remember(added(paragraph, link, "tres"), holds));
    assert!(history.remember(added(paragraph, link, "cuatro"), holds));
    let (log, first, second) = (object(1), object(2), object(3));
    let holds = |outer: ObjectId, inner: ObjectId| outer == object(1) && inner != object(1);
    let mut history = NoticeHistory::default();
    assert!(history.remember(added(log, first, "Ana: hello."), holds));
    assert!(history.remember(added(log, second, "hello."), holds));
}

// Two people answer the same in a chat, and only the second answer of one of them is a repetition.
#[test]
fn two_equal_messages_of_a_chat_are_both_said() {
    let [log, first, second] = [1, 2, 3].map(|id| ObjectId::new(id).unwrap());
    let start = Instant::now();
    let holds = |outer: ObjectId, inner: ObjectId| outer == log && inner != log;
    let added = |part| Notice {
        part,
        ..notice(log, "Yes", start)
    };
    let mut history = NoticeHistory::default();
    assert!(history.remember(added(first), holds));
    assert!(history.remember(added(second), holds));
    assert!(!history.remember(added(second), holds));
    // the log that tells its own text again has nothing new
    assert!(!history.remember(notice(log, "Yes", start), holds));
    assert_eq!(history.notices.iter().flatten().count(), 2);
}

// A notice that nobody took leaves the nine ones before, and the user where they were.
#[test]
fn a_refused_notice_changes_nothing() {
    let mut history = NoticeHistory::default();
    let source = ObjectId::new(3).unwrap();
    let start = Instant::now();
    for index in 0..u64::try_from(HISTORY_LENGTH).unwrap() {
        let when = start + Duration::from_secs(index);
        assert!(history.remember(notice(source, &format!("{index}."), when), apart));
    }
    history.cursor = 4;
    let later = start + Duration::from_secs(60);
    assert!(history.remember(notice(source, "Other.", later), apart));
    assert_eq!(history.cursor, 0);
    history.forget_last();
    assert_eq!(history.cursor, 4);
    let texts: Vec<_> = history.notices.iter().flatten().collect();
    let texts: Vec<_> = texts.iter().map(|notice| notice.text.as_str()).collect();
    assert_eq!(
        texts,
        ["8.", "7.", "6.", "5.", "4.", "3.", "2.", "1.", "0."]
    );
}

// The words of a phrase of the history.
fn read(history: &mut NoticeHistory, movement: LiveRegionNavigation) -> Option<&str> {
    history.read(movement).map(|notice| notice.text.as_str())
}

// Keep different sources and later repetitions audible.
#[test]
fn repeated_delivery_from_same_source_is_said_once() {
    let mut history = NoticeHistory::default();
    let (first, other) = (ObjectId::new(7).unwrap(), ObjectId::new(8).unwrap());
    let start = Instant::now();
    assert!(history.remember(notice(first, "Payment received.", start), apart));
    let soon = start + Duration::from_millis(120);
    assert!(!history.remember(notice(first, "Payment received.", soon), apart));
    assert!(!history.remember(notice(first, " Payment received.\n", soon), apart));
    // A reused buffer can retain bytes beyond the spoken text.
    let mut item = notice(first, "Payment received. Extra", soon);
    item.text.clear();
    item.text.write_str("Payment received.").unwrap();
    assert!(!history.remember(item, apart));
    assert!(history.remember(notice(first, "Payment pending.", soon), apart));
    assert!(history.remember(notice(other, "Payment received.", soon), apart));
    let later = start + Duration::from_millis(900);
    assert!(history.remember(notice(first, "Payment received.", later), apart));
}

#[test]
fn history_walks_from_newest_and_stops_at_edges() {
    let mut history = NoticeHistory::default();
    let source = ObjectId::new(3).unwrap();
    let start = Instant::now();
    for (index, text) in ["Uno.", "Dos.", "Tres."].into_iter().enumerate() {
        let when = start + Duration::from_secs(u64::try_from(index).unwrap());
        assert!(history.remember(notice(source, text, when), apart));
    }
    assert_eq!(
        read(&mut history, LiveRegionNavigation::Last),
        Some("Tres.")
    );
    assert_eq!(
        read(&mut history, LiveRegionNavigation::Previous),
        Some("Dos.")
    );
    assert_eq!(
        read(&mut history, LiveRegionNavigation::Previous),
        Some("Uno.")
    );
    assert_eq!(read(&mut history, LiveRegionNavigation::Previous), None);
    assert_eq!(read(&mut history, LiveRegionNavigation::Next), Some("Dos."));
    assert_eq!(
        read(&mut history, LiveRegionNavigation::Next),
        Some("Tres.")
    );
    assert_eq!(read(&mut history, LiveRegionNavigation::Next), None);
    assert_eq!(
        read(&mut history, LiveRegionNavigation::Previous),
        Some("Dos.")
    );
}

// An editor tells the same error in its two alternating status regions and in its marker.
#[test]
fn a_status_is_not_repeated_for_the_same_key() {
    let object = |id| ObjectId::new(id).unwrap();
    let start = Instant::now();
    let is_status = |id: ObjectId| id.number() < 3;
    let mut history = NoticeHistory::default();
    let told = Notice {
        key: Some(7),
        ..notice(object(1), "Error: missing name.", start)
    };
    assert!(history.remember(told, apart));
    let later = |id, text, key, milliseconds| Notice {
        key,
        ..notice(
            object(id),
            text,
            start + Duration::from_millis(milliseconds),
        )
    };
    for (id, text, key, after, is_marker, expected) in [
        (2, "Error: missing name.", Some(7), 100, false, true),
        (2, "Error: missing name.", Some(8), 100, false, false),
        (2, "Error: missing name.", Some(7), 501, false, false),
        (2, "missing name", Some(7), 100, false, false),
        (3, " missing name ", Some(7), 100, true, true),
        // an object that is neither says what it has
        (3, "Error: missing name.", Some(7), 100, false, false),
    ] {
        let next = later(id, text, key, after);
        assert_eq!(
            history.repeats_status(&next, is_marker, is_status),
            expected
        );
    }
}

// Two orders find the same mistake, and each one is answered. A repeated status of one order is not.
#[test]
fn the_same_status_answers_each_key() {
    let bar = ObjectId::new(1).unwrap();
    let start = Instant::now();
    let mut history = NoticeHistory::default();
    for (key, after, is_new) in [(7, 0, true), (7, 100, false), (8, 200, true)] {
        let told = Notice {
            key: Some(key),
            ..notice(bar, "Missing name.", start + Duration::from_millis(after))
        };
        assert_eq!(history.remember_status(told, apart), is_new);
    }
}

// A message that became a password is not read again, and one with a password inside keeps its own words.
#[test]
fn what_is_secret_now_is_not_read_again() {
    let [region, part, inside] = [1, 2, 3].map(|id| ObjectId::new(id).unwrap());
    let mut objects = [None; super::super::MAXIMUM_EMBEDDED];
    objects[0] = Some(inside);
    let told = Notice {
        part,
        expansion: Some(Expansion {
            objects,
            own: phrase("Your code is"),
        }),
        ..notice(region, "Your code is 1234", Instant::now())
    };
    let words = |secret: Option<ObjectId>| {
        let words = told.public_words(|object| Some(object) != secret);
        words.map(NoticeText::as_str)
    };
    assert_eq!(words(None), Some("Your code is 1234"));
    assert_eq!(words(Some(inside)), Some("Your code is"));
    assert_eq!(words(Some(part)), None);
    assert_eq!(words(Some(region)), None);
}
