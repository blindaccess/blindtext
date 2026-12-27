//! Control characters that an engine would take as orders.

/// Turns every control character into a space, except the line break and the tab.
///
/// eSpeak reads U+0001 as the start of an order inside the text, able to change the volume or the
/// voice from then on, so any page could silence the reader.
pub(crate) fn blank_controls(text: &mut [u8]) {
    for byte in text {
        // In UTF-8 a byte under 0x20 is always a whole character.
        if matches!(*byte, 1..=8 | 11..=31 | 127) {
            *byte = b' ';
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::blank_controls;

    #[test]
    fn orders_become_spaces_and_the_text_stays() {
        let mut text = "hola \u{1}0A año\n\tfin\u{7f}".to_owned().into_bytes();
        blank_controls(&mut text);
        assert_eq!(String::from_utf8(text).unwrap(), "hola  0A año\n\tfin ");
    }
}
