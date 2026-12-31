//! Reads real AT-SPI messages, built by hand in `common`, in both byte orders.

#![allow(clippy::unwrap_used)]

mod common;

use common::{
    PATH_OBJECT, PATH_PARENT, SENDER, SIGNATURE_EVENT, SIGNATURE_GET_ITEMS, response_get_items,
    signal_state_changed, traversal::traverse,
};
use infrastructure_dbus::{
    Alternative, Amount, Flags, Header, MessageText, OrderBytes, TypeMessage,
};

fn wait_string(input_value: Option<Result<Amount<'_>, infrastructure_dbus::ErrorCable>>) -> String {
    match input_value {
        Some(Ok(Amount::StringValue(string))) => string
            .spoken_text()
            .map_or_else(|e| panic!("{e}"), str::to_owned),
        other_item => panic!("se esperaba una cadena: {other_item:?}"),
    }
}

fn wait_i32(input_value: Option<Result<Amount<'_>, infrastructure_dbus::ErrorCable>>) -> i32 {
    match input_value {
        Some(Ok(Amount::I32(number))) => number,
        other_item => panic!("se esperaba un i32: {other_item:?}"),
    }
}

fn wait_u32(input_value: Option<Result<Amount<'_>, infrastructure_dbus::ErrorCable>>) -> u32 {
    match input_value {
        Some(Ok(Amount::U32(number))) => number,
        other_item => panic!("se esperaba un u32: {other_item:?}"),
    }
}

fn wait_path(input_value: Option<Result<Amount<'_>, infrastructure_dbus::ErrorCable>>) -> String {
    match input_value {
        Some(Ok(Amount::DirectoryPath(file_path))) => file_path.spoken_text().to_owned(),
        other_item => panic!("se esperaba una ruta: {other_item:?}"),
    }
}

