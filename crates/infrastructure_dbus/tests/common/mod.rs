//! Test support: byte-by-byte assembly of messages and full walk of values.
#![allow(dead_code)]

#[cfg(unix)]
pub mod address;
pub mod generators;
pub mod traversal;

use infrastructure_dbus::{ErrorCable, MessageText, OrderBytes};

/// Reads until a whole message has arrived, however it is split, and returns its serial. The
/// reader needs its own timeout, so that a silent one does not pass the deadline by much.
pub fn read_call_serial(
    reader: &mut impl std::io::Read,
    deadline: std::time::Instant,
) -> Result<u32, Box<dyn std::error::Error>> {
    let mut bytes = [0_u8; 512];
    let mut length = 0;
    while std::time::Instant::now() < deadline {
        let count = reader.read(&mut bytes[length..])?;
        if count == 0 {
            return Err("closed before a whole call".into());
        }
        length += count;
        match MessageText::decode_message(&bytes[..length]) {
            Ok(call) => return Ok(call.masthead().fixed.serial),
            Err(ErrorCable::MessageIncomplete { .. }) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Err("the call did not arrive in time".into())
}

/// Method return for `serial_response` with an `ay` body of `bytes` bytes, built by hand. With a
/// large `bytes` it does not fit in a small reception: it serves to test skipping oversized
/// messages.
pub fn return_with_array_of_bytes(serial_response: u32, serial: u32, bytes: u32) -> Vec<u8> {
    let long_body = bytes + 4;
    let mut correspondence = vec![b'l', 2, 0, 1];
    correspondence.extend_from_slice(&long_body.to_le_bytes());
    correspondence.extend_from_slice(&serial.to_le_bytes());
    // Two 8-byte fields: REPLY_SERIAL (u) and SIGNATURE (g, "ay").
    correspondence.extend_from_slice(&16_u32.to_le_bytes());
    correspondence.extend_from_slice(&[5, 1, b'u', 0]);
    correspondence.extend_from_slice(&serial_response.to_le_bytes());
    correspondence.extend_from_slice(&[8, 1, b'g', 0, 2, b'a', b'y', 0]);
    correspondence.extend_from_slice(&bytes.to_le_bytes());
    correspondence.resize(correspondence.len() + bytes as usize, 0xab);
    correspondence
}

/// Builds a message by hand. It knows nothing about alignment: each padding is set explicitly, so
/// the test shares no logic with the reader or the writer.
pub struct Armed {
    pub order: OrderBytes,
    pub bytes: Vec<u8>,
}

impl Armed {
    pub fn new(order: OrderBytes) -> Self {
        Self {
            order,
            bytes: Vec::new(),
        }
    }

    pub fn raw_bytes(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    pub fn padding(&mut self, quantity: usize) {
        self.bytes.resize(self.bytes.len() + quantity, 0);
    }

    pub fn u32(&mut self, input_value: u32) {
        match self.order {
            OrderBytes::Small => self.raw_bytes(&input_value.to_le_bytes()),
            OrderBytes::Large => self.raw_bytes(&input_value.to_be_bytes()),
        }
    }

    pub fn i32(&mut self, input_value: i32) {
        self.u32(u32::from_ne_bytes(input_value.to_ne_bytes()));
    }

    /// length, text and nul.
    pub fn spoken_text(&mut self, spoken_text: &str) {
        let length = u32::try_from(spoken_text.len()).unwrap_or(u32::MAX);
        self.u32(length);
        self.raw_bytes(spoken_text.as_bytes());
        self.raw_bytes(&[0]);
    }

    /// Start of a header field: code and signature of a single character.
    pub fn data_field(&mut self, source_code: u8, value_type: u8) {
        self.raw_bytes(&[source_code, 1, value_type, 0]);
    }
}

pub const PATH_OBJECT: &str = "/org/a11y/atspi/accessible/2";
pub const PATH_ROOT: &str = "/org/a11y/atspi/accessible/root";
pub const PATH_PARENT: &str = "/org/a11y/atspi/accessible/1";
pub const PATH_CHILD: &str = "/org/a11y/atspi/accessible/3";
pub const SENDER: &str = ":1.42";
pub const SIGNATURE_EVENT: &[u8] = b"siiva{sv}";
pub const SIGNATURE_GET_ITEMS: &[u8] = b"a((so)(so)(so)iiassusau)";

/// `org.a11y.atspi.Event.Object.StateChanged` signal with the shape `siiva{sv}`. Each comment gives
/// the position, counted from the start of the message.
pub fn signal_state_changed(order: OrderBytes) -> Vec<u8> {
    let mut m = Armed::new(order);
    // 0: order, signal, no reply, version
    m.raw_bytes(&[order.mark(), 4, 1, 1]);
    m.u32(100); // 4: length of the body
    m.u32(77); // 8: serial
    m.u32(135); // 12: length of the list of fields

    // 16: PATH
    m.data_field(1, b'o');
    m.spoken_text(PATH_OBJECT); // 20, ends at 53
    m.padding(3);
    // 56: INTERFACE
    m.data_field(2, b's');
    m.spoken_text("org.a11y.atspi.Event.Object"); // 60, ends at 92
    m.padding(4);
    // 96: MEMBER
    m.data_field(3, b's');
    m.spoken_text("StateChanged"); // 100, ends at 117
    m.padding(3);
    // 120: SENDER
    m.data_field(7, b's');
    m.spoken_text(SENDER); // 124, ends at 134
    m.padding(2);
    // 136: SIGNATURE
    m.data_field(8, b'g');
    m.raw_bytes(&[9]); // 140: length of the signature
    m.raw_bytes(SIGNATURE_EVENT); // 141
    m.raw_bytes(&[0]); // 150, the fields end at 151
    m.padding(1);
    state_changed_body(&mut m);
    assert_eq!(m.bytes.len(), 252);
    m.bytes
}

/// Body of the signal, from the position 152.
fn state_changed_body(m: &mut Armed) {
    m.spoken_text("focused"); // ends at 164
    m.i32(1); // 164: detail1
    m.i32(0); // 168: detail2
    m.raw_bytes(&[1, b'i', 0]); // 172: variante
    m.padding(1);
    m.i32(0); // 176: value of the variant
    m.u32(68); // 180: length of the dictionary, already at a boundary of 8 at 184
    m.spoken_text("accessible-name"); // 184, ends at 204
    m.raw_bytes(&[1, b's', 0]); // 204
    m.padding(1);
    m.spoken_text("Aceptar"); // 208, ends at 220
    m.padding(4);
    m.spoken_text("accessible-role"); // 224, ends at 244
    m.raw_bytes(&[1, b'u', 0]); // 244
    m.padding(1);
    m.u32(43); // 248, ends at 252
}

/// Reply to `Cache.GetItems` with signature `a((so)(so)(so)iiassusau)` and two nodes.
pub fn response_get_items(order: OrderBytes) -> Vec<u8> {
    let mut m = Armed::new(order);
    m.raw_bytes(&[order.mark(), 2, 1, 1]); // 0: method return
    m.u32(448); // 4: length of the body
    m.u32(78); // 8: serial
    m.u32(70); // 12: length of the list of fields

    // 16: REPLY_SERIAL
    m.data_field(5, b'u');
    m.u32(7); // 20
    // 24: DESTINATION
    m.data_field(6, b's');
    m.spoken_text(":1.7"); // 28, ends at 37
    m.padding(3);
    // 40: SENDER
    m.data_field(7, b's');
    m.spoken_text(SENDER); // 44, ends at 54
    m.padding(2);
    // 56: SIGNATURE
    m.data_field(8, b'g');
    m.raw_bytes(&[24]); // 60
    m.raw_bytes(SIGNATURE_GET_ITEMS); // 61
    m.raw_bytes(&[0]); // 85, the fields end at 86
    m.padding(2);

    // 88: body. Length of the list and padding up to the 8-byte boundary of the element.
    m.u32(440);
    m.padding(4);
    first_node(&mut m);
    second_node(&mut m);
    assert_eq!(m.bytes.len(), 536);
    m.bytes
}

/// Node from the position 96, with interfaces and states.
fn first_node(m: &mut Armed) {
    m.spoken_text(SENDER); // ends at 106
    m.padding(2);
    m.spoken_text(PATH_OBJECT); // 108, ends at 141
    m.padding(3);
    m.spoken_text(SENDER); // 144, ends at 154
    m.padding(2);
    m.spoken_text(PATH_ROOT); // 156, ends at 192
    m.spoken_text(SENDER); // 192, ends at 202
    m.padding(2);
    m.spoken_text(PATH_PARENT); // 204, ends at 237
    m.padding(3);
    m.i32(0); // 240: índice
    m.i32(3); // 244: number of children
    m.u32(58); // 248: length of the list of interfaces
    m.spoken_text("org.a11y.atspi.Accessible"); // 252, ends at 282
    m.padding(2);
    m.spoken_text("org.a11y.atspi.Action"); // 284, ends at 310
    m.padding(2);
    m.spoken_text("Aceptar"); // 312, ends at 324
    m.u32(43); // 324: rol
    m.spoken_text(""); // 328, ends at 333
    m.padding(3);
    m.u32(8); // 336: length of the list of states
    m.u32(0x100); // 340
    m.u32(0x2); // 344
    m.padding(4);
}

/// Node from the position 352, with its lists empty.
fn second_node(m: &mut Armed) {
    m.spoken_text(SENDER); // ends at 362
    m.padding(2);
    m.spoken_text(PATH_CHILD); // 364, ends at 397
    m.padding(3);
    m.spoken_text(SENDER); // 400, ends at 410
    m.padding(2);
    m.spoken_text(PATH_ROOT); // 412, ends at 448
    m.spoken_text(SENDER); // 448, ends at 458
    m.padding(2);
    m.spoken_text(PATH_OBJECT); // 460, ends at 493
    m.padding(3);
    m.i32(1); // 496: índice
    m.i32(0); // 500: number of children
    m.u32(0); // 504: empty list of interfaces
    m.spoken_text(""); // 508, ends at 513
    m.padding(3);
    m.u32(7); // 516: rol
    m.spoken_text("Botón"); // 520, ends at 531
    m.padding(1);
    m.u32(0); // 532: empty list of states
}
