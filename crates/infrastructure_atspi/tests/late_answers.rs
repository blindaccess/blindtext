//! Answers that arrive after the signals of the cache or the events of the children.

#![allow(clippy::unwrap_used)]

#[path = "common/mirror_messages.rs"]
mod armed;

use armed::{BUS, EntryRecord, EventTest, ROOT, ValueEvent};
use domain::{Role, StateSet};
use infrastructure_atspi::mirror::attributes::add_attribute;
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

fn change(path: &str, class: &str, value_type: &str, detail: &str) -> Vec<u8> {
    let event = EventTest::accessible_object(path, class, value_type, detail);
    armed::input_event(&event)
}

// What the page before said is asked again, and never takes the place of what the new one says.
#[test]
fn a_page_that_loads_again_is_asked_again() {
    for (value_type, is_named) in [("Reload", true), ("ContentChanged", false)] {
        for new_goes_first in [false, true] {
            let (mut mirror, before) = mirror_with_question(FIELD);
            let mut entry = EntryRecord::new_instance(FIELD, ROOT);
            entry.role = Role::DocumentWeb.input_value();
            apply(&mut mirror, &armed::add_to_end(&entry));
            apply(&mut mirror, &change(FIELD, "Document", value_type, ""));
            let after = ask(&mut mirror, FIELD);
            let mut answers = [(before, "Before", 9), (after, "After", 3)];
            if new_goes_first {
                answers.reverse();
            }
            for (question, name, children) in answers {
                let mut page = mirror.edit(BUS, FIELD).unwrap().of_question(question);
                page.index_card(name, "", children, Some((BUS, ROOT)));
                let is_asked = mirror.plan_query(BUS, FIELD, true).index_card;
                assert_eq!(is_asked, question == before && !new_goes_first);
            }
            let id = mirror.id_de(BUS, FIELD).unwrap();
            let view = mirror.accessible_object(id).unwrap().as_domain();
            assert_eq!(view.amount_children, Some(3), "{value_type}");
            assert!(!is_named || view.object_name == Some("After"));
        }
    }
}

// An object that became a password and then went away does not become a public one.
#[test]
fn a_password_that_goes_away_is_remembered() {
    for detail in ["accessible-role", "accessible-name"] {
        let (mut mirror, question) = mirror_with_question(FIELD);
        apply(
            &mut mirror,
            &change(FIELD, "Object", "PropertyChange", detail),
        );
        apply(&mut mirror, &armed::remove_from(BUS, FIELD));
        let is_private = detail == "accessible-role";
        assert_eq!(mirror.took_private_role(question, BUS, FIELD), is_private);
        assert!(!mirror.took_private_role(question, BUS, "/other"));
    }
}

// The name of a password, or of an object whose role is old, is not lent to another object.
#[test]
fn only_a_public_name_is_lent() {
    let (mut mirror, _) = mirror_with_question(FIELD);
    for (role, expected) in [
        (Role::Caption, Some("Label")),
        (Role::FieldOfPassword, None),
        (Role::Invalid, None),
    ] {
        let mut entry = EntryRecord::new_instance(FIELD, ROOT);
        entry.role = role.input_value();
        entry.object_name = "Label";
        apply(&mut mirror, &armed::add_to_end(&entry));
        let id = mirror.id_de(BUS, FIELD).unwrap();
        assert_eq!(mirror.accessible_object(id).unwrap().lent_name(), expected);
    }
    apply(&mut mirror, &cached(Role::Caption));
    apply(
        &mut mirror,
        &change(FIELD, "Object", "PropertyChange", "accessible-role"),
    );
    let id = mirror.id_de(BUS, FIELD).unwrap();
    assert_eq!(mirror.accessible_object(id).unwrap().lent_name(), None);
}

// A control that goes to another window is not told in the one before.
#[test]
fn a_parent_without_a_name_is_not_the_one_before() {
    let (mut mirror, _) = mirror_with_question(FIELD);
    for path in [ROOT, FIELD] {
        let entry = EntryRecord::new_instance(path, ROOT);
        apply(&mut mirror, &armed::add_to_end(&entry));
    }
    let field = mirror.id_de(BUS, FIELD).unwrap();
    let parent = |mirror: &Mirror| mirror.accessible_object(field).unwrap().parent_node;
    assert_eq!(parent(&mirror), mirror.id_de(BUS, ROOT));
    let moved = change(FIELD, "Object", "PropertyChange", "accessible-parent");
    apply(&mut mirror, &moved);
    assert_eq!(parent(&mirror), None);
    assert!(mirror.plan_query(BUS, FIELD, true).index_card);
}

// The role that the old attributes gave to a section ends with them.
#[test]
fn an_old_edit_mark_does_not_hold() {
    let (mut mirror, question) = mirror_with_question(FIELD);
    apply(&mut mirror, &cached(Role::Section));
    for (value, role) in [
        ("deletion", Role::TextDeleted),
        ("insertion", Role::TextInserted),
    ] {
        let mut bundle = Vec::new();
        assert!(add_attribute(&mut bundle, "xml-roles", value));
        let asked = ask(&mut mirror, FIELD);
        let field = mirror.edit(BUS, FIELD).unwrap();
        field.of_question(asked).attributes(&bundle);
        assert_eq!(role_of(&mirror), role);
        let changed = change(FIELD, "Object", "AttributesChanged", "");
        apply(&mut mirror, &changed);
        assert_eq!(role_of(&mirror), Role::Section);
    }
    assert!(!mirror.may_be_protected(question, BUS, FIELD));
}
