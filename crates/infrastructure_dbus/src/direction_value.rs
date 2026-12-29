//! Interprets D-Bus unix addresses without querying the system.

use thiserror::Error;

/// Unix transport whose escapes are already decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransportUnix {
    DirectoryPath(Vec<u8>),
    Abstract(Vec<u8>),
}

/// Unix address and, if present, the server's hexadecimal identifier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectionUnix {
    pub transport: TransportUnix,
    pub guid: Option<[u8; 16]>,
}

/// Syntax failures or options not supported by this parser.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum ErrorDirection {
    #[error("la dirección debe empezar con unix:")]
    TransportInvalid,
    #[error("la dirección contiene una opción vacía o mal formada")]
    OptionBadFormed,
    #[error("la opción de dirección es solo de servidor y un cliente no puede usarla")]
    OptionNoSupported,
    #[error("la dirección repite una opción")]
    OptionRepeated,
    #[error("la dirección necesita exactamente una ruta o un nombre abstracto")]
    TransportMissing,
    #[error("la dirección no puede combinar ruta y nombre abstracto")]
    TransportsDuplicates,
    #[error("la ruta unix está vacía o contiene un byte nul")]
    PathInvalidates,
    #[error("el nombre abstracto está vacío")]
    NameAbstractEmpty,
    #[error("un escape porcentual no tiene dos cifras hexadecimales")]
    EscapeInvalid,
    #[error("un byte de la dirección debía estar escapado")]
    ByteWithoutEscape,
    #[error("el guid debe tener 32 cifras hexadecimales")]
    GuidInvalid,
}

/// Walks a list of addresses separated by `;`, like `DBUS_SESSION_BUS_ADDRESS`.
///
/// Each element is the result of [`parse_direction`] on one address. If one fails, the
/// iterator continues with the next: the caller tries in order and keeps the first that connects. A
/// trailing `;` in the list is accepted and does not produce an empty address.
#[must_use]
pub fn parse_addresses(addresses: &str) -> AddressesUnix<'_> {
    AddressesUnix {
        remaining: Some(addresses),
    }
}

/// Iterator of [`parse_directions`].
#[derive(Clone, Debug)]
pub struct AddressesUnix<'a> {
    remaining: Option<&'a str>,
}

impl Iterator for AddressesUnix<'_> {
    type Item = Result<DirectionUnix, ErrorDirection>;

    fn next(&mut self) -> Option<Self::Item> {
        let spoken_text = self.remaining.take()?;
        match spoken_text.split_once(';') {
            Some((current_item, remainder)) => {
                // A final `;` does not open a new address.
                self.remaining = (!remainder.is_empty()).then_some(remainder);
                Some(parse_direction(current_item))
            }
            None => (!spoken_text.is_empty()).then(|| parse_direction(spoken_text)),
        }
    }
}

/// Interprets a single `unix:path=` or `unix:abstract=` address and its optional `guid`.
///
/// Values are decoded byte by byte to support non-UTF-8 unix names. Keys the specification does not
/// define for this transport are ignored, to coexist with future extensions. `runtime`, `dir` and
/// `tmpdir` belong to the server, and a client cannot use them. It does not interpret lists: for
/// several addresses separated by `;`, see [`parse_directions`].
///
/// # Errors
///
/// Returns `ErrorDirection` if the transport, options, escapes or the guid are invalid.
pub fn parse_direction(direction_value: &str) -> Result<DirectionUnix, ErrorDirection> {
    let options = direction_value
        .strip_prefix("unix:")
        .ok_or(ErrorDirection::TransportInvalid)?;
    let mut read = ReadOptions::default();
    for option in options.split(',') {
        read.take(option)?;
    }
    Ok(DirectionUnix {
        transport: transport_of(read.file_path, read.abstract_value)?,
        guid: read.guid,
    })
}

/// The options of an address that matter to a client.
#[derive(Default)]
struct ReadOptions {
    file_path: Option<Vec<u8>>,
    abstract_value: Option<Vec<u8>>,
    guid: Option<[u8; 16]>,
}

impl ReadOptions {
    // Read one option with its value.
    fn take(&mut self, option: &str) -> Result<(), ErrorDirection> {
        let (key, value) = option
            .split_once('=')
            .ok_or(ErrorDirection::OptionBadFormed)?;
        let is_recognized = matches!(key, "path" | "abstract" | "guid");
        if key.is_empty() || (is_recognized && value.is_empty()) {
            return Err(ErrorDirection::OptionBadFormed);
        }
        match key {
            "path" => set_once(&mut self.file_path, || decode_value(value)),
            "abstract" => set_once(&mut self.abstract_value, || decode_value(value)),
            "guid" => set_once(&mut self.guid, || decode_guid(value)),
            "runtime" | "dir" | "tmpdir" => Err(ErrorDirection::OptionNoSupported),
            // Unknown key: it is ignored, but its value is still subject to the escape rules.
            _ => decode_value(value).map(drop),
        }
    }
}

