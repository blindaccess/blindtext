//! Addresses, mails and paths inside a token, whose punctuation does not cut it.

pub(super) fn start_segment_special(token: &str) -> Option<usize> {
    [
        start_schema_url(token),
        start_www(token),
        start_mail(token),
        start_path(token),
    ]
    .into_iter()
    .flatten()
    .min()
}

// Walks backward from `://` only over the characters allowed in an ASCII scheme.
fn start_schema_url(token: &str) -> Option<usize> {
    let bytes = token.as_bytes();
    let mut lookup = 0;
    while let Some(comparative_relation) = token[lookup..].find("://") {
        let two_points = lookup + comparative_relation;
        let mut startup_state = two_points;
        while startup_state > 0 && is_character_schema(bytes[startup_state - 1]) {
            startup_state -= 1;
        }
        if startup_state < two_points && bytes[startup_state].is_ascii_alphabetic() {
            return Some(startup_state);
        }
        lookup = two_points + 3;
        if lookup >= token.len() {
            break;
        }
    }
    None
}

fn is_character_schema(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'.' | b'-')
}

fn start_www(token: &str) -> Option<usize> {
    let bytes = token.as_bytes();
    bytes.windows(4).enumerate().find_map(|(item_index, pane)| {
        (pane.eq_ignore_ascii_case(b"www.")
            && (item_index == 0 || is_delimiter_special(bytes[item_index - 1])))
        .then_some(item_index)
    })
}

fn start_mail(token: &str) -> Option<usize> {
    let bytes = token.as_bytes();
    for (at_sign, byte) in bytes.iter().enumerate() {
        if *byte != b'@' {
            continue;
        }
        let mut startup_state = at_sign;
        while startup_state > 0 && is_character_local_mail(bytes[startup_state - 1]) {
            startup_state -= 1;
        }
        if startup_state == at_sign {
            continue;
        }
        let mut end_domain = at_sign + 1;
        let mut there_is_letter_or_digit = false;
        while end_domain < bytes.len()
            && (bytes[end_domain].is_ascii_alphanumeric()
                || matches!(bytes[end_domain], b'.' | b'-'))
        {
            there_is_letter_or_digit |= bytes[end_domain].is_ascii_alphanumeric();
            end_domain += 1;
        }
        if there_is_letter_or_digit {
            return Some(startup_state);
        }
    }
    None
}

fn is_character_local_mail(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'%' | b'+' | b'-')
}

/// Whether an absolute, relative, home or drive path starts here.
fn begins_path(bytes: &[u8]) -> bool {
    match bytes {
        [b'/', ..] | [b'.' | b'~', b'/', ..] | [b'.', b'.', b'/', ..] => true,
        [drive, b':', b'/' | b'\\', ..] => drive.is_ascii_alphabetic(),
        _ => false,
    }
}

fn start_path(token: &str) -> Option<usize> {
    let bytes = token.as_bytes();
    (0..bytes.len()).find(|&position| {
        (position == 0 || is_delimiter_special(bytes[position - 1]))
            && begins_path(&bytes[position..])
    })
}

fn is_delimiter_special(byte: u8) -> bool {
    !byte.is_ascii_alphanumeric() && byte != b'_'
}
