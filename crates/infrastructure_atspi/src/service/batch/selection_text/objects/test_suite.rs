#![allow(clippy::unwrap_used)]

use application_layer::queries::SelectionQueries;
use infrastructure_dbus::DirectoryPath;

use super::*;
use crate::service::scripted::{APPLICATION, reader_with};
use crate::tests_common::fake_peer::answer;

// Read the selection of an editor whose only object says to have selected the last three letters, and
// gives this text for them.
fn selected(given: &'static str) -> (StateSelectionText, String) {
    let mut texts = ["\u{fffc}", given].into_iter();
    let (_bus, mut service) = reader_with(move |call, stream| {
        let serial = call.serial;
        match call.member.as_str() {
            "GetText" => answer(stream, serial, Some("s"), |body| {
                body.write_string(texts.next().unwrap()).unwrap();
            }),
            "GetLinkIndex" => answer(stream, serial, Some("i"), |body| {
                body.write_i32(0).unwrap();
            }),
            "GetRole" => answer(stream, serial, Some("u"), |body| {
                body.write_u32(Role::Paragraph.number()).unwrap();
            }),
            "GetSelection" => answer(stream, serial, Some("ii"), |body| {
                body.write_i32(3).unwrap();
                body.write_i32(6).unwrap();
            }),
            _ => answer(stream, serial, Some("(so)"), |body| {
                body.open_structure().unwrap();
                body.write_string(APPLICATION).unwrap();
                body.write_path(DirectoryPath::new(b"/child").unwrap())
                    .unwrap();
                body.close_structure();
            }),
        }
    });
    let editor = ReferenceObject {
        sender: APPLICATION,
        path: "/editor",
    };
    let mark = QuerySelectionText::Objects(RangeText::new(0, 1, 1).unwrap());
    let (mut request, mut text) = (RequestSelectionText::new(), TextFixed::<64>::new());
    service
        .start_selection_text(&mut request, editor, mark)
        .unwrap();
    // the test does not depend on how fast the computer is
    request.objects.deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match service.advance_selection_text(&mut request, &mut text) {
            Ok(StateSelectionText::InProgress) => {}
            state => return (state.unwrap(), text.as_str().to_owned()),
        }
    }
}

// An object that answers with its whole text does not make its first letters the selected ones.
#[test]
fn a_text_that_is_not_the_selected_one_is_not_said() {
    let (state, text) = selected("abcXYZ");
    assert!(matches!(state, StateSelectionText::Unsuccessful), "{text}");
    assert_eq!(text, "");
    let (state, text) = selected("XYZ");
    assert!(matches!(state, StateSelectionText::Content));
    assert_eq!(text, "XYZ");
}
