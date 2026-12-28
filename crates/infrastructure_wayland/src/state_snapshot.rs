//! Preallocated copy of the current grab configuration.

use crate::chords::chords;
use crate::shortcuts::{
    MasksLock, variants_with_locks, write_set_key_grabs, write_set_key_grabs_from,
    write_set_key_grabs_with_locks,
};
use infrastructure_dbus::{ErrorCable, OrderBytes};
use thiserror::Error;

// Storage capacity of each list, not a guarantee that the expanded message fits.
const MAXIMUM_ENTRIES: usize = 256;

#[derive(Debug)]
pub(crate) struct SnapshotShortcuts {
    modifiers: [u32; MAXIMUM_ENTRIES],
    keystrokes: [(u32, u32); MAXIMUM_ENTRIES],
    amount_modifiers: usize,
    amount_keystrokes: usize,
    masks: Option<MasksLock>,
    explicit_chords: bool,
}

#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum ErrorCapacityShortcuts {
    #[error(
        "atajos.mensaje_excedido: requiere {bytes_required} bytes, disponibles {bytes_available}, pulsaciones emitidas {keystrokes_emitted}, destino de {bytes_destination} bytes"
    )]
    MessageExceeded {
        bytes_required: usize,
        bytes_available: usize,
        keystrokes_emitted: usize,
        bytes_destination: usize,
    },
    #[error(
        "atajos.capacidad: modificadores={amount_modifiers}, pulsaciones={amount_keystrokes}, máximo={greatest}"
    )]
    CapacityExceeded {
        amount_modifiers: usize,
        amount_keystrokes: usize,
        greatest: usize,
    },
}

impl Default for SnapshotShortcuts {
    fn default() -> Self {
        Self {
            modifiers: [0; MAXIMUM_ENTRIES],
            keystrokes: [(0, 0); MAXIMUM_ENTRIES],
            amount_modifiers: 0,
            amount_keystrokes: 0,
            masks: None,
            explicit_chords: false,
        }
    }
}

impl SnapshotShortcuts {
    /// Replaces the full snapshot if both lists fit in their arrays.
    ///
    /// # Errors
    /// Fails without changing the snapshot if either list exceeds 256 entries.
    pub(crate) fn copy_from(
        &mut self,
        modifiers: &[u32],
        keystrokes: &[(u32, u32)],
        masks: Option<MasksLock>,
    ) -> Result<(), ErrorCapacityShortcuts> {
        if modifiers.len() > MAXIMUM_ENTRIES || keystrokes.len() > MAXIMUM_ENTRIES {
            return Err(ErrorCapacityShortcuts::CapacityExceeded {
                amount_modifiers: modifiers.len(),
                amount_keystrokes: keystrokes.len(),
                greatest: MAXIMUM_ENTRIES,
            });
        }

        self.modifiers.fill(0);
        for (destination, origin_state) in self.modifiers.iter_mut().zip(modifiers) {
            *destination = *origin_state;
        }
        self.keystrokes.fill((0, 0));
        for (destination, origin_state) in self.keystrokes.iter_mut().zip(keystrokes) {
            *destination = *origin_state;
        }
        self.amount_modifiers = modifiers.len();
        self.amount_keystrokes = keystrokes.len();
        self.masks = masks;
        Ok(())
    }

    /// Adds the chords of the reader keys to the message.
    pub(crate) const fn set_explicit_chords(&mut self, needed: bool) {
        self.explicit_chords = needed;
    }

    #[must_use]
    pub(crate) fn modifiers(&self) -> &[u32] {
        &self.modifiers[..self.amount_modifiers]
    }

    #[must_use]
    pub(crate) fn keystrokes(&self) -> &[(u32, u32)] {
        &self.keystrokes[..self.amount_keystrokes]
    }

    #[must_use]
    pub(crate) const fn masks(&self) -> Option<MasksLock> {
        self.masks
    }

