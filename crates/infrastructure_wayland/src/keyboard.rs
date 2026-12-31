//! Decoding of `KeyEvent` from `org.freedesktop.a11y.KeyboardMonitor`.

use domain::KeyEvent;
use infrastructure_dbus::{
    DirectoryPath, ErrorCable, Header, MessageText, StringValue, TypeMessage,
};
use thiserror::Error;

pub const PATH_MONITOR_KEYBOARD: &str = "/org/freedesktop/a11y/Manager";
pub const INTERFACE_MONITOR_KEYBOARD: &str = "org.freedesktop.a11y.KeyboardMonitor";
pub const MEMBER_EVENT_KEYBOARD: &str = "KeyEvent";
pub const SIGNATURE_EVENT_KEYBOARD: &[u8] = b"buuuq";

// Match rule for the key events of one owner.
#[cfg(target_os = "linux")]
pub(crate) fn rule_events(owner: &str) -> String {
    format!(
        "type='signal',sender='{owner}',path='{PATH_MONITOR_KEYBOARD}',\
         interface='{INTERFACE_MONITOR_KEYBOARD}',member='{MEMBER_EVENT_KEYBOARD}'"
    )
}

#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum ErrorEventKeyboard {
    #[error("teclado.firma_invalida")]
    SignatureInvalidates,
    #[error("teclado.error_cable")]
    Cable(
        #[from]
        #[source]
        ErrorCable,
    ),
}

/// Whether this is the key signal of the owner, by its path, its interface and its sender.
fn is_key_event(masthead: &Header<'_>, asset_owner: &str) -> bool {
    let data_fields = &masthead.data_fields;
    masthead.fixed.value_type == TypeMessage::Signal
        && data_fields.file_path.map(DirectoryPath::spoken_text) == Some(PATH_MONITOR_KEYBOARD)
        && data_fields.interface.map(StringValue::bytes)
            == Some(INTERFACE_MONITOR_KEYBOARD.as_bytes())
        && data_fields.member.map(StringValue::bytes) == Some(MEMBER_EVENT_KEYBOARD.as_bytes())
        && data_fields.sender.map(StringValue::bytes) == Some(asset_owner.as_bytes())
}

/// Decodes the event if it matches the given interface, path and unique name. The name is validated
/// before comparing the sender.
///
/// # Errors
/// Returns an error if the signal's signature or body is malformed.
pub fn decode_message(
    correspondence: &MessageText<'_>,
    asset_owner: &str,
) -> Result<Option<KeyEvent>, ErrorEventKeyboard> {
    if !asset_owner.starts_with(':')
        || infrastructure_dbus::validate_name_bus(asset_owner.as_bytes()).is_err()
    {
        return Ok(None);
    }
    if !is_key_event(correspondence.masthead(), asset_owner) {
        return Ok(None);
    }
    let signature = correspondence.masthead().data_fields.signature_body();
    if signature.bytes() != SIGNATURE_EVENT_KEYBOARD {
        return Err(ErrorEventKeyboard::SignatureInvalidates);
    }
    read_event(correspondence).map(Some)
}

