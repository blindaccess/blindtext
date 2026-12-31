//! Data and checks shared by the two cut probes.

use crate::keyboard_common as common;
use domain::{KeyEvent, PolicyCutoffKeyboard};

/// An event of the injector: symbol, unichar, release and slot of its code.
#[derive(Clone, Copy)]
pub struct EventCutoff {
    symbol: u32,
    unichar: u32,
    released: bool,
    slot: usize,
}

const fn event(symbol: u32, unichar: u32, released: bool, slot: usize) -> EventCutoff {
    EventCutoff {
        symbol,
        unichar,
        released,
        slot,
    }
}

/// Protocol shared with the injector.
pub const EVENTS_CUTOFF: [EventCutoff; 8] = [
    event(97, 97, false, 0),
    event(97, 97, true, 0),
    event(0xFFE3, 0, false, 1),
    event(0xFFE3, 0, true, 1),
    event(0xFFE4, 0, false, 2),
    event(0xFFE4, 0, true, 2),
    event(98, 98, false, 3),
    event(98, 98, true, 3),
];

/// The codes of the four keys, learned from their presses.
pub type Codes = [u16; 4];

impl EventCutoff {
    /// Whether this event must cut the speech.
    pub fn must_cut(self, policy: PolicyCutoffKeyboard) -> bool {
        let any = policy == PolicyCutoffKeyboard::AnyKeystroke;
        !self.released && (any || matches!(self.symbol, 0xFFE3 | 0xFFE4))
    }

    /// The event received is this one, and a release has the code of its press.
    pub fn validate(self, received: KeyEvent, codes: &mut Codes) -> Result<(), std::io::Error> {
        let is_same = received.released_resource == self.released
            && received.symbol == self.symbol
            && received.unichar == self.unichar;
        common::require(is_same, "teclado.evento_raw_no_coincide")?;
        common::require(received.source_code != 0, "teclado.codigo_cero")?;
        if !self.released {
            codes[self.slot] = received.source_code;
        }
        common::require(
            codes[self.slot] == received.source_code,
            "teclado.codigo_press_release_no_coincide",
        )
    }
}

/// A cut that had to happen worked, and one that had not was not even tried.
pub fn require_cut<E>(
    must_cut: bool,
    outcome: Option<&Result<(), E>>,
) -> Result<(), std::io::Error> {
    let is_expected = match outcome {
        Some(outcome) => must_cut && outcome.is_ok(),
        None => !must_cut,
    };
    common::require(is_expected, "teclado.resultado_corte_inesperado")
}
