//! The cookies of the user that open a display of this computer.

use std::env;
use std::io::Read;
use std::path::PathBuf;

/// The families of an entry of the cookie file for this computer and for any one.
const FAMILY_LOCAL: u16 = 256;
const FAMILY_WILD: u16 = 0xFFFF;
pub(super) const COOKIE_NAME: &[u8] = b"MIT-MAGIC-COOKIE-1";
const COOKIE_FILE_LIMIT: u64 = 64 * 1024;
const COOKIE_ATTEMPTS: usize = 8;

/// Reads the cookies of the user; a server without them accepts an empty one.
pub(super) fn read_cookie_file() -> Vec<u8> {
    let path = env::var_os("XAUTHORITY")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".Xauthority")));
    let mut content = Vec::new();
    if let Some(file) = path.and_then(|path| ffi_linux::open_regular(&path).ok()) {
        let _ = file.take(COOKIE_FILE_LIMIT).read_to_end(&mut content);
    }
    content
}

/// Finds the cookies of a display of this computer, and ends with an empty one. The file may have
/// the ones of other computers, which nobody else should receive.
pub(super) fn cookies(mut content: &[u8], host: &[u8], number: &[u8]) -> Vec<Vec<u8>> {
    let mut found = Vec::new();
    while let Some(entry) = next_cookie(&mut content) {
        let is_here = match entry.family {
            FAMILY_LOCAL => entry.address == host,
            FAMILY_WILD => true,
            _ => false,
        };
        let matches = is_here && (entry.display.is_empty() || entry.display == number);
        if matches && entry.name == COOKIE_NAME && found.len() < COOKIE_ATTEMPTS {
            found.push(entry.data.to_vec());
        }
    }
    found.push(Vec::new());
    found
}

/// One entry of the cookie file.
struct Entry<'a> {
    family: u16,
    address: &'a [u8],
    display: &'a [u8],
    name: &'a [u8],
    data: &'a [u8],
}

/// Reads the next entry.
fn next_cookie<'a>(content: &mut &'a [u8]) -> Option<Entry<'a>> {
    let (family, rest) = content.split_at_checked(2)?;
    let family = u16::from_be_bytes([family[0], family[1]]);
    *content = rest;
    let mut field = || {
        let (length, rest) = content.split_at_checked(2)?;
        let length = usize::from(u16::from_be_bytes([length[0], length[1]]));
        let (value, rest) = rest.split_at_checked(length)?;
        *content = rest;
        Some(value)
    };
    Some(Entry {
        family,
        address: field()?,
        display: field()?,
        name: field()?,
        data: field()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Write one entry of the cookie file.
    fn entry(display: &str, name: &[u8], data: &[u8]) -> Vec<u8> {
        entry_of(FAMILY_LOCAL, b"debian", display, name, data)
    }

    // The same for a computer of any family.
    fn entry_of(family: u16, host: &[u8], display: &str, name: &[u8], data: &[u8]) -> Vec<u8> {
        let mut bytes = family.to_be_bytes().to_vec();
        for field in [host, display.as_bytes(), name, data] {
            bytes.extend_from_slice(&u16::try_from(field.len()).unwrap().to_be_bytes());
            bytes.extend_from_slice(field);
        }
        bytes
    }

    // Other displays, other methods and a cut file give no cookie.
    #[test]
    fn cookies_belong_to_the_display() {
        let mut content = entry("1", COOKIE_NAME, b"other");
        content.extend(entry("0", b"XDM", b"method"));
        content.extend(entry("0", COOKIE_NAME, b"mine"));
        content.extend(entry("", COOKIE_NAME, b"any"));
        content.extend_from_slice(&[1, 0, 0]);
        let expected: [&[u8]; 3] = [b"mine", b"any", b""];
        assert_eq!(cookies(&content, b"debian", b"0"), expected);
        assert_eq!(cookies(&[], b"debian", b"0"), [b""]);
    }

    // The cookies of other computers never go to this server, nor take the place of its own.
    #[test]
    fn cookies_of_other_computers_stay_in_the_file() {
        let mut content = Vec::new();
        for _ in 0..COOKIE_ATTEMPTS {
            content.extend(entry_of(0, &[10, 0, 0, 7], "0", COOKIE_NAME, b"remote"));
            content.extend(entry_of(FAMILY_LOCAL, b"other", "0", COOKIE_NAME, b"other"));
        }
        content.extend(entry("0", COOKIE_NAME, b"mine"));
        content.extend(entry_of(FAMILY_WILD, b"", "0", COOKIE_NAME, b"any"));
        let expected: [&[u8]; 3] = [b"mine", b"any", b""];
        assert_eq!(cookies(&content, b"debian", b"0"), expected);
    }
}
