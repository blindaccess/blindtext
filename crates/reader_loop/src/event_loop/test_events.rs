//! Events for the tests that need an object whose data an application declared old.

use accessible_mirror::interfaces::Interfaces;
use accessible_mirror::{Change, ChangeNotice, LimitsMirror, Mirror, ObjectText};
use domain::{ReferenceObject, Role, StateSet};

// A mirror with one object of this name and role.
pub(super) fn mirror_with(sender: &str, file_path: &str, name: &str, role: Role) -> Mirror {
    let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
    mirror.register_application(sender).unwrap();
    let mut object = mirror.edit(sender, file_path).unwrap();
    object.index_card(name, "", 0, Some((sender, "/parent")));
    object.role(role.input_value());
    object.states(StateSet::default());
    object.interfaces(Interfaces::default());
    mirror
}

// A mirror with a page that has these paragraphs.
pub(super) fn web_page(sender: &str, page: &str, paragraphs: &[&str]) -> Mirror {
    let mut mirror = mirror_with(sender, page, "", Role::DocumentWeb);
    for path in paragraphs {
        let mut paragraph = mirror.edit(sender, path).unwrap();
        paragraph.index_card("", "", 0, Some((sender, page)));
        paragraph.role(Role::Paragraph.input_value());
        paragraph.states(StateSet::default());
        paragraph.interfaces(Interfaces::default());
    }
    mirror
}

// Say that a property of an object is another one, without saying which.
pub(super) fn declare_old(mirror: &mut Mirror, sender: &str, file_path: &str, property: &str) {
    let change = match property {
        "accessible-role" => Change::Role,
        "accessible-parent" => Change::Parent(None),
        "accessible-name" => Change::Text {
            field: ObjectText::Name,
            text: None,
        },
        other => panic!("{other} is not a property of the tests"),
    };
    let object = ReferenceObject { sender, file_path };
    mirror.apply(&ChangeNotice { object, change });
}
