#![allow(clippy::unwrap_used)]

use accessible_mirror::{Change, ChangeNotice, interfaces::Interfaces, option_flags};
use domain::{ReferenceObject, Role, StateSet};

use crate::service::scripted::{APPLICATION, reader_with};
use crate::tests_common::fake_peer::answer;

// The walk ends at the window whatever it answers, but only a good answer brings its data.
#[test]
fn a_refused_answer_is_told_apart() {
    for (signature, rejected) in [(Some("i"), 0), (Some("u"), 1), (None, 1)] {
        let (_bus, mut service) = reader_with(move |call, stream| {
            assert_eq!(call.member, "GetIndexInParent");
            answer(stream, call.serial, signature, |body| match signature {
                Some("i") => body.write_i32(3).unwrap(),
                Some(_) => body.write_u32(3).unwrap(),
                None => {}
            });
        });
        let object = ReferenceObject {
            sender: APPLICATION,
            path: "/window",
        };
        let mut window = service.mirror.edit(APPLICATION, object.path).unwrap();
        window.index_card("Window", "", 0, Some((APPLICATION, "/root")));
        window.role(Role::Pane.number());
        window.states(StateSet::default());
        window.interfaces(Interfaces::default());
        window.attributes(&[]);
        window.relations(&[]);
        let change = Change::Old(option_flags::OBSOLETE_INDEX);
        service.mirror.apply(&ChangeNotice { object, change });
        let outcome = service.batch_focus(APPLICATION, object.path).unwrap();
        assert!(outcome.complete_item && outcome.expired_items == 0);
        assert_eq!(
            (outcome.replies_received, outcome.rejected_items),
            (1, rejected)
        );
    }
}
