//! What a signal says while the answers of its object are on their way.

#![allow(clippy::unwrap_used)]

#[path = "common/mirror_messages.rs"]
mod armed;

use accessible_mirror::{LimitsMirror, Mirror, Question};
use armed::{BUS, EntryRecord, EventTest, ROOT, ValueEvent};
use domain::{Role, State, StateSet};
use infrastructure_atspi::mirror_feed::MirrorFeed;
use infrastructure_dbus::MessageText;

const FIELD: &str = "/field";
const LIST: &str = "/list";

fn apply(mirror: &mut Mirror, bytes: &[u8]) {
    mirror.apply_message(&MessageText::decode_message(bytes).unwrap());
}

fn ask(mirror: &mut Mirror, file_path: &str) -> Question {
    let question = mirror.new_question();
    mirror.expect_answers(question, BUS, file_path);
    question
}

// Add an object to its parent, with the role that it has.
fn add(mirror: &mut Mirror, path: &str, parent: &str, role: Role, children: i32) {
    let mut entry = EntryRecord::new(path, parent);
    entry.role = role.input_value();
    entry.children = children;
    apply(mirror, &armed::add_to_end(&entry));
}

// Tell a list that a child has come or gone.
fn children_changed(mirror: &mut Mirror, detail: &str, child: &str, index: i32) {
    let change = EventTest::accessible_object(LIST, "Object", "ChildrenChanged", detail)
        .with(index, ValueEvent::Reference(BUS, child));
    apply(mirror, &armed::input_event(&change));
}

fn mirror_with_list(children: i32) -> Mirror {
    let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
    mirror.register_application(BUS).unwrap();
    add(&mut mirror, LIST, ROOT, Role::List, children);
    mirror
}

// A part of a notice that was private does not come back when it leaves, or when its path is used again.
#[test]
fn a_private_part_stays_private_after_it_leaves() {
    for leaves_with_its_parent in [false, true] {
        for others in [0, 40] {
            let mut mirror = mirror_with_list(1);
            add(&mut mirror, FIELD, LIST, Role::Paragraph, 0);
            let question = ask(&mut mirror, FIELD);
            assert!(!mirror.took_private_role(question, BUS, FIELD));
            add(&mut mirror, FIELD, LIST, Role::FieldOfPassword, 0);
            if leaves_with_its_parent {
                children_changed(&mut mirror, "remove", FIELD, 0);
            } else {
                apply(&mut mirror, &armed::remove_from(BUS, FIELD));
            }
            for other in 0..others {
                let path = format!("/other{other}");
                add(&mut mirror, &path, LIST, Role::FieldOfPassword, 0);
                apply(&mut mirror, &armed::remove_from(BUS, &path));
            }
            assert!(mirror.took_private_role(question, BUS, FIELD), "{others}");
            add(&mut mirror, FIELD, LIST, Role::Paragraph, 0);
            assert!(mirror.took_private_role(question, BUS, FIELD), "{others}");
            // the new object of the same path can be read
            let later = ask(&mut mirror, FIELD);
            assert!(!mirror.took_private_role(later, BUS, FIELD), "{others}");
        }
    }
}

// The name may have been given while the object was a password, although it is public again.
#[test]
fn a_moment_as_a_password_is_remembered() {
    let mut mirror = mirror_with_list(1);
    add(&mut mirror, FIELD, LIST, Role::Section, 0);
    let question = ask(&mut mirror, FIELD);
    for role in [Role::FieldOfPassword, Role::Section] {
        add(&mut mirror, FIELD, LIST, role, 0);
    }
    assert!(mirror.took_private_role(question, BUS, FIELD));
    let later = ask(&mut mirror, FIELD);
    assert!(!mirror.took_private_role(later, BUS, FIELD));
}

// The card of the cache holds when an older answer comes after it.
#[test]
fn an_old_answer_does_not_undo_the_card_of_the_cache() {
    let mut mirror = mirror_with_list(1);
    add(&mut mirror, FIELD, LIST, Role::Paragraph, 0);
    let question = ask(&mut mirror, FIELD);
    let mut entry = EntryRecord::new(FIELD, LIST);
    entry.role = Role::Paragraph.input_value();
    entry.object_name = "New";
    entry.children = 2;
    entry.states = [1 << State::Focused as u32, 0];
    apply(&mut mirror, &armed::add_to_end(&entry));
    let mut field = mirror.edit(BUS, FIELD).unwrap().of_question(question);
    field.index_card("Old", "", 7, Some((BUS, ROOT)));
    field.states(StateSet::default());
    let id = mirror.id_of(BUS, FIELD).unwrap();
    let view = mirror.accessible_object(id).unwrap().as_domain();
    assert_eq!(view.object_name, Some("New"));
    assert_eq!(view.amount_children, Some(2));
    assert_eq!(view.parent_node, mirror.id_of(BUS, LIST));
    assert!(view.states.includes(State::Focused));
}

// An addition that does not tell the place leaves it to be asked.
#[test]
fn a_child_without_a_place_is_asked_for_it() {
    let mut mirror = mirror_with_list(1);
    add(&mut mirror, FIELD, LIST, Role::Paragraph, 0);
    let before = ask(&mut mirror, FIELD);
    children_changed(&mut mirror, "add", FIELD, -1);
    let place = |mirror: &Mirror| {
        let id = mirror.id_of(BUS, FIELD).unwrap();
        let view = mirror.accessible_object(id).unwrap();
        view.as_domain().index_in_parent
    };
    for (question, known) in [(before, None), (ask(&mut mirror, FIELD), Some(3))] {
        assert!(mirror.plan_query(BUS, FIELD, true).item_index);
        let field = mirror.edit(BUS, FIELD).unwrap();
        field.of_question(question).item_index(3);
        assert_eq!(place(&mirror).map(i64::from), known);
    }
    assert!(!mirror.plan_query(BUS, FIELD, true).item_index);
}

// Nobody can tell how many are left when one leaves that had not been seen.
#[test]
fn a_child_that_was_never_seen_leaves_the_count_unknown() {
    let mut mirror = mirror_with_list(3);
    children_changed(&mut mirror, "remove", "/unseen", 0);
    let id = mirror.id_of(BUS, LIST).unwrap();
    assert_eq!(mirror.accessible_object(id).unwrap().amount_children, None);
    assert!(mirror.plan_query(BUS, LIST, false).index_card);
    let question = ask(&mut mirror, LIST);
    let mut list = mirror.edit(BUS, LIST).unwrap().of_question(question);
    list.index_card("", "", 2, Some((BUS, ROOT)));
    let view = mirror.accessible_object(id).unwrap();
    assert_eq!(view.amount_children, Some(2));
}
