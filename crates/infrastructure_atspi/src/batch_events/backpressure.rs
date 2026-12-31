//! Loss checks and selective recovery of the mirror.

use crate::mirror_feed::MirrorFeed;
use accessible_mirror::{LimitsMirror, Mirror, interfaces::Interfaces, option_flags};
use domain::{ObjectId, State};
use infrastructure_dbus::MessageText;

use super::{BatchEvents, InputBatch};
use crate::event_channel::{InputChannel, ReceiverEvents, create_channel_events};
use crate::input_event::decode_event;
use crate::tests_common::{input_event, socket_available};

const A: &str = ":1.7";
const B: &str = ":1.8";
const OBJECT: &str = "/objeto";

fn prepare(mirror: &mut Mirror, bus: &str) -> ObjectId {
    mirror.register_application(bus).unwrap();
    let mut editor = mirror.edit(bus, OBJECT).unwrap();
    editor.index_card(bus, "", 0, Some((bus, "/org/a11y/atspi/null")));
    editor.role(43);
    editor.states(domain::StateSet::from_bits(0));
    editor.interfaces(Interfaces::default());
    mirror.id_of(bus, OBJECT).unwrap()
}

fn apply_batches(
    receiver: &mut ReceiverEvents,
    mirror: &mut Mirror,
    object_to: ObjectId,
) -> (usize, usize) {
    let mut verification_batch = BatchEvents::new();
    let (mut alerts, mut focuses) = (0, 0);
    while verification_batch.populate(receiver) != 0 {
        verification_batch.sort_items(|input_entry| match input_entry {
            InputBatch::Loss(loss) => {
                assert_eq!(loss.emitter(), Some(A));
                alerts += 1;
                mirror.invalidate_per_loss(loss.emitter());
                false
            }
            InputBatch::Rescue(_) => panic!("el foco cabía en el anillo"),
            InputBatch::MessageText(correspondence) => {
                let input_event = decode_event(correspondence).unwrap();
                assert_eq!(
                    mirror
                        .accessible_object(object_to)
                        .unwrap()
                        .obsolete(option_flags::OBSOLETE_NAME),
                    input_event.accessible_object.sender == B
                );
                mirror.apply_event(&input_event);
                true
            }
        });
        focuses += verification_batch
            .displayable()
            .filter(|(input_event, _)| {
                input_event.accessible_object.sender == B && input_event.detail == "focused"
            })
            .count();
    }
    (alerts, focuses)
}

#[test]
fn one_hundred_thousand_events_low_invalidate_only_to_and_preserve_the_focus_of_b() {
    let mut mirror = Mirror::new(LimitsMirror {
        applications: 2,
        objects_per_application: 8,
        bytes_arena: 64 * 1024,
    })
    .unwrap();
    let object_to = prepare(&mut mirror, A);
    let object_b = prepare(&mut mirror, B);
    let low = input_event(["Object", "RowInserted"], [A, OBJECT], "", 0, None);
    let navigation_target =
        input_event(["Object", "StateChanged"], [B, OBJECT], "focused", 1, None);
    let (mut emitter, mut receiver) = create_channel_events(4096).unwrap();
    let low = MessageText::decode_message(&low).unwrap();
    for _ in 0..100_000 {
        emitter.publish_value(&low);
    }
    emitter.publish_value(&MessageText::decode_message(&navigation_target).unwrap());

    let (alerts, focuses) = apply_batches(&mut receiver, &mut mirror, object_to);
    assert_eq!((alerts, focuses), (1, 1));
    assert_eq!(
        (receiver.incoming(), receiver.discarded_items()),
        (100_001, 96_032)
    );
    let a = mirror.accessible_object(object_to).unwrap();
    assert!(a.obsolete(option_flags::OBSOLETE_NAME));
    assert!(a.obsolete(option_flags::OBSOLETE_TABLE));
    let b = mirror.accessible_object(object_b).unwrap();
    assert_eq!(b.object_name, Some(B));
    assert!(!b.obsolete(option_flags::OBSOLETE_NAME | option_flags::OBSOLETE_TABLE));
    assert!(b.states.includes(State::Focused));
    println!("recibidos=100001, descartados=96032, avisos={alerts}, focos={focuses}");
}

