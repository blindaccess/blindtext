//! Pure writer for `KeyboardMonitor.SetKeyGrabs` over a borrowed buffer.
//!
//! The caller sets the capacity of the full message and keeps the borrowed lists.

use infrastructure_dbus::{
    DataFields, DirectoryPath, ErrorCable, MethodSignature, OrderBytes, TypeUnique, Writer,
    WriterMessage, validate_name_bus,
};

const INTERFACE: &str = "org.freedesktop.a11y.KeyboardMonitor";
const FILE_PATH: &[u8] = b"/org/freedesktop/a11y/Manager";
const MEMBER: &str = "SetKeyGrabs";
const SIGNATURE: &[u8] = b"aua(uu)";
#[cfg(any(target_os = "linux", test))]
pub(crate) const BYTES_MESSAGE: usize = 4096;
#[cfg(target_os = "linux")]
pub(crate) const BYTES_WITH_CHORDS: usize = BYTES_MESSAGE + crate::chords::BYTES_CHORDS;

#[cfg(any(target_os = "linux", test))]
pub(crate) struct MeasurementShortcuts {
    pub(crate) bytes_required: usize,
    pub(crate) keystrokes_emitted: usize,
}

// Callers have already checked the maximum of 256 storage entries. The writer determines header,
// destination, modifiers and alignment; each (uu) occupies eight bytes.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn measure_set_key_grabs(
    destination: &str,
    shortcuts: Shortcuts<'_>,
) -> Result<MeasurementShortcuts, ErrorCable> {
    let mut name_prefix = [0_u8; BYTES_MESSAGE];
    let bytes_prefix = write_set_key_grabs(
        &mut name_prefix,
        OrderBytes::Small,
        1,
        destination,
        Shortcuts {
            keystrokes: &[],
            ..shortcuts
        },
    )?
    .len();
    let keystrokes = shortcuts.keystrokes;
    let keystrokes_emitted = shortcuts.masks.map_or(keystrokes.len(), |masks| {
        variants_with_locks(keystrokes, masks).count()
    });
    let bytes_required = keystrokes_emitted
        .checked_mul(8)
        .and_then(|pairs| bytes_prefix.checked_add(pairs))
        .ok_or(ErrorCable::MessageTooMuchLong { length: usize::MAX })?;
    Ok(MeasurementShortcuts {
        bytes_required,
        keystrokes_emitted,
    })
}

/// Explicit XKB lock masks supplied by the caller.
///
/// Zero means no bit was assigned; the adapter does not guess the numeric mask.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MasksLock {
    pub capital_letters: u32,
    pub numeric: u32,
}

/// Produces the four variants in order and removes duplicates only per input press.
///
/// Emits base, base with `NumLock`, base with `CapsLock`, and base with both. Repeated entries of
/// `keystrokes` are kept as they came. The keysym does not change: the caller must include in the
/// entry the alternative symbols it needs for `CapsLock` or `NumLock`.
pub fn variants_with_locks(
    keystrokes: &[(u32, u32)],
    masks: MasksLock,
) -> impl Iterator<Item = (u32, u32)> + '_ {
    keystrokes.iter().flat_map(move |&(symbol, base)| {
        let variants = [
            base,
            base | masks.numeric,
            base | masks.capital_letters,
            base | masks.numeric | masks.capital_letters,
        ];
        let mut item_index = 0;
        std::iter::from_fn(move || {
            while let Some(mask) = variants.get(item_index).copied() {
                let repeated_instance = variants
                    .iter()
                    .take(item_index)
                    .any(|previous| *previous == mask);
                item_index += 1;
                if !repeated_instance {
                    return Some((symbol, mask));
                }
            }
            None
        })
    })
}

/// The keys that the compositor has to give to the reader.
///
/// `modifiers` are keysyms; `keystrokes` are pairs `(keysym, xkb_mask)`. Both may be empty, and no
/// duplicate policy is imposed. Without `masks` the pairs go as they are; with them, each pair also
/// goes with its lock variants. The adapter does not know the bits of the compositor: the masks have
/// to come from this session. The keysym of a pair does not change, so the caller includes the
/// alternative symbols that `CapsLock` or `NumLock` need.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shortcuts<'a> {
    pub modifiers: &'a [u32],
    pub keystrokes: &'a [(u32, u32)],
    pub masks: Option<MasksLock>,
}

