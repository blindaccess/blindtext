//! Keeps the accent until the next key that can produce text.

use infrastructure_wayland::keyboard::EventKeyboard;
use unicode_normalization::char::compose;

use super::super::text_cursor::MASK_CONTROL;

#[derive(Default)]
pub(in super::super) struct DeadKey(Option<char>);

impl DeadKey {
    // Keeps the accent when Shift or AltGr is pressed and invalidates it when navigating.
    pub(in super::super) fn observe(&mut self, event: EventKeyboard, command: bool) {
        if command || event.current_status & MASK_CONTROL != 0 {
            self.0 = None;
        } else if let Some(accent) = combining_accent(event.symbol) {
            self.0 = Some(accent);
        } else if event.character().is_none_or(char::is_control)
            && !matches!(event.symbol, 0xffe1 | 0xffe2 | 0xfe03)
        {
            self.0 = None;
        }
    }

    // Allows a single Unicode compose for the next key.
    pub(super) fn take_composed(&mut self, base: char) -> Option<char> {
        compose(base, self.0.take()?)
    }
}

// Translates the XKB symbols of dead keys into combining marks.
fn combining_accent(symbol: u32) -> Option<char> {
    const FIRST_DEAD_KEYSYM: u32 = 0xfe50;
    const ACCENTS: [char; 13] = [
        '\u{0300}', '\u{0301}', '\u{0302}', '\u{0303}', '\u{0304}', '\u{0306}', '\u{0307}',
        '\u{0308}', '\u{030A}', '\u{030B}', '\u{030C}', '\u{0327}', '\u{0328}',
    ];

    let index = symbol.checked_sub(FIRST_DEAD_KEYSYM)? as usize;
    ACCENTS.get(index).copied()
}

// Dead keys wait for confirmation from the key that produces text.
pub(in super::super) fn is_dead_key(symbol: u32) -> bool {
    combining_accent(symbol).is_some()
}
