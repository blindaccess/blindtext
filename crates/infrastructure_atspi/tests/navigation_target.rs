//! the object with focus and its ancestors, read from the mirror.

#![allow(clippy::unwrap_used)]

use accessible_mirror::navigation_target::web_document;

#[path = "common/mirror_messages.rs"]
mod armed;

use accessible_mirror::{
    LimitsMirror, Mirror,
    navigation_target::{HEIGHT_MAXIMUM, ancestor_nodes, ancestors_in, search_focused},
};
use armed::{BUS, EntryRecord, ROOT};
use domain::{ObjectId, Role, State};
use infrastructure_atspi::cache::ItemsCache;
use infrastructure_atspi::mirror_feed::MirrorFeed;
use infrastructure_dbus::MessageText;

const OTHER_BUS: &str = ":1.9";
const ACTIVE_STATE: u32 = 1 << 1;
const FOCUSED: u32 = 1 << 12;
const DEFUNCT: u32 = 1 << 6;

fn mirror_empty() -> Mirror {
    let mut mirror = Mirror::new(LimitsMirror {
        applications: 4,
        objects_per_application: 64,
        bytes_arena: 64 * 1024,
    })
    .unwrap();
    mirror.register_application(BUS).unwrap();
    mirror.register_application(OTHER_BUS).unwrap();
    mirror
}

fn load_data(mirror: &mut Mirror, bus: &str, cards: &[EntryRecord<'_>]) {
    let correspondence = armed::items(cards, false);
    let correspondence = MessageText::decode_message(&correspondence).unwrap();
    let summary = mirror
        .load_items(bus, ItemsCache::from_message(&correspondence).unwrap())
        .unwrap();
    assert_eq!(summary.imported, cards.len());
}

/// root, a frame and a leaf object; returns the cards of an application.
fn cards<'a>(
    bus: &'a str,
    states_frame: u32,
    states_sheet: u32,
    name_sheet: &'a str,
) -> [EntryRecord<'a>; 3] {
    let mut root = EntryRecord::new(ROOT, armed::NULL);
    root.bus = bus;
    root.bus_parent = "org.a11y.atspi.Registry";
    root.role = 75;
    let mut window_frame = EntryRecord::new("/marco", ROOT);
    window_frame.bus = bus;
    window_frame.bus_parent = bus;
    window_frame.role = 23;
    window_frame.states = [states_frame, 0];
    let mut sheet = EntryRecord::new("/hoja", "/marco");
    sheet.bus = bus;
    sheet.bus_parent = bus;
    sheet.role = 43;
    sheet.object_name = name_sheet;
    sheet.states = [states_sheet, 0];
    [root, window_frame, sheet]
}

fn id(mirror: &Mirror, bus: &str, path: &str) -> ObjectId {
    mirror.id_of(bus, path).unwrap()
}

#[test]
fn no_focus_when_nothing_is_focused() {
    let mut mirror = mirror_empty();
    load_data(&mut mirror, BUS, &cards(BUS, ACTIVE_STATE, 0, "a"));
    assert_eq!(search_focused(&mirror), None);
}

#[test]
fn active_window_focus_wins_over_other_focused_objects() {
    let mut mirror = mirror_empty();
    // the first application has a focused object but its window is not active
    load_data(&mut mirror, BUS, &cards(BUS, 0, FOCUSED, "inactivo"));
    load_data(
        &mut mirror,
        OTHER_BUS,
        &cards(OTHER_BUS, ACTIVE_STATE, FOCUSED, "activo"),
    );
    let navigation_target = search_focused(&mirror).unwrap();
    assert_eq!(navigation_target.id, id(&mirror, OTHER_BUS, "/hoja"));
    assert!(navigation_target.window_active);
    assert_eq!(navigation_target.candidates, 2);
}