// Store the value of an option that can come only once.
fn set_once<T>(
    slot: &mut Option<T>,
    value: impl FnOnce() -> Result<T, ErrorDirection>,
) -> Result<(), ErrorDirection> {
    if slot.is_some() {
        return Err(ErrorDirection::OptionRepeated);
    }
    *slot = Some(value()?);
    Ok(())
}

// The place of the socket, which has to be exactly one.
fn transport_of(
    file_path: Option<Vec<u8>>,
    abstract_value: Option<Vec<u8>>,
) -> Result<TransportUnix, ErrorDirection> {
    match (file_path, abstract_value) {
        (Some(bytes), None) if !bytes.is_empty() && !bytes.contains(&0) => {
            Ok(TransportUnix::DirectoryPath(bytes))
        }
        (Some(_), None) => Err(ErrorDirection::PathInvalidates),
        (None, Some(bytes)) if !bytes.is_empty() => Ok(TransportUnix::Abstract(bytes)),
        (None, Some(_)) => Err(ErrorDirection::NameAbstractEmpty),
        (Some(_), Some(_)) => Err(ErrorDirection::TransportsDuplicates),
        (None, None) => Err(ErrorDirection::TransportMissing),
    }
}

fn decode_value(input_value: &str) -> Result<Vec<u8>, ErrorDirection> {
    let bytes = input_value.as_bytes();
    let mut outcome = Vec::with_capacity(bytes.len());
    let mut item_index = 0;
    while item_index < bytes.len() {
        let byte = bytes
            .get(item_index)
            .copied()
            .ok_or(ErrorDirection::EscapeInvalid)?;
        if byte == b'%' {
            let following = item_index
                .checked_add(1)
                .ok_or(ErrorDirection::EscapeInvalid)?;
            let final_escape = item_index
                .checked_add(2)
                .ok_or(ErrorDirection::EscapeInvalid)?;
            let high = bytes
                .get(following)
                .and_then(|numeral| value_hex(*numeral))
                .ok_or(ErrorDirection::EscapeInvalid)?;
            let low = bytes
                .get(final_escape)
                .and_then(|numeral| value_hex(*numeral))
                .ok_or(ErrorDirection::EscapeInvalid)?;
            outcome.push((high << 4) | low);
            item_index = item_index
                .checked_add(3)
                .ok_or(ErrorDirection::EscapeInvalid)?;
        } else {
            if !is_byte_optional(byte) {
                return Err(ErrorDirection::ByteWithoutEscape);
            }
            outcome.push(byte);
            item_index = item_index
                .checked_add(1)
                .ok_or(ErrorDirection::EscapeInvalid)?;
        }
    }
    Ok(outcome)
}

pub(crate) fn decode_guid(input_value: &str) -> Result<[u8; 16], ErrorDirection> {
    let bytes = input_value.as_bytes();
    let mut decoded = [0_u8; 32];
    let mut length = 0_usize;
    let mut item_index = 0_usize;
    while item_index < bytes.len() {
        let byte = bytes
            .get(item_index)
            .copied()
            .ok_or(ErrorDirection::EscapeInvalid)?;
        let (byte, advance) = if byte == b'%' {
            let following = item_index
                .checked_add(1)
                .ok_or(ErrorDirection::EscapeInvalid)?;
            let final_escape = item_index
                .checked_add(2)
                .ok_or(ErrorDirection::EscapeInvalid)?;
            let high = bytes
                .get(following)
                .and_then(|numeral| value_hex(*numeral))
                .ok_or(ErrorDirection::EscapeInvalid)?;
            let low = bytes
                .get(final_escape)
                .and_then(|numeral| value_hex(*numeral))
                .ok_or(ErrorDirection::EscapeInvalid)?;
            ((high << 4) | low, 3)
        } else {
            if !is_byte_optional(byte) {
                return Err(ErrorDirection::ByteWithoutEscape);
            }
            (byte, 1)
        };
        let destination = decoded.get_mut(length).ok_or(ErrorDirection::GuidInvalid)?;
        *destination = byte;
        length = length.checked_add(1).ok_or(ErrorDirection::GuidInvalid)?;
        item_index = item_index
            .checked_add(advance)
            .ok_or(ErrorDirection::EscapeInvalid)?;
    }
    if length != decoded.len() {
        return Err(ErrorDirection::GuidInvalid);
    }
    let mut outcome = [0; 16];
    let (pairs, remainder) = decoded.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(ErrorDirection::GuidInvalid);
    }
    for (item_index, couple) in pairs.iter().enumerate() {
        let high = value_hex(couple[0]).ok_or(ErrorDirection::GuidInvalid)?;
        let low = value_hex(couple[1]).ok_or(ErrorDirection::GuidInvalid)?;
        if let Some(byte) = outcome.get_mut(item_index) {
            *byte = (high << 4) | low;
        }
    }
    Ok(outcome)
}

