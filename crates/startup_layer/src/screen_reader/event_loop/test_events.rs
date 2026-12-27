//! Events for the tests that need an object whose data an application declared old.

use domain::{Role, StateSet};
use infrastructure_atspi::input_event::decode_event;
use infrastructure_atspi::mirror::interfaces::Interfaces;
use infrastructure_atspi::mirror::{LimitsMirror, Mirror};
use infrastructure_dbus::{
    DataFields, DirectoryPath, MessageText, MethodSignature, OrderBytes, StringValue, TypeUnique,
    WriterMessage,
};

// A mirror with one object of this name and role.
pub(super) fn mirror_with(sender: &str, file_path: &str, name: &str, role: Role) -> Mirror {
    let mut mirror = Mirror::new_item(LimitsMirror::default()).unwrap();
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
    let mut buffer = vec![0_u8; 1024];
    let fields = DataFields {
        sender: Some(StringValue::of_text(sender)),
        ..DataFields::event_signal(
            DirectoryPath::new_instance(file_path.as_bytes()).unwrap(),
            "org.a11y.atspi.Event.Object",
            "PropertyChange",
            MethodSignature::new_instance(b"siiva{sv}").unwrap(),
        )
    };
    let mut message =
        WriterMessage::event_signal(&mut buffer, OrderBytes::Small, 1, &fields).unwrap();
    let body = message.message_body();
    body.write_string(property).unwrap();
    body.write_i32(0).unwrap();
    body.write_i32(0).unwrap();
    body.open_variant(TypeUnique::new_item(b"i").unwrap())
        .unwrap();
    body.write_i32(0).unwrap();
    body.close_variant();
    let properties = body
        .open_list(TypeUnique::new_item(b"(sv)").unwrap())
        .unwrap();
    body.close_list(properties).unwrap();
    let bytes = message.complete().unwrap().to_vec();
    let message = MessageText::decode_message(&bytes).unwrap();
    mirror.apply_event(&decode_event(&message).unwrap());
}
