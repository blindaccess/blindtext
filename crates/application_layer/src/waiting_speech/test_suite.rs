//! What waits is said in order, in its place, and only while it matters.

use super::*;
use crate::live_regions::ReadyRegion;

#[test]
fn announcements_wait_in_order_until_a_key_silences_them() {
    let mut unsaid = WaitingSpeech::default();
    let polite = ClassAnnouncement::AnnouncementPolite;
    assert!(unsaid.keep("Uno.", polite, (Some(1), Scope::Anywhere), Instant::now()));
    assert!(unsaid.keep("Dos.", polite, (Some(1), Scope::Anywhere), Instant::now()));
    assert!(unsaid.keep("Tres.", polite, (Some(1), Scope::Anywhere), Instant::now()));
    assert_eq!(
        unsaid
            .take_next(Some(1), WebPlace::Outside)
            .unwrap()
            .text
            .as_str(),
        "Uno."
    );
    assert_eq!(
        unsaid
            .take_next(Some(1), WebPlace::Outside)
            .unwrap()
            .text
            .as_str(),
        "Dos."
    );
    // the third one still waits, and it does not come back with the key from before
    assert!(unsaid.take_next(Some(2), WebPlace::Outside).is_none());
    assert!(unsaid.take_next(Some(1), WebPlace::Outside).is_none());
}

#[test]
fn urgent_announcements_that_arrive_together_do_not_cut_each_other() {
    let mut unsaid = WaitingSpeech::default();
    let (urgent, polite) = (
        ClassAnnouncement::AnnouncementAssertive,
        ClassAnnouncement::AnnouncementPolite,
    );
    let start = Instant::now();
    assert_eq!(unsaid.paced(urgent, start, Some(1)), urgent);
    // nothing has been cut until the voice takes one
    assert_eq!(unsaid.paced(urgent, start, Some(1)), urgent);
    unsaid.note_taken(urgent, start, Some(1));
    let soon = start + Duration::from_millis(300);
    assert_eq!(unsaid.paced(urgent, soon, Some(1)), polite);
    assert_eq!(unsaid.paced(polite, soon, Some(1)), polite);
    assert_eq!(unsaid.paced(urgent, soon, Some(2)), urgent);
    // the same key only waits for a second
    let almost = start + Duration::from_millis(999);
    assert_eq!(unsaid.paced(urgent, almost, Some(1)), polite);
    assert_eq!(unsaid.paced(urgent, start + TOGETHER, Some(1)), urgent);
    let later = start + Duration::from_secs(3);
    assert_eq!(unsaid.paced(urgent, later, Some(2)), urgent);
}

// The only notice that the shortcuts do not work outlives a key, until the keyboard comes back.
#[test]
fn a_notice_of_the_reader_is_not_silenced_by_a_key() {
    let mut unsaid = WaitingSpeech::default();
    let polite = ClassAnnouncement::AnnouncementPolite;
    for (phrase, scope) in [
        ("Page.", Scope::Anywhere),
        ("No shortcuts.", Scope::Keyboard),
        ("No real time.", Scope::Reader),
    ] {
        assert!(unsaid.keep(phrase, polite, (Some(1), scope), Instant::now()));
    }
    assert!(unsaid.has_current(Some(2)));
    assert_eq!(unsaid.waiting[0].text.as_str(), "No shortcuts.");
    unsaid.leave_if(|scope| scope == Scope::Keyboard);
    let next = unsaid.take_next(Some(3), WebPlace::Outside).unwrap();
    assert_eq!(next.text.as_str(), "No real time.");
    assert_eq!(unsaid.occupancy(), Occupancy::Empty);
}

// The title of a page tab is of no use in another control, or after another tab.
#[test]
fn a_choice_waits_only_for_its_focus() {
    let mut unsaid = WaitingSpeech::default();
    let class_kind = ClassAnnouncement::Focus;
    let focus = ObjectId::new(1).unwrap();
    let here = |focus| UserPlace {
        web: WebPlace::Outside,
        application: Scope::of_application(":1.7"),
        focus,
        public_focus: focus,
    };
    let title = |unsaid: &mut WaitingSpeech, text| {
        unsaid.leave_if(|scope| matches!(scope, Scope::Choice(_)));
        assert!(unsaid.keep(
            text,
            class_kind,
            (Some(1), Scope::Choice(focus)),
            Instant::now()
        ));
    };
    title(&mut unsaid, "News");
    title(&mut unsaid, "Mail");
    unsaid.stay_in(&here(Some(focus)), Instant::now(), |_| true);
    let next = unsaid.take_next(Some(1), WebPlace::Outside).unwrap();
    assert_eq!(next.text.as_str(), "Mail");
    assert_eq!(unsaid.occupancy(), Occupancy::Empty);
    for other in [None, ObjectId::new(2)] {
        title(&mut unsaid, "Mail");
        unsaid.stay_in(&here(other), Instant::now(), |_| true);
        assert_eq!(unsaid.occupancy(), Occupancy::Empty);
    }
}

