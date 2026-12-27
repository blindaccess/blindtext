//! Socket input and outgoing messages validate names. Raw decoding remains lazy.

use crate::faults::ErrorCable;

/// Length limit of interface, member and bus names, in bytes.
pub const LONG_MAXIMUM_NAME: usize = 255;

/// Validates an interface name.
///
/// # Errors
/// [`ErrorCable::InterfazInvalida`].
pub fn validate_interface(object_name: &[u8]) -> Result<(), ErrorCable> {
    is_name_with_points(object_name)
        .then_some(())
        .ok_or(ErrorCable::InterfaceInvalidates)
}

/// Validates an error name, which follows the rules of interfaces.
///
/// # Errors
/// [`ErrorCable::NombreErrorInvalido`].
pub fn validate_name_error(object_name: &[u8]) -> Result<(), ErrorCable> {
    is_name_with_points(object_name)
        .then_some(())
        .ok_or(ErrorCable::NameErrorInvalid)
}

/// Validates a member name.
///
/// # Errors
/// [`ErrorCable::MiembroInvalido`].
pub fn validate_member(object_name: &[u8]) -> Result<(), ErrorCable> {
    (object_name.len() <= LONG_MAXIMUM_NAME && is_element(object_name))
        .then_some(())
        .ok_or(ErrorCable::MemberInvalid)
}

/// Validates a bus name, unique or well-known.
///
/// # Errors
/// [`ErrorCable::NombreBusInvalido`].
pub fn validate_name_bus(object_name: &[u8]) -> Result<(), ErrorCable> {
    is_name_bus(object_name)
        .then_some(())
        .ok_or(ErrorCable::NameBusInvalid)
}

fn is_name_with_points(object_name: &[u8]) -> bool {
    object_name.len() <= LONG_MAXIMUM_NAME
        && object_name.contains(&b'.')
        && object_name.split(|&byte| byte == b'.').all(is_element)
}

/// Element of an interface or member: letters, digits and underscore, not starting with a digit.
fn is_element(element: &[u8]) -> bool {
    !starts_with_digit(element)
        && !element.is_empty()
        && element
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
}

fn is_name_bus(object_name: &[u8]) -> bool {
    if object_name.len() > LONG_MAXIMUM_NAME {
        return false;
    }
    let (unique, message_body) = match object_name.split_first() {
        Some((b':', remainder)) => (true, remainder),
        _ => (false, object_name),
    };
    message_body.contains(&b'.')
        && message_body
            .split(|&byte| byte == b'.')
            .all(|element| is_element_of_bus(element, unique))
}

/// On a bus, the hyphen is also valid, and a unique name may start with a digit.
fn is_element_of_bus(element: &[u8], unique: bool) -> bool {
    !element.is_empty()
        && (unique || !starts_with_digit(element))
        && element
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn starts_with_digit(element: &[u8]) -> bool {
    element.first().is_some_and(u8::is_ascii_digit)
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn interfaces() {
        for validates in [
            "org.a11y.atspi.Event.Object",
            "org.freedesktop.DBus",
            "a.b",
            "_a._b1",
            "org._7_zip.Plugin",
        ] {
            assert!(
                validate_interface(validates.as_bytes()).is_ok(),
                "{validates}"
            );
        }
        for invalidates in ["", "a", ".a", "a.", "a..b", "a.1b", "a.b-c", "a.ñ", "a b.c"] {
            assert_eq!(
                validate_interface(invalidates.as_bytes()),
                Err(ErrorCable::InterfaceInvalidates),
                "{invalidates}"
            );
        }
    }

    #[test]
    fn the_limit_of_255_bytes_is_valid_for_all() {
        let element = "a".repeat(127);
        let precise = format!("{element}.{element}");
        assert_eq!(precise.len(), 255);
        assert!(validate_interface(precise.as_bytes()).is_ok());
        assert!(validate_name_bus(precise.as_bytes()).is_ok());
        let length = format!("{precise}a");
        assert!(validate_interface(length.as_bytes()).is_err());
        assert!(validate_name_bus(length.as_bytes()).is_err());
        assert!(validate_member("a".repeat(255).as_bytes()).is_ok());
        assert!(validate_member("a".repeat(256).as_bytes()).is_err());
    }

    #[test]
    fn errors_follow_interface_rules() {
        assert!(validate_name_error(b"org.freedesktop.DBus.Error.Failed").is_ok());
        assert_eq!(
            validate_name_error(b"Failed"),
            Err(ErrorCable::NameErrorInvalid)
        );
    }

    #[test]
    fn participants() {
        for valid_state in ["GetItems", "_a", "a1"] {
            assert!(
                validate_member(valid_state.as_bytes()).is_ok(),
                "{valid_state}"
            );
        }
        for invalid_value in ["", "1a", "a.b", "a-b"] {
            assert_eq!(
                validate_member(invalid_value.as_bytes()),
                Err(ErrorCable::MemberInvalid),
                "{invalid_value}"
            );
        }
    }

    #[test]
    fn bus_names() {
        for valid_state in [
            "org.freedesktop.DBus",
            ":1.42",
            ":1.1a",
            "a-b.c_d",
            "org.a11y.atspi.Registry",
        ] {
            assert!(
                validate_name_bus(valid_state.as_bytes()).is_ok(),
                "{valid_state}"
            );
        }
        for invalid_value in [
            "", ":", "a", ".a.b", "a..b", "1a.b", "a.1b", ":1", ":1..2", "a.b c",
        ] {
            assert_eq!(
                validate_name_bus(invalid_value.as_bytes()),
                Err(ErrorCable::NameBusInvalid),
                "{invalid_value}"
            );
        }
    }
}