#[test]
fn general_losses_interleave_and_drain_on_close() {
    let (mut emitter, mut receiver) = create_channel_events(2).unwrap();
    let navigation_target =
        input_event(["Object", "StateChanged"], [B, OBJECT], "focused", 1, None);
    let navigation_target = MessageText::decode_message(&navigation_target).unwrap();
    let registration = crate::event_list::RECORD_DESTINATION;
    let notice = socket_available(A, registration);
    let notice = MessageText::decode_message(&notice).unwrap();
    emitter.publish_value(&navigation_target);
    emitter.publish_value(&navigation_target);
    emitter.publish_value(&notice);
    assert!(matches!(
        receiver.following(),
        Some(InputChannel::EventValue(_))
    ));
    emitter.publish_value(&navigation_target);
    emitter.publish_value(&notice);
    drop(emitter);

    // The first loss tells of both restarts, which have already happened.
    for (is_event, has_restart) in [(true, false), (false, true), (true, false), (false, false)] {
        match receiver.following().unwrap() {
            InputChannel::EventValue(_) => assert!(is_event),
            InputChannel::Loss(loss) => {
                assert!(!is_event);
                assert_eq!(loss.registry_restarted(), has_restart);
                assert_eq!(loss.emitter(), None);
            }
        }
        assert!(!receiver.disconnected());
    }
    assert!(receiver.following().is_none());
    assert!(receiver.disconnected());
    assert_eq!((receiver.incoming(), receiver.discarded_items()), (5, 2));
}

// A restart that joins a loss that was already waiting is told once, with that loss.
#[test]
fn a_lost_registry_restart_is_told_with_the_loss() {
    let (mut emitter, mut receiver) = create_channel_events(2).unwrap();
    let decode = |bytes: &[u8]| MessageText::decode_message(bytes).unwrap().bytes().to_vec();
    let focus = decode(&input_event(
        ["Object", "StateChanged"],
        [B, OBJECT],
        "focused",
        1,
        None,
    ));
    let restart = decode(&socket_available(A, crate::event_list::RECORD_DESTINATION));
    let unnamed = decode(&input_event(
        ["Object", "RowInserted"],
        ["org.a11y.atspi.Registry", OBJECT],
        "",
        0,
        None,
    ));
    for (joined, expected) in [(&unnamed, false), (&restart, true), (&unnamed, false)] {
        for bytes in [&focus, &focus, &unnamed, joined] {
            emitter.publish_value(&MessageText::decode_message(bytes).unwrap());
        }
        let mut told = Vec::new();
        while let Some(entry) = receiver.following() {
            if let InputChannel::Loss(loss) = entry {
                told.push((loss.emitter().map(str::to_owned), loss.registry_restarted()));
            }
        }
        assert_eq!(told, [(None, expected)]);
    }
}

#[test]
fn window_changes_do_not_use_last_focus_reservation() {
    let (mut emitter, mut receiver) = create_channel_events(32).unwrap();
    let pane = input_event(["Window", "Activate"], [A, OBJECT], "", 0, None);
    let pane = MessageText::decode_message(&pane).unwrap();
    let navigation_target =
        input_event(["Object", "StateChanged"], [B, OBJECT], "focused", 1, None);
    for _ in 0..100 {
        emitter.publish_value(&pane);
    }
    emitter.publish_value(&MessageText::decode_message(&navigation_target).unwrap());

    let mut focuses = 0;
    while let Some(raw_bytes) = receiver.receive() {
        let correspondence = raw_bytes.correspondence().unwrap();
        let input_event = decode_event(&correspondence).unwrap();
        focuses +=
            u32::from(input_event.accessible_object.sender == B && input_event.detail == "focused");
    }
    assert_eq!(focuses, 1);
    assert_eq!((receiver.incoming(), receiver.discarded_items()), (101, 69));
}

#[test]
fn one_hundred_thousand_focuses_saturated_preserve_the_last_for_confirm() {
    let (mut emitter, mut receiver) = create_channel_events(4).unwrap();
    let focus_to = input_event(["Object", "StateChanged"], [A, OBJECT], "focused", 1, None);
    let focus_b = input_event(["Object", "StateChanged"], [B, OBJECT], "focused", 1, None);
    let focus_to = MessageText::decode_message(&focus_to).unwrap();
    for _ in 0..100_000 {
        emitter.publish_value(&focus_to);
    }
    emitter.publish_value(&MessageText::decode_message(&focus_b).unwrap());

    let mut verification_batch = BatchEvents::new();
    let mut seen_items = Vec::new();
    assert_eq!(verification_batch.populate(&mut receiver), 7);
    verification_batch.sort_items(|input_entry| {
        match input_entry {
            InputBatch::Loss(loss) => seen_items.push(loss.emitter().unwrap().to_owned()),
            InputBatch::Rescue(correspondence) => {
                let input_event = decode_event(correspondence).unwrap();
                seen_items.push(format!("foco {}", input_event.accessible_object.sender));
            }
            InputBatch::MessageText(_) => {}
        }
        true
    });
    assert_eq!(seen_items, [A, B, "foco :1.8"]);
    let (restored, _) = verification_batch.rescued_focus().unwrap();
    assert_eq!((restored.sender, restored.path), (B, OBJECT));
    assert_eq!(verification_batch.displayable().count(), 1);
    assert_eq!(
        (receiver.incoming(), receiver.discarded_items()),
        (100_001, 99_996)
    );
    println!("señales=100001, reemplazadas=99996, candidato=:1.8");
}