fn value_hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte.saturating_sub(b'0')),
        b'a'..=b'f' => Some(byte.saturating_sub(b'a').saturating_add(10)),
        b'A'..=b'F' => Some(byte.saturating_sub(b'A').saturating_add(10)),
        _ => None,
    }
}

/// Bytes the specification leaves unescaped: `[-0-9A-Za-z_/.\*]`, with the backslash and the
/// asterisk included. libdbus writes its addresses this way.
fn is_byte_optional(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'/' | b'\\' | b'.' | b'*')
}

/// The address of a socket file, with what D-Bus does not take as it is escaped.
#[cfg(test)]
pub(crate) fn unix_path_address(path: &std::path::Path) -> String {
    use std::fmt::Write;
    use std::os::unix::ffi::OsStrExt;

    let mut address = String::from("unix:path=");
    for &byte in path.as_os_str().as_bytes() {
        if is_byte_optional(byte) {
            address.push(char::from(byte));
        } else {
            let _ = write!(address, "%{byte:02x}");
        }
    }
    address
}

#[cfg(test)]
mod test_suite {
    use super::{DirectionUnix, ErrorDirection, TransportUnix, parse_addresses, parse_direction};

    use proptest::prelude::*;

    // A temporary folder may have any of these in its name.
    #[test]
    fn a_socket_path_survives_its_escaping() {
        let path = "/tmp/a space, 100%/bus.sock";
        let address = super::unix_path_address(std::path::Path::new(path));
        let parsed = super::parse_direction(&address).map(|parsed| parsed.transport);
        let expected = super::TransportUnix::DirectoryPath(path.as_bytes().to_vec());
        assert_eq!(parsed, Ok(expected));
    }

    #[test]
    fn parses_path_and_hex_guid() {
        let direction_value =
            parse_direction("unix:path=/run/user/1000/bus,guid=00112233445566778899aAbBcCdDeEfF");
        assert_eq!(
            direction_value,
            Ok(DirectionUnix {
                transport: TransportUnix::DirectoryPath(b"/run/user/1000/bus".to_vec()),
                guid: Some([
                    0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc,
                    0xdd, 0xee, 0xff,
                ]),
            })
        );
    }

    #[test]
    fn decodes_byte_escapes_and_accepts_abstract_name() {
        assert_eq!(
            parse_direction("unix:abstract=/tmp/bus%20privado%2Cuno"),
            Ok(DirectionUnix {
                transport: TransportUnix::Abstract(b"/tmp/bus privado,uno".to_vec()),
                guid: None,
            })
        );
        assert_eq!(
            parse_direction("unix:path=/tmp/%FF"),
            Ok(DirectionUnix {
                transport: TransportUnix::DirectoryPath(b"/tmp/\xff".to_vec()),
                guid: None,
            })
        );
    }

    #[test]
    fn rejects_invalid_forms_and_ambiguous_options() {
        for (input_entry, anticipated) in [
            ("tcp:host=localhost", ErrorDirection::TransportInvalid),
            ("unix:path=", ErrorDirection::OptionBadFormed),
            ("unix:path=/tmp/a%2", ErrorDirection::EscapeInvalid),
            ("unix:path=/tmp/a%GG", ErrorDirection::EscapeInvalid),
            ("unix:path=/tmp/a b", ErrorDirection::ByteWithoutEscape),
            ("unix:path=/tmp/a%00", ErrorDirection::PathInvalidates),
            ("unix:path=/tmp/a\0b", ErrorDirection::ByteWithoutEscape),
            (
                "unix:path=/tmp/a,abstract=b",
                ErrorDirection::TransportsDuplicates,
            ),
            ("unix:abstract=a,abstract=b", ErrorDirection::OptionRepeated),
            (
                "unix:path=/tmp/a,path=/tmp/b",
                ErrorDirection::OptionRepeated,
            ),
            (
                "unix:path=/tmp/a,guid=00112233445566778899aabbccddeeff,guid=00112233445566778899aabbccddeeff",
                ErrorDirection::OptionRepeated,
            ),
            (
                "unix:path=/tmp/a;unix:path=/tmp/b",
                ErrorDirection::ByteWithoutEscape,
            ),
            ("unix:path=/tmp/a,guid=1234", ErrorDirection::GuidInvalid),
            ("unix:runtime=yes", ErrorDirection::OptionNoSupported),
        ] {
            assert_eq!(
                parse_direction(input_entry),
                Err(anticipated),
                "{input_entry}"
            );
        }
    }