/// Reads the five values of the body, and nothing else.
fn read_event(correspondence: &MessageText<'_>) -> Result<KeyEvent, ErrorEventKeyboard> {
    let mut message_body = correspondence.message_body();
    let input_event = KeyEvent {
        released_resource: message_body.read_boolean()?,
        current_status: message_body.read_u32()?,
        symbol: message_body.read_u32()?,
        unichar: message_body.read_u32()?,
        source_code: message_body.read_u16()?,
    };
    let remaining_excess = message_body.remaining();
    if remaining_excess != 0 {
        return Err(ErrorEventKeyboard::Cable(ErrorCable::DataLeftovers {
            remaining_excess,
        }));
    }
    Ok(input_event)
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]

    use std::num::NonZeroU32;

    use super::*;
    use infrastructure_dbus::{DataFields, MethodSignature, OrderBytes, WriterMessage};

    const OWNER: &str = ":1.42";

    /// A key signal, whose fields each test changes one by one.
    struct Signal<'a> {
        order: OrderBytes,
        sender: &'a str,
        value_type: TypeMessage,
        file_path: &'a str,
        interface: &'a str,
        member: &'a str,
        signature: &'a [u8],
        release_resource: u32,
        unichar: u32,
        pending_queue: &'a [u8],
    }

    const SIGNAL: Signal<'static> = Signal {
        order: OrderBytes::Small,
        sender: OWNER,
        value_type: TypeMessage::Signal,
        file_path: PATH_MONITOR_KEYBOARD,
        interface: INTERFACE_MONITOR_KEYBOARD,
        member: MEMBER_EVENT_KEYBOARD,
        signature: SIGNATURE_EVENT_KEYBOARD,
        release_resource: 0,
        unichar: 0,
        pending_queue: &[],
    };

    fn correspondence(signal: &Signal<'_>) -> Vec<u8> {
        let &Signal {
            order,
            sender,
            value_type,
            file_path,
            interface,
            member,
            signature,
            release_resource,
            unichar,
            pending_queue,
        } = signal;
        let mut project_data = [0_u8; 256];
        let data_fields = DataFields {
            sender: Some(StringValue::of_text(sender)),
            ..DataFields::event_signal(
                DirectoryPath::new(file_path.as_bytes()).unwrap(),
                interface,
                member,
                MethodSignature::new(signature).unwrap(),
            )
        };
        let mut armed =
            WriterMessage::event_signal(&mut project_data, order, 1, &data_fields).unwrap();
        armed.message_body().write_u32(release_resource).unwrap();
        armed.message_body().write_u32(0x1234).unwrap();
        armed.message_body().write_u32(0x41).unwrap();
        armed.message_body().write_u32(unichar).unwrap();
        armed.message_body().write_u16(30).unwrap();
        if !pending_queue.is_empty() {
            armed.message_body().emit_bytes(pending_queue).unwrap();
        }
        let mut bytes = armed.complete().unwrap().to_vec();
        bytes[1] = value_type.byte();
        bytes
    }

    fn decode_bytes(bytes: &[u8]) -> Result<Option<KeyEvent>, ErrorEventKeyboard> {
        decode_message(&MessageText::decode_message(bytes)?, OWNER)
    }

    #[test]
    fn decodes_press_and_release_in_both_orders() {
        for order in [OrderBytes::Small, OrderBytes::Large] {
            for (release_resource, pressed_key) in [(0, true), (1, false)] {
                let bytes = correspondence(&Signal {
                    order,
                    release_resource,
                    unichar: u32::from('A'),
                    ..SIGNAL
                });
                let input_event = decode_bytes(&bytes).unwrap().unwrap();
                assert_eq!(input_event.released_resource, !pressed_key);
                assert_eq!(input_event.pressed_key(), pressed_key);
                assert_eq!(
                    (
                        input_event.current_status,
                        input_event.symbol,
                        input_event.source_code
                    ),
                    (0x1234, 0x41, 30)
                );
                assert_eq!(input_event.character(), Some('A'));
            }
        }
    }

    #[test]
    fn nul_or_invalid_unicode_preserves_raw_value() {
        for (unichar, anticipated) in [
            (0, None),
            (0xD800, None),
            (0x11_0000, None),
            (0x1F600, Some('😀')),
        ] {
            let bytes = correspondence(&Signal { unichar, ..SIGNAL });
            let input_event = decode_bytes(&bytes).unwrap().unwrap();
            assert_eq!(input_event.unichar, unichar);
            assert_eq!(input_event.character(), anticipated);
        }
    }

    #[test]
    fn ignores_foreign_metadata_and_requires_exact_unique_sender() {
        for signal in [
            Signal {
                sender: ":1.43",
                ..SIGNAL
            },
            Signal {
                value_type: TypeMessage::CallMethod,
                ..SIGNAL
            },
            Signal {
                file_path: "/otra",
                ..SIGNAL
            },
            Signal {
                interface: "org.otra",
                ..SIGNAL
            },
            Signal {
                member: "Otra",
                ..SIGNAL
            },
        ] {
            let bytes = correspondence(&signal);
            assert_eq!(decode_bytes(&bytes), Ok(None));
        }
    }

    #[test]
    fn rejects_empty_owner_or_known_name() {
        let bytes = correspondence(&SIGNAL);
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert_eq!(decode_message(&correspondence, ""), Ok(None));
        assert_eq!(
            decode_message(&correspondence, "org.gnome.Orca.KeyboardMonitor"),
            Ok(None)
        );
    }

    #[test]
    fn rejects_bad_signature_invalid_boolean_truncation_and_trailing_data() {
        let poor = correspondence(&Signal {
            signature: b"u",
            ..SIGNAL
        });
        assert_eq!(
            decode_bytes(&poor),
            Err(ErrorEventKeyboard::SignatureInvalidates)
        );

        let invalid_value = correspondence(&Signal {
            release_resource: 2,
            ..SIGNAL
        });
        assert!(matches!(
            decode_bytes(&invalid_value),
            Err(ErrorEventKeyboard::Cable(ErrorCable::BooleanInvalid {
                input_value: 2
            }))
        ));

        let complete_state = correspondence(&SIGNAL);
        let cut_short = &complete_state[..complete_state.len() - 1];
        assert!(matches!(
            decode_bytes(cut_short),
            Err(ErrorEventKeyboard::Cable(_))
        ));

        let extra_data = correspondence(&Signal {
            pending_queue: &[0xAA],
            ..SIGNAL
        });
        assert!(matches!(
            decode_bytes(&extra_data),
            Err(ErrorEventKeyboard::Cable(ErrorCable::DataLeftovers {
                remaining_excess: 1
            }))
        ));
    }
    #[test]
    fn num_lock_distinguishes_unknown_maps_and_preserves_unrelated_bits() {
        let mut input_event = KeyEvent {
            released_resource: false,
            current_status: 0x8000_0010,
            symbol: 97,
            unichar: 97,
            source_code: 30,
        };
        assert_eq!(input_event.lock_numeric_active(None), None);
        assert_eq!(
            input_event.lock_numeric_active(NonZeroU32::new(0x8000_0000)),
            Some(true)
        );
        assert_eq!(
            input_event.lock_numeric_active(NonZeroU32::new(0x20)),
            Some(false)
        );
        assert_eq!(input_event.current_status, 0x8000_0010);
        input_event.current_status = 0x10;
        assert_eq!(
            input_event.lock_numeric_active(NonZeroU32::new(0x8000_0000)),
            Some(false)
        );
        assert_eq!(input_event.lock_numeric_active(NonZeroU32::new(0)), None);
    }
}
