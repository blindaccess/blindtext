//! Objects for the tests of the crates that read the mirror.
// a test stops at once if its own objects are wrong
#![allow(clippy::unwrap_used, clippy::missing_panics_doc)]

use domain::{ReferenceObject, Role, StateSet};

use crate::interfaces::Interfaces;
use crate::{Change, ChangeNotice, LimitsMirror, Mirror, ObjectText};

/// A mirror with one object of this name and role.
#[must_use]
pub fn mirror_with(sender: &str, file_path: &str, name: &str, role: Role) -> Mirror {
    let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
    mirror.register_application(sender).unwrap();
    let mut object = mirror.edit(sender, file_path).unwrap();
    object.index_card(name, "", 0, Some((sender, "/parent")));
    object.role(role.number());
    object.states(StateSet::default());
    object.interfaces(Interfaces::default());
    mirror
}

/// A mirror with a page that has these paragraphs.
#[must_use]
pub fn web_page(sender: &str, page: &str, paragraphs: &[&str]) -> Mirror {
    let mut mirror = mirror_with(sender, page, "", Role::DocumentWeb);
    for path in paragraphs {
        let mut paragraph = mirror.edit(sender, path).unwrap();
        paragraph.index_card("", "", 0, Some((sender, page)));
        paragraph.role(Role::Paragraph.number());
        paragraph.states(StateSet::default());
        paragraph.interfaces(Interfaces::default());
    }
    mirror
}

/// Says that a property of an object is another one, without saying which.
pub fn declare_old(mirror: &mut Mirror, sender: &str, path: &str, property: &str) {
    let change = match property {
        "accessible-role" => Change::Role,
        "accessible-parent" => Change::Parent(None),
        "accessible-name" => Change::Text {
            field: ObjectText::Name,
            text: None,
        },
        other => panic!("{other} is not a property of the tests"),
    };
    let object = ReferenceObject { sender, path };
    mirror.apply(&ChangeNotice { object, change });
}