// Any program may say that another one came, and only the registry is believed. Of the others, it is
// their own signal that was lost.
#[test]
fn a_false_notice_does_not_take_the_data_of_another_application() {
    let (mut emitter, mut receiver) = create_channel_events(1).unwrap();
    let root = "/org/a11y/atspi/accessible/root";
    let child = Some((B, root));
    let notice = input_event(["Object", "ChildrenChanged"], [A, root], "add", 0, child);
    let notice = MessageText::decode_message(&notice).unwrap();
    for (registry, lost) in [(A, B), (":1.1", A)] {
        for _ in 0..8 {
            emitter.publish_value(&notice);
        }
        let mut seen = Vec::new();
        while let Some(entry) = receiver.following() {
            if let InputChannel::Loss(loss) = entry {
                loss.judge(|teller| teller == registry);
                seen.push(loss.emitter().unwrap().to_owned());
            }
        }
        assert_eq!(seen, [lost]);
    }
}

// The child has the name of a service, which is not kept. Only the registry makes it a loss of everybody.
#[test]
fn a_false_notice_about_a_service_is_only_of_who_sent_it() {
    let (mut emitter, mut receiver) = create_channel_events(1).unwrap();
    let root = "/org/a11y/atspi/accessible/root";
    let child = Some(("org.example.Service", root));
    let notice = input_event(["Object", "ChildrenChanged"], [A, root], "add", 0, child);
    let notice = MessageText::decode_message(&notice).unwrap();
    for (registry, lost) in [(":1.1", Some(A)), (A, None)] {
        for _ in 0..8 {
            emitter.publish_value(&notice);
        }
        let mut seen = Vec::new();
        while let Some(entry) = receiver.following() {
            if let InputChannel::Loss(loss) = entry {
                loss.judge(|teller| teller == registry);
                seen.push(loss.emitter().map(str::to_owned));
            }
        }
        assert_eq!(seen, [lost.map(str::to_owned)]);
    }
}

#[test]
fn later_normal_focus_cancels_rescue_before_presentation() {
    let (mut emitter, mut receiver) = create_channel_events(1).unwrap();
    let focus_to = input_event(["Object", "StateChanged"], [A, OBJECT], "focused", 1, None);
    let focus_b = input_event(["Object", "StateChanged"], [B, OBJECT], "focused", 1, None);
    let focus_to = MessageText::decode_message(&focus_to).unwrap();
    emitter.publish_value(&focus_to);
    emitter.publish_value(&focus_to);
    assert!(receiver.receive().is_some());
    emitter.publish_value(&MessageText::decode_message(&focus_b).unwrap());

    let mut verification_batch = BatchEvents::new();
    assert_eq!(verification_batch.populate(&mut receiver), 3);
    verification_batch.sort_items(|_| true);
    assert!(verification_batch.rescued_focus().is_none());
    let (input_event, _) = verification_batch.displayable().next().unwrap();
    assert_eq!(input_event.accessible_object.sender, B);
}

// The reader asks for its focus again only when its own application lost events.
#[test]
fn losses_are_reported_for_their_emitter() {
    let (mut emitter, mut receiver) = create_channel_events(1).unwrap();
    let low = input_event(["Object", "RowInserted"], [A, OBJECT], "", 0, None);
    let low = MessageText::decode_message(&low).unwrap();
    for _ in 0..3 {
        emitter.publish_value(&low);
    }
    let mut verification_batch = BatchEvents::new();
    let mut lost = (false, false);
    while verification_batch.populate(&mut receiver) != 0 {
        lost.0 |= verification_batch.lost_events_of(A);
        lost.1 |= verification_batch.lost_events_of(B);
    }
    assert_eq!(lost, (true, false));
}

// A parent notice for a new object must not restart the reading of the document.
#[cfg(target_os = "linux")]
#[test]
fn parent_notice_of_unknown_object_keeps_the_document_revision() {
    let mut mirror = Mirror::new(LimitsMirror {
        applications: 1,
        objects_per_application: 8,
        bytes_arena: 64 * 1024,
    })
    .unwrap();
    let document = prepare(&mut mirror, A);
    let revision = mirror.collection_revision(document).unwrap();
    for (path, changed) in [("/nuevo", false), (OBJECT, true)] {
        let notice = input_event(
            ["Object", "PropertyChange"],
            [A, path],
            "accessible-parent",
            0,
            None,
        );
        let notice = MessageText::decode_message(&notice).unwrap();
        mirror.apply_event(&decode_event(&notice).unwrap());
        assert_eq!(
            mirror.collection_revision(document) != Some(revision),
            changed,
            "{path}"
        );
    }
}
