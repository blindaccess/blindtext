use super::super::gecko::is_native_menu;
use accessible_mirror::{LimitsMirror, interfaces::Interfaces};
use domain::{Role, StateSet};

use super::*;

const BUS: &str = ":1.7";
const NULL: &str = "/org/a11y/atspi/null";

// Populate one accessible object in the mirror.
fn accessible_object(
    mirror: &mut Mirror,
    file_path: &str,
    parent_node: &str,
    role: Role,
    states: StateSet,
) -> ObjectId {
    let mut editor = mirror.edit(BUS, file_path).unwrap();
    editor.index_card(file_path, "", 0, Some((BUS, parent_node)));
    editor.role(role.number());
    editor.states(states);
    editor.interfaces(Interfaces::default());
    editor.id().unwrap()
}

// Keep the active cell while its table owns focus.
#[test]
fn focused_table_can_refresh_a_cell_that_lost_focus() {
    let table = "/table";
    let grid_cell = "/cell";
    let mut mirror = Mirror::new(LimitsMirror {
        applications: 1,
        objects_per_application: 8,
        bytes_arena: 4096,
    })
    .unwrap();
    mirror.register_application(BUS).unwrap();
    let mut focused = StateSet::default();
    focused.insert_item(State::Focused);
    let origin_state = accessible_object(&mut mirror, table, NULL, Role::Grid, focused);
    let source_foreign = accessible_object(&mut mirror, "/other_table", NULL, Role::Grid, focused);
    accessible_object(
        &mut mirror,
        grid_cell,
        table,
        Role::SpreadsheetCell,
        StateSet::default(),
    );

    let current_item = ReferenceObject {
        sender: BUS,
        path: grid_cell,
    };
    let descendant = DescendantActive::default();
    assert!(descendant.allows(&mirror, origin_state, current_item));
    assert!(!descendant.allows(&mirror, source_foreign, current_item));

    mirror.edit(BUS, table).unwrap().states(StateSet::default());
    assert!(!descendant.allows(&mirror, origin_state, current_item));
}

// Keep page menus and other browser windows out of native focus handling.
#[test]
fn native_menu_requires_the_current_frame() {
    let mut mirror = Mirror::new(LimitsMirror {
        applications: 1,
        objects_per_application: 8,
        bytes_arena: 4096,
    })
    .unwrap();
    mirror.register_application(BUS).unwrap();
    let states = StateSet::default();
    accessible_object(&mut mirror, "/frame", NULL, Role::Pane, states);
    accessible_object(&mut mirror, "/other", NULL, Role::Pane, states);
    accessible_object(&mut mirror, "/page", "/frame", Role::DocumentWeb, states);
    let focus = accessible_object(&mut mirror, "/button", "/page", Role::ControlButton, states);
    let menu = accessible_object(&mut mirror, "/native", "/frame", Role::Menu, states);
    let page = accessible_object(&mut mirror, "/web", "/page", Role::Menu, states);
    let other = accessible_object(&mut mirror, "/foreign", "/other", Role::Menu, states);
    assert!(is_native_menu(&mirror, menu, focus));
    assert!(!is_native_menu(&mirror, page, focus));
    assert!(!is_native_menu(&mirror, other, focus));
}

// A cell that is already in another window does not take the focus, although its table still has it.
#[test]
fn a_cell_of_another_window_does_not_take_the_focus() {
    let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
    mirror.register_application(BUS).unwrap();
    let none = StateSet::default();
    let mut focused = none;
    focused.insert_item(State::Focused);
    for (path, parent, role, states) in [
        ("/application", NULL, Role::ApplicationInstance, none),
        ("/a", "/application", Role::Pane, none),
        ("/b", "/application", Role::Pane, none),
        ("/table", "/a", Role::Grid, focused),
        ("/near", "/table", Role::SpreadsheetCell, none),
        ("/far", "/b", Role::SpreadsheetCell, none),
    ] {
        accessible_object(&mut mirror, path, parent, role, states);
    }
    let object = |path| ReferenceObject { sender: BUS, path };
    for (cell, expected) in [("/near", Some(object("/near"))), ("/far", None)] {
        let event = AccessibleEvent {
            source: object("/table"),
            what: Happening::ActiveDescendant(Some(object(cell))),
            is_system: false,
        };
        let chosen =
            DescendantActive::default().choose_descendant(&event, &mirror, object("/table"));
        assert_eq!(chosen, expected);
    }
}