    /// Serializes the configuration with the monitor's D-Bus little-endian.
    ///
    /// # Errors
    /// Propagates the validation or capacity errors of the grab writer.
    pub(crate) fn author(
        &self,
        buffer_data: &mut [u8],
        serial: u32,
        destination: &str,
    ) -> Result<usize, ErrorCable> {
        let bytes = match self.masks() {
            Some(masks) if self.explicit_chords => write_set_key_grabs_from(
                buffer_data,
                OrderBytes::Small,
                serial,
                destination,
                self.modifiers(),
                variants_with_locks(self.keystrokes(), masks).chain(chords(self.modifiers())),
            )?,
            Some(masks) => write_set_key_grabs_with_locks(
                buffer_data,
                OrderBytes::Small,
                serial,
                destination,
                self.modifiers(),
                self.keystrokes(),
                masks,
            )?,
            None if self.explicit_chords => write_set_key_grabs_from(
                buffer_data,
                OrderBytes::Small,
                serial,
                destination,
                self.modifiers(),
                self.keystrokes()
                    .iter()
                    .copied()
                    .chain(chords(self.modifiers())),
            )?,
            None => write_set_key_grabs(
                buffer_data,
                OrderBytes::Small,
                serial,
                destination,
                self.modifiers(),
                self.keystrokes(),
            )?,
        };
        Ok(bytes.len())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;
    use infrastructure_dbus::{Amount, MessageText, TypeUnique};

    fn value_type(signature: &'static [u8]) -> TypeUnique<'static> {
        TypeUnique::new_item(signature).unwrap()
    }

    fn contents_value(bytes: &[u8]) -> (Vec<u32>, Vec<(u32, u32)>) {
        let correspondence = MessageText::decode_message(bytes).unwrap();
        let masthead = correspondence.masthead();
        assert_eq!(masthead.fixed.order, OrderBytes::Small);
        assert_eq!(masthead.fixed.serial, 17);
        assert_eq!(masthead.data_fields.destination.unwrap().bytes(), b":1.42");
        assert_eq!(masthead.data_fields.signature_body().bytes(), b"aua(uu)");

        let mut message_body = correspondence.message_body();
        let Amount::List(modifiers) = message_body.fetch_value(value_type(b"au")).unwrap() else {
            panic!("se esperaba lista de modificadores");
        };
        let mut output_modifiers = Vec::new();
        for input_entry in modifiers {
            let Ok(Amount::U32(input_value)) = input_entry else {
                panic!("se esperaba valor u32");
            };
            output_modifiers.push(input_value);
        }
        let Amount::List(keystrokes) = message_body.fetch_value(value_type(b"a(uu)")).unwrap()
        else {
            panic!("se esperaba lista de pulsaciones");
        };
        let mut output_keystrokes = Vec::new();
        for input_entry in keystrokes {
            let Ok(Amount::Structure(mut data_fields)) = input_entry else {
                panic!("se esperaba estructura de pulsación");
            };
            let Some(Ok(Amount::U32(symbol))) = data_fields.next() else {
                panic!("se esperaba keysym");
            };
            let Some(Ok(Amount::U32(mask))) = data_fields.next() else {
                panic!("se esperaba máscara");
            };
            assert!(data_fields.next().is_none());
            output_keystrokes.push((symbol, mask));
        }
        assert_eq!(message_body.remaining(), 0);
        (output_modifiers, output_keystrokes)
    }

    #[test]
    fn copy_owns_data_and_replaces_shorter_lists_without_leftovers() {
        let masks = MasksLock {
            capital_letters: 0x20,
            numeric: 0x10,
        };
        let mut state_snapshot = SnapshotShortcuts::default();
        let mut modifiers = [0xFFE1, 0xFFE2];
        let mut keystrokes = [(97, 1), (98, 2), (99, 3)];

        state_snapshot
            .copy_from(&modifiers, &keystrokes, Some(masks))
            .unwrap();
        modifiers.fill(0);
        keystrokes.fill((0, 0));
        assert_eq!(state_snapshot.modifiers(), &[0xFFE1, 0xFFE2]);
        assert_eq!(state_snapshot.keystrokes(), &[(97, 1), (98, 2), (99, 3)]);
        assert_eq!(state_snapshot.masks(), Some(masks));

        state_snapshot
            .copy_from(&[0xFFE3], &[(65, 4)], None)
            .unwrap();
        assert_eq!(state_snapshot.modifiers(), &[0xFFE3]);
        assert_eq!(state_snapshot.keystrokes(), &[(65, 4)]);
        assert_eq!(state_snapshot.masks(), None);
    }

    #[test]
    fn each_oversized_list_is_rejected_without_mutating_snapshot() {
        let masks = MasksLock {
            capital_letters: 0x40,
            numeric: 0x08,
        };
        let mut state_snapshot = SnapshotShortcuts::default();
        state_snapshot
            .copy_from(&[1, 2], &[(97, 3)], Some(masks))
            .unwrap();
        let modifiers_guardados = state_snapshot.modifiers().to_vec();
        let keystrokes_saved = state_snapshot.keystrokes().to_vec();

        let too_many_modifiers = [7_u32; MAXIMUM_ENTRIES + 1];
        assert_eq!(
            state_snapshot.copy_from(&too_many_modifiers, &[(98, 4)], None),
            Err(ErrorCapacityShortcuts::CapacityExceeded {
                amount_modifiers: MAXIMUM_ENTRIES + 1,
                amount_keystrokes: 1,
                greatest: MAXIMUM_ENTRIES,
            })
        );
        assert_eq!(state_snapshot.modifiers(), modifiers_guardados);
        assert_eq!(state_snapshot.keystrokes(), keystrokes_saved);
        assert_eq!(state_snapshot.masks(), Some(masks));

        let too_many_keystrokes = [(65_u32, 5_u32); MAXIMUM_ENTRIES + 1];
        assert_eq!(
            state_snapshot.copy_from(&[9], &too_many_keystrokes, None),
            Err(ErrorCapacityShortcuts::CapacityExceeded {
                amount_modifiers: 1,
                amount_keystrokes: MAXIMUM_ENTRIES + 1,
                greatest: MAXIMUM_ENTRIES,
            })
        );
        assert_eq!(state_snapshot.modifiers(), modifiers_guardados);
        assert_eq!(state_snapshot.keystrokes(), keystrokes_saved);
        assert_eq!(state_snapshot.masks(), Some(masks));
    }

    #[test]
    fn write_without_masks_decodes_copied_content() {
        let mut state_snapshot = SnapshotShortcuts::default();
        state_snapshot
            .copy_from(&[0xFFE1], &[(97, 0), (65, 1)], None)
            .unwrap();
        let mut buffer_data = [0_u8; 2048];
        let length = state_snapshot
            .author(&mut buffer_data, 17, ":1.42")
            .unwrap();
        assert_eq!(
            contents_value(&buffer_data[..length]),
            (vec![0xFFE1], vec![(97, 0), (65, 1)])
        );
    }

    #[test]
    fn masked_write_decodes_variants() {
        let masks = MasksLock {
            capital_letters: 0x20,
            numeric: 0x10,
        };
        let mut state_snapshot = SnapshotShortcuts::default();
        state_snapshot
            .copy_from(&[], &[(97, 0), (65, 0)], Some(masks))
            .unwrap();
        let mut buffer_data = [0_u8; 2048];
        let length = state_snapshot
            .author(&mut buffer_data, 17, ":1.42")
            .unwrap();
        assert_eq!(
            contents_value(&buffer_data[..length]),
            (
                Vec::new(),
                vec![
                    (97, 0),
                    (97, 0x10),
                    (97, 0x20),
                    (97, 0x30),
                    (65, 0),
                    (65, 0x10),
                    (65, 0x20),
                    (65, 0x30),
                ]
            )
        );
    }
}