impl<'a> Shortcuts<'a> {
    /// The pairs as they are, without lock variants.
    #[must_use]
    pub const fn exact(modifiers: &'a [u32], keystrokes: &'a [(u32, u32)]) -> Self {
        Self {
            modifiers,
            keystrokes,
            masks: None,
        }
    }

    /// The pairs, each one also with the lock variants of these masks.
    #[must_use]
    pub const fn with_locks(
        modifiers: &'a [u32],
        keystrokes: &'a [(u32, u32)],
        masks: MasksLock,
    ) -> Self {
        Self {
            modifiers,
            keystrokes,
            masks: Some(masks),
        }
    }
}

/// Writes a complete `SetKeyGrabs` call.
///
/// # Errors
/// Returns an error if the destination is not a valid unique name, a wire validation fails, or the
/// caller's buffer does not fit the full message.
pub fn write_set_key_grabs<'a>(
    buffer_data: &'a mut [u8],
    order: OrderBytes,
    serial: u32,
    destination: &str,
    shortcuts: Shortcuts<'_>,
) -> Result<&'a [u8], ErrorCable> {
    let Shortcuts {
        modifiers,
        keystrokes,
        masks,
    } = shortcuts;
    let start = (order, serial);
    if let Some(masks) = masks {
        let keystrokes = variants_with_locks(keystrokes, masks);
        return write_set_key_grabs_from(buffer_data, start, destination, modifiers, keystrokes);
    }
    let keystrokes = keystrokes.iter().copied();
    write_set_key_grabs_from(buffer_data, start, destination, modifiers, keystrokes)
}

pub(crate) fn write_set_key_grabs_from<'a>(
    buffer_data: &'a mut [u8],
    (order, serial): (OrderBytes, u32),
    destination: &str,
    modifiers: &[u32],
    keystrokes: impl IntoIterator<Item = (u32, u32)>,
) -> Result<&'a [u8], ErrorCable> {
    // Validate before touching the buffer: validar_nombre_bus also accepts well-known names.
    if !destination.starts_with(':') {
        return Err(ErrorCable::NameBusInvalid);
    }
    validate_name_bus(destination.as_bytes())?;

    let file_path = DirectoryPath::new(FILE_PATH)?;
    let signature = MethodSignature::new(SIGNATURE)?;
    let data_fields =
        DataFields::call_method(Some(destination), file_path, INTERFACE, MEMBER, signature);
    let mut correspondence = WriterMessage::call_method(buffer_data, order, serial, &data_fields)?;
    write_modifiers(correspondence.message_body(), modifiers)?;
    write_keystrokes(correspondence.message_body(), keystrokes)?;
    correspondence.complete()
}

fn write_modifiers(message_body: &mut Writer<'_>, modifiers: &[u32]) -> Result<(), ErrorCable> {
    let listing = message_body.open_list(TypeUnique::new(b"u")?)?;
    for modifier in modifiers {
        message_body.write_u32(*modifier)?;
    }
    message_body.close_list(listing)
}

