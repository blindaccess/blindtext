//! Answers that arrive after the signals of the cache or the events of the children.

#![allow(clippy::unwrap_used)]

#[path = "common/mirror_messages.rs"]
mod armed;

use armed::{BUS, EntryRecord, EventTest, ROOT, ValueEvent};
use domain::{Role, StateSet};
use infrastructure_atspi::mirror::interfaces::Interfaces;
use infrastructure_atspi::mirror::{LimitsMirror, Mirror, Question};
use infrastructure_dbus::MessageText;

const FIELD: &str = "/field";

fn mirror_with_question(file_path: &str) -> (Mirror, Question) {
    let mut mirror = Mirror::new_item(LimitsMirror::default()).unwrap();
    mirror.register_application(BUS).unwrap();
    let question = ask(&mut mirror, file_path);
    (mirror, question)
}

fn ask(mirror: &mut Mirror, file_path: &str) -> Question {
    let question = mirror.new_question();
    mirror.expect_answers(question, BUS, file_path);
    question
}

fn apply(mirror: &mut Mirror, bytes: &[u8]) {
    mirror.apply_message(&MessageText::decode_message(bytes).unwrap());
}

fn cached(role: Role) -> Vec<u8> {
    let mut entry = EntryRecord::new_instance(FIELD, ROOT);
    entry.role = role.input_value();
    armed::add_to_end(&entry)
}

fn role_of(mirror: &Mirror) -> Role {
    let id = mirror.id_de(BUS, FIELD).unwrap();
    mirror.accessible_object(id).unwrap().as_domain().role
}

// The cache may say that a paragraph is a password while the old answer is on its way.
#[test]
fn a_role_of_the_cache_is_newer_than_the_answer() {
    for is_removed in [false, true] {
        let (mut mirror, question) = mirror_with_question(FIELD);
        if is_removed {
            apply(&mut mirror, &armed::remove_from(BUS, FIELD));
            assert!(mirror.may_be_protected(question, BUS, FIELD));
        }
        apply(&mut mirror, &cached(Role::FieldOfPassword));
        assert!(mirror.may_be_protected(question, BUS, FIELD));
        let mut field = mirror.edit(BUS, FIELD).unwrap().of_question(question);
        field.role(Role::Paragraph.input_value());
        assert_eq!(role_of(&mirror), Role::FieldOfPassword, "{is_removed}");
        // a public role can be read at once, without asking again
        apply(&mut mirror, &cached(Role::Paragraph));
        assert!(!mirror.may_be_protected(question, BUS, FIELD));
    }
}

// What an application said of an object is not true of another one that took its place.
#[test]
fn the_answer_of_another_object_is_not_trusted() {
    let (mut mirror, question) = mirror_with_question(FIELD);
    apply(&mut mirror, &armed::remove_from(BUS, FIELD));
    let later = ask(&mut mirror, FIELD);
    assert!(mirror.may_be_protected(question, BUS, FIELD));
    assert!(!mirror.may_be_protected(later, BUS, FIELD));
    let mut field = mirror.edit(BUS, FIELD).unwrap().of_question(question);
    field.index_card("Old name", "", 0, Some((BUS, ROOT)));
    field.role(Role::Paragraph.input_value());
    field.states(StateSet::default());
    field.interfaces(Interfaces::default());
    assert_eq!(role_of(&mirror), Role::Invalid);
    assert!(mirror.plan_query(BUS, FIELD, true).role);
}

// A child that comes or leaves after the question is not in the count of the answer.
#[test]
fn a_late_card_does_not_undo_the_count_of_children() {
    for (detail, child, expected) in [("add", "/third", 3), ("remove", "/second", 1)] {
        let (mut mirror, _) = mirror_with_question("/list");
        for (path, parent, children) in [("/list", ROOT, 2), ("/second", "/list", 0)] {
            let mut entry = EntryRecord::new_instance(path, parent);
            entry.children = children;
            entry.role = Role::List.input_value();
            apply(&mut mirror, &armed::add_to_end(&entry));
        }
        let question = ask(&mut mirror, "/list");
        let change = EventTest::accessible_object("/list", "Object", "ChildrenChanged", detail)
            .con(1, ValueEvent::Reference(BUS, child));
        apply(&mut mirror, &armed::input_event(&change));
        let mut list = mirror.edit(BUS, "/list").unwrap().of_question(question);
        list.index_card("", "", 2, Some((BUS, ROOT)));
        let list = mirror.id_de(BUS, "/list").unwrap();
        let view = mirror.accessible_object(list).unwrap();
        assert_eq!(view.amount_children, Some(expected), "{detail}");
        assert!(mirror.plan_query(BUS, "/list", false).index_card);
    }
}