// With a full voice the urgent one waits too, before the others, and the next one follows it.
#[test]
fn an_urgent_announcement_waits_in_the_first_place() {
    let mut unsaid = WaitingSpeech::default();
    let (urgent, polite) = (
        ClassAnnouncement::AnnouncementAssertive,
        ClassAnnouncement::AnnouncementPolite,
    );
    assert!(unsaid.keep("Later.", polite, (None, Scope::Anywhere), Instant::now()));
    assert!(unsaid.keep("Fire.", urgent, (None, Scope::Anywhere), Instant::now()));
    let now = Instant::now();
    assert_eq!(unsaid.paced(urgent, now, None), polite);
    assert!(unsaid.keep("Water.", polite, (None, Scope::Anywhere), Instant::now()));
    let order: Vec<_> = unsaid.waiting.iter().map(|phrase| phrase.text).collect();
    let order: Vec<_> = order.iter().map(NoticeText::as_str).collect();
    assert_eq!(order, ["Fire.", "Later.", "Water."]);
}

// What a page or an application could not say is not said once the user is in another one, nor
// while nobody knows where the user is.
#[test]
fn what_waits_is_only_said_in_its_place() {
    let page = |id| ObjectId::new(id).unwrap();
    let polite = ClassAnnouncement::AnnouncementPolite;
    let own = Scope::of_application(":1.7");
    let said = |place, application| {
        let mut unsaid = WaitingSpeech::default();
        for (phrase, scope) in [
            ("Page.", Scope::Page(page(1))),
            ("Bar.", own),
            ("Desktop.", Scope::Anywhere),
        ] {
            assert!(unsaid.keep(phrase, polite, (None, scope), Instant::now()));
        }
        let focus = None;
        let here = UserPlace {
            web: place,
            application,
            focus,
            public_focus: focus,
        };
        unsaid.stay_in(&here, Instant::now(), |_| true);
        let taken = std::iter::from_fn(|| unsaid.take_next(None, place));
        let taken: Vec<_> = taken.map(|phrase| phrase.text).collect();
        let phrases = taken.iter().map(NoticeText::as_str).collect::<Vec<_>>();
        (phrases.join(" "), unsaid.waiting.len())
    };
    let other = Scope::of_application(":1.8");
    for (place, application, expected, held) in [
        (WebPlace::Inside(page(1)), own, "Page. Bar. Desktop.", 0),
        (WebPlace::Unknown, own, "Bar. Desktop.", 1),
        (WebPlace::Inside(page(2)), own, "Bar. Desktop.", 0),
        (WebPlace::Outside, other, "Desktop.", 0),
    ] {
        assert_eq!(said(place, application), (expected.to_owned(), held));
    }
}

// What a region said waits as its page does, and it goes away if one of its objects may be a password.
#[test]
fn what_a_region_says_waits_while_its_objects_are_public() {
    let [page, part, other] = [1, 2, 3].map(|id| ObjectId::new(id).unwrap());
    let ready = ReadyRegion {
        region: page,
        part,
        politeness: domain::LivePoliteness::Polite,
        text: NoticeText::new(),
        arrival: Instant::now(),
        expansion: None,
    };
    let sources = PhraseSources::of(&ready);
    let scope = Scope::Region { page, sources };
    let polite = ClassAnnouncement::AnnouncementPolite;
    for (web, secret, is_said, is_held) in [
        (WebPlace::Inside(page), other, true, false),
        (WebPlace::Inside(page), part, false, false),
        (WebPlace::Inside(other), other, false, false),
        (WebPlace::Unknown, other, false, true),
    ] {
        let mut unsaid = WaitingSpeech::default();
        assert!(unsaid.keep("Code 1234.", polite, (None, scope), Instant::now()));
        let here = UserPlace {
            web,
            application: Scope::of_application(":1.7"),
            focus: None,
            public_focus: None,
        };
        unsaid.stay_in(&here, Instant::now(), |scope| match scope {
            Scope::Region { sources, .. } => sources.are_public(|object| object != secret),
            _ => true,
        });
        assert_eq!(unsaid.take_next(None, web).is_some(), is_said);
        assert_eq!(unsaid.waiting.len(), usize::from(is_held));
    }
}

// Nobody waits for ever to know where the user is.
#[test]
fn what_a_page_says_does_not_wait_for_ever() {
    let page = ObjectId::new(1).unwrap();
    let polite = ClassAnnouncement::AnnouncementPolite;
    let mut unsaid = WaitingSpeech::default();
    assert!(unsaid.keep("Page.", polite, (None, Scope::Page(page)), Instant::now()));
    for (after, held) in [(LONGEST_HOLD / 2, 1), (LONGEST_HOLD * 2, 0)] {
        let here = UserPlace {
            web: WebPlace::Unknown,
            application: Scope::of_application(":1.7"),
            focus: None,
            public_focus: None,
        };
        unsaid.stay_in(&here, Instant::now() + after, |_| true);
        assert_eq!(unsaid.waiting.len(), held);
    }
}