fn contents_value(variant: Result<Amount<'_>, infrastructure_dbus::ErrorCable>) -> Alternative<'_> {
    match variant {
        Ok(Amount::Alternative(variant)) => variant,
        other_item => panic!("se esperaba una variante: {other_item:?}"),
    }
}

#[test]
fn state_changed_decodes_in_both_orders() {
    for order in [OrderBytes::Small, OrderBytes::Large] {
        let project_data = signal_state_changed(order);
        let correspondence = MessageText::decode_message(&project_data).unwrap();
        assert_eq!(correspondence.masthead().fixed.order, order);
        check_state_changed_header(correspondence.masthead());
        check_state_changed_body(&correspondence);
    }
}

fn check_state_changed_header(masthead: &Header<'_>) {
    assert_eq!(masthead.fixed.value_type, TypeMessage::Signal);
    assert!(
        masthead
            .fixed
            .option_flags
            .includes(Flags::WITHOUT_RESPONSE)
    );
    assert_eq!(masthead.fixed.serial, 77);
    assert_eq!(masthead.fixed.start_body, 152);
    assert_eq!(masthead.fixed.long_body, 100);
    assert_eq!(
        masthead.data_fields.file_path.unwrap().spoken_text(),
        PATH_OBJECT
    );
    assert_eq!(
        masthead.data_fields.interface.unwrap().bytes(),
        b"org.a11y.atspi.Event.Object"
    );
    assert_eq!(
        masthead.data_fields.member.unwrap().bytes(),
        b"StateChanged"
    );
    assert_eq!(
        masthead.data_fields.sender.unwrap().spoken_text(),
        Ok(SENDER)
    );
    assert_eq!(
        masthead.data_fields.signature_body().bytes(),
        SIGNATURE_EVENT
    );
    assert!(masthead.data_fields.validate_names().is_ok());
}

fn check_state_changed_body(correspondence: &MessageText<'_>) {
    let mut input_values = correspondence.input_values();
    assert_eq!(wait_string(input_values.next()), "focused");
    assert_eq!(wait_i32(input_values.next()), 1);
    assert_eq!(wait_i32(input_values.next()), 0);
    let variant = contents_value(input_values.next().unwrap());
    assert_eq!(variant.value_type().bytes(), b"i");
    assert!(matches!(variant.input_value(), Ok(Amount::I32(0))));

    let Some(Ok(Amount::Dictionary(mut properties))) = input_values.next() else {
        panic!("se esperaba el diccionario de propiedades");
    };
    let (keycode, input_value) = properties.next().unwrap().unwrap();
    assert_eq!(wait_string(Some(Ok(keycode))), "accessible-name");
    assert_eq!(
        wait_string(Some(contents_value(Ok(input_value)).input_value())),
        "Aceptar"
    );
    let (keycode, input_value) = properties.next().unwrap().unwrap();
    assert_eq!(wait_string(Some(Ok(keycode))), "accessible-role");
    assert_eq!(
        wait_u32(Some(contents_value(Ok(input_value)).input_value())),
        43
    );
    assert!(properties.next().is_none());
    assert!(input_values.next().is_none());
}

#[test]
fn event_body_uses_fixed_types_and_skips_unneeded_fields() {
    let project_data = signal_state_changed(OrderBytes::Small);
    let correspondence = MessageText::decode_message(&project_data).unwrap();
    let signature = correspondence.masthead().data_fields.signature_body();
    let mut message_body = correspondence.message_body();
    let mut types = signature.types();
    assert_eq!(message_body.read_string().unwrap().bytes(), b"focused");
    assert_eq!(message_body.read_i32(), Ok(1));
    message_body.bypass(types.nth(2).unwrap()).unwrap();
    message_body.read_variant().unwrap();
    message_body.bypass(types.nth(1).unwrap()).unwrap();
    assert_eq!(message_body.remaining(), 0);
}

#[test]
fn get_items_decodes_both_orders() {
    for order in [OrderBytes::Small, OrderBytes::Large] {
        let project_data = response_get_items(order);
        let correspondence = MessageText::decode_message(&project_data).unwrap();
        let masthead = correspondence.masthead();
        assert_eq!(masthead.fixed.value_type, TypeMessage::ReturnMethod);
        assert_eq!(masthead.data_fields.serial_response, Some(7));
        assert_eq!(masthead.data_fields.destination.unwrap().bytes(), b":1.7");
        assert_eq!(
            masthead.data_fields.signature_body().bytes(),
            SIGNATURE_GET_ITEMS
        );

        let mut input_values = correspondence.input_values();
        let Some(Ok(Amount::List(mut nodes))) = input_values.next() else {
            panic!("se esperaba la lista de nodos");
        };
        assert_eq!(nodes.bytes_remaining(), 440);

        check_first_node(nodes.next());
        let second_item = nodes.next().unwrap().unwrap();
        // The node, three references of three values, and seven more fields.
        assert_eq!(traverse(second_item).unwrap(), 1 + 3 * 3 + 7);
        assert!(nodes.next().is_none());
        assert!(input_values.next().is_none());
    }
}

fn check_first_node(node: Option<Result<Amount<'_>, infrastructure_dbus::ErrorCable>>) {
    let Some(Ok(Amount::Structure(mut node))) = node else {
        panic!("se esperaba el primer nodo");
    };
    let Some(Ok(Amount::Structure(mut reference))) = node.next() else {
        panic!("se esperaba la referencia del objeto");
    };
    assert_eq!(wait_string(reference.next()), SENDER);
    assert_eq!(wait_path(reference.next()), PATH_OBJECT);
    assert!(reference.next().is_none());
    assert_eq!(node.bypass(), Some(Ok(())));
    let Some(Ok(Amount::Structure(mut parent_node))) = node.next() else {
        panic!("se esperaba la referencia del padre");
    };
    assert_eq!(parent_node.bypass(), Some(Ok(())));
    assert_eq!(wait_path(parent_node.next()), PATH_PARENT);
    assert_eq!(wait_i32(node.next()), 0);
    assert_eq!(wait_i32(node.next()), 3);
    let Some(Ok(Amount::List(interfaces))) = node.next() else {
        panic!("se esperaba la lista de interfaces");
    };
    let interfaces: Vec<String> = interfaces
        .map(|interface| wait_string(Some(interface)))
        .collect();
    assert_eq!(
        interfaces,
        ["org.a11y.atspi.Accessible", "org.a11y.atspi.Action"]
    );
    assert_eq!(wait_string(node.next()), "Aceptar");
    assert_eq!(wait_u32(node.next()), 43);
    assert_eq!(wait_string(node.next()), "");
    let Some(Ok(Amount::List(states))) = node.next() else {
        panic!("se esperaba la lista de estados");
    };
    let states: Vec<u32> = states
        .map(|current_status| wait_u32(Some(current_status)))
        .collect();
    assert_eq!(states, [0x100, 0x2]);
    assert!(node.next().is_none());
}

#[test]
fn skips_entire_node_list_in_one_step() {
    let project_data = response_get_items(OrderBytes::Large);
    let correspondence = MessageText::decode_message(&project_data).unwrap();
    let mut message_body = correspondence.message_body();
    message_body
        .skip_signature(correspondence.masthead().data_fields.signature_body())
        .unwrap();
    assert_eq!(message_body.remaining(), 0);
}

#[test]
fn body_in_other_order_is_not_mistaken_for_valid_value() {
    // The same signal with the first byte changed: the lengths are read backwards and it does not
    // fit.
    let mut project_data = signal_state_changed(OrderBytes::Small);
    project_data[0] = OrderBytes::Large.mark();
    assert!(MessageText::decode_message(&project_data).is_err());
}