    fn file_path(spoken_text: &[u8]) -> DirectionUnix {
        DirectionUnix {
            transport: TransportUnix::DirectoryPath(spoken_text.to_vec()),
            guid: None,
        }
    }

    #[test]
    fn parses_semicolon_separated_list() {
        let addresses: Vec<_> = parse_addresses(
            "unix:path=/tmp/a;unix:abstract=/tmp/b,guid=00112233445566778899aabbccddeeff",
        )
        .collect();
        assert_eq!(
            addresses,
            vec![
                Ok(file_path(b"/tmp/a")),
                Ok(DirectionUnix {
                    transport: TransportUnix::Abstract(b"/tmp/b".to_vec()),
                    guid: Some([
                        0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb,
                        0xcc, 0xdd, 0xee, 0xff,
                    ]),
                }),
            ]
        );
    }

    #[test]
    fn failed_address_does_not_abort_later_addresses() {
        // Regression: before, a `;` or an unusual option rejected the entire list.
        let addresses: Vec<_> = parse_addresses(
            "tcp:host=localhost;unix:path=/tmp/a%2;unix:runtime=yes;;unix:path=/tmp/ok",
        )
        .collect();
        assert_eq!(
            addresses,
            vec![
                Err(ErrorDirection::TransportInvalid),
                Err(ErrorDirection::EscapeInvalid),
                Err(ErrorDirection::OptionNoSupported),
                Err(ErrorDirection::TransportInvalid),
                Ok(file_path(b"/tmp/ok")),
            ]
        );
    }

    #[test]
    fn accepts_trailing_semicolon_and_empty_list() {
        let with_final: Vec<_> = parse_addresses("unix:path=/tmp/a;").collect();
        assert_eq!(with_final, vec![Ok(file_path(b"/tmp/a"))]);
        let two_endings: Vec<_> = parse_addresses("unix:path=/tmp/a;;").collect();
        assert_eq!(
            two_endings,
            vec![
                Ok(file_path(b"/tmp/a")),
                Err(ErrorDirection::TransportInvalid)
            ]
        );
        assert_eq!(parse_addresses("").count(), 0);
        assert_eq!(parse_addresses(";").count(), 1);
    }

    #[test]
    fn ignores_unknown_keys_but_requires_a_transport() {
        assert_eq!(
            parse_direction("unix:futura=algo%20x,path=/tmp/a,otra="),
            Ok(file_path(b"/tmp/a"))
        );
        assert_eq!(
            parse_direction("unix:futura=algo"),
            Err(ErrorDirection::TransportMissing)
        );
        // The value of an ignored key is still subject to the escape rules.
        assert_eq!(
            parse_direction("unix:futura=%2,path=/tmp/a"),
            Err(ErrorDirection::EscapeInvalid)
        );
        // Without an equals sign it is not a key-value pair.
        assert_eq!(
            parse_direction("unix:futura,path=/tmp/a"),
            Err(ErrorDirection::OptionBadFormed)
        );
    }

    #[test]
    fn backslash_is_accepted_unescaped_as_libdbus_expects() {
        assert_eq!(
            parse_direction("unix:path=/tmp/a\\b"),
            Ok(file_path(b"/tmp/a\\b"))
        );
        assert_eq!(
            parse_direction("unix:path=/tmp/a%5Cb"),
            Ok(file_path(b"/tmp/a\\b"))
        );
    }

    proptest! {
        #[test]
        fn preserves_bytes_to_the_encode_and_decode_name_abstract(bytes in prop::collection::vec(any::<u8>(), 1..128)) {
            let mut direction_value = String::from("unix:abstract=");
            for byte in &bytes {
                use std::fmt::Write as _;
                write!(&mut direction_value, "%{byte:02X}").unwrap();
            }

            prop_assert_eq!(
                parse_direction(&direction_value),
                Ok(DirectionUnix {
                    transport: TransportUnix::Abstract(bytes),
                    guid: None,
                })
            );
        }
    }
}