fn write_keystrokes(
    message_body: &mut Writer<'_>,
    keystrokes: impl IntoIterator<Item = (u32, u32)>,
) -> Result<(), ErrorCable> {
    let listing = message_body.open_list(TypeUnique::new(b"(uu)")?)?;
    for (keysym, mask) in keystrokes {
        message_body.open_structure()?;
        message_body.write_u32(keysym)?;
        message_body.write_u32(mask)?;
        message_body.close_structure();
    }
    message_body.close_list(listing)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;
    use infrastructure_dbus::{Amount, MessageText, TypeMessage};

    #[test]
    fn measurement_uses_actual_length_with_distinct_targets_and_modifiers() {
        let length = format!(":1.{}", "a".repeat(252));
        let entries = [(0xffc1, 0); 17]; // F4; the masks that follow are only of this fixture.
        for destination in [":1.42", length.as_str()] {
            for amount_modifiers in [0, 1, 2, 255, 256] {
                let modifiers = vec![0xffe1; amount_modifiers];
                for masks in [
                    None,
                    Some(MasksLock::default()),
                    Some(MasksLock {
                        capital_letters: 0x20,
                        numeric: 0x10,
                    }),
                ] {
                    let metric = measure_set_key_grabs(
                        destination,
                        Shortcuts {
                            modifiers: &modifiers,
                            keystrokes: &entries,
                            masks,
                        },
                    )
                    .unwrap();
                    let mut buffer_data = vec![0; metric.bytes_required];
                    let bytes = write_set_key_grabs(
                        &mut buffer_data,
                        OrderBytes::Small,
                        19,
                        destination,
                        Shortcuts {
                            modifiers: &modifiers,
                            keystrokes: &entries,
                            masks,
                        },
                    )
                    .unwrap();
                    assert_eq!(bytes.len(), metric.bytes_required);
                    assert_eq!(content_of_wire(bytes).1.len(), metric.keystrokes_emitted);
                }
            }
        }
    }

    #[test]
    fn four_variant_limits_include_target_and_modifiers() {
        let length = format!(":1.{}", "a".repeat(252));
        let masks = Some(MasksLock {
            capital_letters: 0x20,
            numeric: 0x10,
        });
        for (destination, modifiers, greatest, anticipated) in [
            (":1.42", vec![], 122, 4072),
            (length.as_str(), vec![], 115, 4096),
            (length.as_str(), vec![0xffe1], 114, 4072),
            (length.as_str(), vec![0xffe1; 256], 83, 4096),
        ] {
            let entries = vec![(0xffc1, 0); greatest + 1];
            let metric = measure_set_key_grabs(
                destination,
                Shortcuts {
                    modifiers: &modifiers,
                    keystrokes: &entries[..greatest],
                    masks,
                },
            )
            .unwrap();
            assert_eq!(metric.bytes_required, anticipated);
            assert_eq!(metric.keystrokes_emitted, greatest * 4);
            let measurement_exceeded = measure_set_key_grabs(
                destination,
                Shortcuts {
                    modifiers: &modifiers,
                    keystrokes: &entries,
                    masks,
                },
            )
            .unwrap();
            assert_eq!(measurement_exceeded.bytes_required, anticipated + 32);
            assert!(measurement_exceeded.bytes_required > BYTES_MESSAGE);
        }
    }

    #[test]
    fn f4_preserves_symbol_and_emits_all_four_explicit_variants() {
        let mut buffer_data = [0; 4096];
        let bytes = write_set_key_grabs(
            &mut buffer_data,
            OrderBytes::Small,
            19,
            ":1.42",
            Shortcuts::with_locks(
                &[],
                &[(0xffc1, 0)],
                MasksLock {
                    capital_letters: 0x20,
                    numeric: 0x10,
                },
            ),
        )
        .unwrap();
        assert_eq!(
            content_of_wire(bytes).1,
            [(0xffc1, 0), (0xffc1, 0x10), (0xffc1, 0x20), (0xffc1, 0x30)]
        );
    }

    fn value_type(signature: &'static [u8]) -> TypeUnique<'static> {
        TypeUnique::new(signature).unwrap()
    }

    fn content_of_wire(bytes: &[u8]) -> (Vec<u32>, Vec<(u32, u32)>) {
        let correspondence = MessageText::decode_message(bytes).unwrap();
        let mut message_body = correspondence.message_body();
        let Amount::List(modifiers) = message_body.fetch_value(value_type(b"au")).unwrap() else {
            panic!("se esperaba lista de modificadores");
        };
        let mut values_modifiers = Vec::new();
        for input_value in modifiers {
            let Ok(Amount::U32(input_value)) = input_value else {
                panic!("se esperaba modificador u32");
            };
            values_modifiers.push(input_value);
        }
        let Amount::List(keystrokes) = message_body.fetch_value(value_type(b"a(uu)")).unwrap()
        else {
            panic!("se esperaba lista de pulsaciones");
        };
        let mut outcome = Vec::new();
        for input_entry in keystrokes {
            let Ok(Amount::Structure(mut data_fields)) = input_entry else {
                panic!("se esperaba estructura de dos números");
            };
            let Some(Ok(Amount::U32(symbol))) = data_fields.next() else {
                panic!("se esperaba keysym");
            };
            let Some(Ok(Amount::U32(mask))) = data_fields.next() else {
                panic!("se esperaba máscara");
            };
            assert!(data_fields.next().is_none());
            outcome.push((symbol, mask));
        }
        assert_eq!(message_body.remaining(), 0);
        (values_modifiers, outcome)
    }

    fn verify_top_line(bytes: &[u8], order: OrderBytes) {
        let correspondence = MessageText::decode_message(bytes).unwrap();
        let masthead = correspondence.masthead();
        assert_eq!(masthead.fixed.order, order);
        assert_eq!(masthead.fixed.value_type, TypeMessage::CallMethod);
        assert_eq!(masthead.fixed.serial, 19);
        assert_eq!(masthead.data_fields.destination.unwrap().bytes(), b":1.42");
        assert_eq!(masthead.data_fields.file_path.unwrap().bytes(), FILE_PATH);
        assert_eq!(
            masthead.data_fields.interface.unwrap().bytes(),
            INTERFACE.as_bytes()
        );
        assert_eq!(
            masthead.data_fields.member.unwrap().bytes(),
            MEMBER.as_bytes()
        );
        assert_eq!(masthead.data_fields.signature_body().bytes(), SIGNATURE);
    }

    #[test]
    fn wire_variants_preserve_order_and_decode_both_endiannesses() {
        let masks = MasksLock {
            capital_letters: 0x20,
            numeric: 0x10,
        };
        let input_entry = [(97, 0x01)];
        let anticipated = [(97, 0x01), (97, 0x11), (97, 0x21), (97, 0x31)];
        for order in [OrderBytes::Small, OrderBytes::Large] {
            let mut buffer_data = [0_u8; 2048];
            let bytes = write_set_key_grabs(
                &mut buffer_data,
                order,
                19,
                ":1.42",
                Shortcuts::with_locks(&[], &input_entry, masks),
            )
            .unwrap();
            verify_top_line(bytes, order);
            assert_eq!(content_of_wire(bytes), (Vec::new(), anticipated.to_vec()));
        }
    }

    #[test]
    fn zero_base_mask_and_high_bits_deduplicate_local_variants_only() {
        let base_includes_masks = [(97, 0x30)];
        assert_eq!(
            variants_with_locks(
                &base_includes_masks,
                MasksLock {
                    capital_letters: 0x20,
                    numeric: 0x10,
                }
            )
            .collect::<Vec<_>>(),
            vec![(97, 0x30)]
        );

        let base = [(97, 0x02)];
        assert_eq!(
            variants_with_locks(&base, MasksLock::default()).collect::<Vec<_>>(),
            vec![(97, 0x02)]
        );
        assert_eq!(
            variants_with_locks(
                &base,
                MasksLock {
                    capital_letters: 0x80,
                    numeric: 0x80,
                }
            )
            .collect::<Vec<_>>(),
            vec![(97, 0x02), (97, 0x82)]
        );

        assert_eq!(
            variants_with_locks(
                &base,
                MasksLock {
                    capital_letters: 0x4000_0000,
                    numeric: 0x8000_0000,
                }
            )
            .collect::<Vec<_>>(),
            vec![
                (97, 0x02),
                (97, 0x8000_0002),
                (97, 0x4000_0002),
                (97, 0xC000_0002),
            ]
        );
    }

    #[test]
    fn preserves_order_and_duplicates_across_entries() {
        let entries = [(97, 1), (98, 2), (97, 1)];
        let variants = variants_with_locks(&entries, MasksLock::default());
        assert_eq!(variants.collect::<Vec<_>>(), entries.to_vec());
    }

    #[test]
    fn invalid_destination_fails_before_writing() {
        let mut buffer_data = [0xa5; 512];
        assert!(matches!(
            write_set_key_grabs(
                &mut buffer_data,
                OrderBytes::Small,
                1,
                "org.example.Servicio",
                Shortcuts::with_locks(&[], &[(97, 0)], MasksLock::default())
            ),
            Err(ErrorCable::NameBusInvalid)
        ));
        assert!(buffer_data.iter().all(|byte| *byte == 0xa5));

        let mut buffer_original = [0xa5; 512];
        assert!(matches!(
            write_set_key_grabs(
                &mut buffer_original,
                OrderBytes::Small,
                1,
                "org.example.Servicio",
                Shortcuts::exact(&[], &[(97, 0)])
            ),
            Err(ErrorCable::NameBusInvalid)
        ));
        assert!(buffer_original.iter().all(|byte| *byte == 0xa5));
    }

    #[test]
    fn insufficient_variant_buffer_is_an_error() {
        let masks = MasksLock {
            capital_letters: 0x20,
            numeric: 0x10,
        };
        for order in [OrderBytes::Small, OrderBytes::Large] {
            let mut complete_item = [0_u8; 2048];
            let bytes = write_set_key_grabs(
                &mut complete_item,
                order,
                1,
                ":1.42",
                Shortcuts::with_locks(&[], &[(97, 0)], masks),
            )
            .unwrap();
            let length_expanded = bytes.len();

            let mut exact = [0_u8; 2048];
            let bytes_exact = write_set_key_grabs(
                &mut exact[..length_expanded],
                order,
                1,
                ":1.42",
                Shortcuts::with_locks(&[], &[(97, 0)], masks),
            )
            .unwrap();
            assert_eq!(bytes_exact.len(), length_expanded);

            let mut short_value = [0_u8; 2048];
            assert!(matches!(
                write_set_key_grabs(
                    &mut short_value[..length_expanded - 1],
                    order,
                    1,
                    ":1.42",
                    Shortcuts::with_locks(&[], &[(97, 0)], masks)
                ),
                Err(ErrorCable::BufferInsufficient { .. })
            ));
        }
    }

    #[test]
    fn existing_api_preserves_payload_without_expanding() {
        let keystrokes = [(97, 1), (97, 1)];
        let mut buffer_data = [0_u8; 1024];
        let bytes = write_set_key_grabs(
            &mut buffer_data,
            OrderBytes::Small,
            19,
            ":1.42",
            Shortcuts::exact(&[], &keystrokes),
        )
        .unwrap();
        assert_eq!(content_of_wire(bytes), (Vec::new(), keystrokes.to_vec()));
    }

    #[test]
    fn api_serializes_lists_and_boundary_values_in_both_endians() {
        for order in [OrderBytes::Small, OrderBytes::Large] {
            let modifiers = [0xFFE1, u32::MAX];
            let keystrokes = [(0x0061, 0x0004), (u32::MAX, 0x8000_0001)];
            let mut buffer_data = [0_u8; 2048];
            let bytes = write_set_key_grabs(
                &mut buffer_data,
                order,
                19,
                ":1.42",
                Shortcuts::exact(&modifiers, &keystrokes),
            )
            .unwrap();
            verify_top_line(bytes, order);
            assert_eq!(
                content_of_wire(bytes),
                (modifiers.to_vec(), keystrokes.to_vec())
            );
        }
    }

    #[test]
    fn existing_api_handles_empty_lists_and_small_buffers() {
        for order in [OrderBytes::Small, OrderBytes::Large] {
            let mut buffer_data = [0_u8; 512];
            let bytes = write_set_key_grabs(
                &mut buffer_data,
                order,
                1,
                ":1.42",
                Shortcuts::exact(&[], &[]),
            )
            .unwrap();
            let sequence_length = bytes.len();
            assert_eq!(content_of_wire(bytes), (Vec::new(), Vec::new()));
            for buffer_capacity in 0..sequence_length {
                let mut partial = [0_u8; 512];
                assert!(matches!(
                    write_set_key_grabs(
                        &mut partial[..buffer_capacity],
                        order,
                        1,
                        ":1.42",
                        Shortcuts::exact(&[], &[])
                    ),
                    Err(ErrorCable::BufferInsufficient { .. })
                ));
            }
        }
    }
}
