//! Control characters that an engine would take as orders.

/// Turns every control character into a space, except the line break and the tab.
///
/// eSpeak reads U+0001 as the start of an order inside the text, able to change the volume or the
/// voice from then on, so any page could silence the reader.
pub(crate) fn blank_controls(text: &mut [u8]) {
    let mut previous = 0;
    for byte in text {
        // In UTF-8 a byte under 0x20 is a whole character, and 0xC2 only starts one.
        if matches!(*byte, 1..=8 | 11..=31 | 127) {
            *byte = b' ';
        } else if previous == 0xc2 && matches!(*byte, 0x80..=0x9f) {
            // a no-break space keeps the count of bytes and of characters
            *byte = 0xa0;
        }
        previous = *byte;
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

    #[test]
    fn the_second_range_of_orders_becomes_spaces_too() {
        let mut text = "á\u{80}é\u{85}í\u{9f}ó\u{a1}\n\t".to_owned().into_bytes();
        blank_controls(&mut text);
        let expected = "á\u{a0}é\u{a0}í\u{a0}ó\u{a1}\n\t";
        assert_eq!(String::from_utf8(text).unwrap(), expected);
    }
}