// What belongs to a control, to a window or to the switcher goes away with it.
#[test]
fn what_waits_goes_away_with_its_owner() {
    let object = |id| ObjectId::new(id).unwrap();
    let class = ClassAnnouncement::ContinuationFocus;
    let mut unsaid = WaitingSpeech::default();
    for scope in [
        Scope::Object(object(1)),
        Scope::Window(object(2)),
        Scope::Switcher,
    ] {
        assert!(unsaid.keep("Text.", class, (None, scope), Instant::now()));
    }
    let here = |id| UserPlace {
        web: WebPlace::Outside,
        application: Scope::of_application(":1.7"),
        focus: Some(object(id)),
        public_focus: Some(object(id)),
    };
    unsaid.stay_in(&here(1), Instant::now(), |_| true);
    assert_eq!(unsaid.waiting.len(), 3);
    unsaid.stay_in(&here(9), Instant::now(), |_| true);
    unsaid.stay_in(&here(9), Instant::now(), |scope| {
        scope != Scope::Window(object(2))
    });
    unsaid.leave_if(|scope| scope == Scope::Switcher);
    assert_eq!(unsaid.occupancy(), Occupancy::Empty);
}

// A letter that waits is not said once its field may be a password, although it keeps the focus.
#[test]
fn an_echo_waits_only_while_its_field_is_public() {
    let field = ObjectId::new(1).unwrap();
    let polite = ClassAnnouncement::AnnouncementPolite;
    for (public_focus, expected) in [
        (Some(field), &["letter", "notice"][..]),
        (None, &["notice"]),
    ] {
        let mut unsaid = WaitingSpeech::default();
        for (text, scope) in [
            ("letter", Scope::Echo(field)),
            ("notice", Scope::Object(field)),
        ] {
            assert!(unsaid.keep(text, polite, (None, scope), Instant::now()));
        }
        let here = UserPlace {
            web: WebPlace::Outside,
            application: Scope::of_application(":1.7"),
            focus: Some(field),
            public_focus,
        };
        unsaid.stay_in(&here, Instant::now(), |_| true);
        // the letter is the one that goes away, and not just one of the two
        let left: Vec<_> = unsaid.waiting.iter().map(|it| it.text.as_str()).collect();
        assert_eq!(left, expected);
    }
}

// The object that wrote a phrase, or announced it, may become a password while the phrase waits.
#[test]
fn a_phrase_waits_only_while_its_source_is_public() {
    let [focus, source] = [1, 2].map(|id| ObjectId::new(id).unwrap());
    let polite = ClassAnnouncement::AnnouncementPolite;
    let left = |public_focus, is_public: bool| {
        let mut unsaid = WaitingSpeech::default();
        for scope in [Scope::Written { focus, source }, Scope::Told(source)] {
            assert!(unsaid.keep("secreto", polite, (None, scope), Instant::now()));
        }
        assert!(unsaid.waits_with(focus) && !unsaid.waits_with(source));
        let here = UserPlace {
            web: WebPlace::Outside,
            application: Scope::of_application(":1.7"),
            focus: Some(focus),
            public_focus,
        };
        unsaid.stay_in(&here, Instant::now(), |_| is_public);
        unsaid.waiting.len()
    };
    assert_eq!(left(Some(focus), true), 2);
    assert_eq!(left(None, true), 1);
    assert_eq!(left(Some(focus), false), 0);
}

// An urgent notice takes the place of another one, and not of the only one about the keyboard.
#[test]
fn an_urgent_notice_does_not_take_the_place_of_the_keyboard() {
    let mut unsaid = WaitingSpeech::default();
    let (polite, urgent) = (
        ClassAnnouncement::AnnouncementPolite,
        ClassAnnouncement::AnnouncementAssertive,
    );
    for _ in 1..CAPACITY {
        assert!(unsaid.keep("Aviso.", polite, (None, Scope::Anywhere), Instant::now()));
    }
    assert!(unsaid.keep(
        "Sin atajos.",
        polite,
        (None, Scope::Keyboard),
        Instant::now()
    ));
    assert!(unsaid.keep("Fuego.", urgent, (None, Scope::Anywhere), Instant::now()));
    assert_eq!(unsaid.waiting.len(), CAPACITY);
    assert_eq!(unsaid.waiting[0].text.as_str(), "Fuego.");
    let is_kept = |scope| unsaid.waiting.iter().any(|phrase| phrase.scope == scope);
    assert!(is_kept(Scope::Keyboard));
}

#[test]
fn a_flood_is_limited() {
    let mut unsaid = WaitingSpeech::default();
    for _ in 0..CAPACITY {
        assert!(unsaid.keep(
            "Aviso.",
            ClassAnnouncement::Notification,
            (None, Scope::Anywhere),
            Instant::now()
        ));
    }
    assert!(!unsaid.keep(
        "Aviso.",
        ClassAnnouncement::Notification,
        (None, Scope::Anywhere),
        Instant::now()
    ));
    // but an urgent one always has a place
    let urgent = ClassAnnouncement::AnnouncementAssertive;
    assert!(unsaid.keep("Fire.", urgent, (None, Scope::Anywhere), Instant::now()));
    assert_eq!(unsaid.waiting.len(), CAPACITY);
}