#[test]
fn selects_first_focused_window_when_none_is_active() {
    let mut mirror = mirror_empty();
    load_data(&mut mirror, BUS, &cards(BUS, 0, FOCUSED, "uno"));
    load_data(&mut mirror, OTHER_BUS, &cards(OTHER_BUS, 0, FOCUSED, "dos"));
    let navigation_target = search_focused(&mirror).unwrap();
    assert_eq!(navigation_target.id, id(&mirror, BUS, "/hoja"));
    assert!(!navigation_target.window_active);
    assert_eq!(navigation_target.candidates, 2);
}

#[test]
fn destroyed_focus_is_not_counted() {
    let mut mirror = mirror_empty();
    load_data(
        &mut mirror,
        BUS,
        &cards(BUS, ACTIVE_STATE, FOCUSED | DEFUNCT, "x"),
    );
    assert_eq!(search_focused(&mirror), None);
}

#[test]
fn ancestors_run_from_parent_to_application_root() {
    let mut mirror = mirror_empty();
    load_data(&mut mirror, BUS, &cards(BUS, ACTIVE_STATE, FOCUSED, "hoja"));
    let sheet = id(&mirror, BUS, "/hoja");
    let string = ancestor_nodes(&mirror, sheet);
    let roles: Vec<Role> = string
        .iter()
        .map(|id| mirror.accessible_object(*id).unwrap().role)
        .collect();
    assert_eq!(roles, [Role::Pane, Role::ApplicationInstance]);
    assert_eq!(ancestor_nodes(&mirror, *string.last().unwrap()).len(), 0);
    let window_frame = mirror.accessible_object(string[0]).unwrap();
    assert!(window_frame.states.includes(State::ActiveState));
}

#[test]
fn buffered_ancestors_run_root_to_parent_without_reserving() {
    let mut mirror = mirror_empty();
    load_data(&mut mirror, BUS, &cards(BUS, ACTIVE_STATE, FOCUSED, "hoja"));
    let sheet = id(&mirror, BUS, "/hoja");
    let mut string = [sheet; 4];
    let length = ancestors_in(&mirror, sheet, &mut string);
    assert_eq!(length, 2);
    let roles: Vec<Role> = string[..length]
        .iter()
        .map(|id| mirror.accessible_object(*id).unwrap().role)
        .collect();
    assert_eq!(roles, [Role::ApplicationInstance, Role::Pane]);
}

#[test]
fn oversized_string_preserves_existing_buffer_contents() {
    let mut mirror = mirror_empty();
    load_data(&mut mirror, BUS, &cards(BUS, ACTIVE_STATE, FOCUSED, "hoja"));
    let sheet = id(&mirror, BUS, "/hoja");
    let mut string = [sheet; 1];
    let length = ancestors_in(&mirror, sheet, &mut string);
    assert_eq!(length, 1);
    assert_eq!(
        mirror.accessible_object(string[0]).unwrap().role,
        Role::ApplicationInstance
    );
}

// Reach a nested frame beyond the spoken ancestor list.
#[test]
fn document_lookup_crosses_deep_wrappers() {
    let mut mirror = mirror_empty();
    let paths: Vec<_> = (0..HEIGHT_MAXIMUM)
        .map(|index| format!("/section{index}"))
        .collect();
    let mut document = EntryRecord::new("/document", armed::NULL);
    document.role = Role::DocumentWeb.number();
    document.children = 1;
    let mut records = vec![document];
    let mut parent = "/document";
    for path in &paths {
        let mut record = EntryRecord::new(path, parent);
        record.role = Role::Section.number();
        record.children = 1;
        records.push(record);
        parent = path;
    }
    records.push(EntryRecord::new("/paragraph", parent));
    load_data(&mut mirror, BUS, &records);

    // Resolve the actual root and keep an unrelated application separate.
    let paragraph = mirror.id_of(BUS, "/paragraph").unwrap();
    let root = mirror.id_of(BUS, "/document").unwrap();
    let mut ancestors = [paragraph; HEIGHT_MAXIMUM];
    let count = ancestors_in(&mirror, paragraph, &mut ancestors);
    assert!(count > 0 && !ancestors[..count].contains(&root));
    assert_eq!(web_document(&mirror, paragraph), Some(root));
    assert_eq!(mirror.id_of(OTHER_BUS, "/paragraph"), None);
}
