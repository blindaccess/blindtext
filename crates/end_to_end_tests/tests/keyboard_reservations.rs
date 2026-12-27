//! measures the decoding of an already built keyboard signal.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)] // la construcción inválida debe fallar antes de medir.

use ffi_linux::{AllocatorCounter, count_reservations};
use infrastructure_dbus::{
    DataFields, DirectoryPath, MessageText, MethodSignature, OrderBytes, StringValue, WriterMessage,
};
use infrastructure_wayland::keyboard::{
    EventKeyboard, INTERFACE_MONITOR_KEYBOARD, MEMBER_EVENT_KEYBOARD, PATH_MONITOR_KEYBOARD,
    SIGNATURE_EVENT_KEYBOARD, decode_message,
};
use std::hint::black_box;

#[global_allocator]
static ALLOCATOR: AllocatorCounter = AllocatorCounter;

const OWNER: &str = ":1.42";
const EVENT_EXPECTED: EventKeyboard = EventKeyboard {
    released_resource: false,
    current_status: 0x1234,
    symbol: 0x41,
    unichar: 65,
    source_code: 30,
};

#[test]
fn keyevent_decoding_does_not_allocate_memory() {
    let mut bytes = [0_u8; 512];
    let data_fields = DataFields {
        sender: Some(StringValue::of_text(OWNER)),
        ..DataFields::event_signal(
            DirectoryPath::new_instance(PATH_MONITOR_KEYBOARD.as_bytes()).unwrap(),
            INTERFACE_MONITOR_KEYBOARD,
            MEMBER_EVENT_KEYBOARD,
            MethodSignature::new_instance(SIGNATURE_EVENT_KEYBOARD).unwrap(),
        )
    };
    let mut output_result =
        WriterMessage::event_signal(&mut bytes, OrderBytes::Small, 1, &data_fields).unwrap();
    output_result
        .message_body()
        .write_boolean(EVENT_EXPECTED.released_resource)
        .unwrap();
    output_result
        .message_body()
        .write_u32(EVENT_EXPECTED.current_status)
        .unwrap();
    output_result
        .message_body()
        .write_u32(EVENT_EXPECTED.symbol)
        .unwrap();
    output_result
        .message_body()
        .write_u32(EVENT_EXPECTED.unichar)
        .unwrap();
    output_result
        .message_body()
        .write_u16(EVENT_EXPECTED.source_code)
        .unwrap();
    let bytes = output_result.complete().unwrap();

    let (_, control) = count_reservations(|| black_box(vec![0_u8; 4096]));
    assert!(control > 0);
    let (correct, reservations) = count_reservations(|| {
        let mut correct = true;
        for _ in 0..16 {
            let input_event = MessageText::decode_message(black_box(bytes))
                .ok()
                .and_then(|correspondence| decode_message(&correspondence, OWNER).ok().flatten());
            correct &= input_event == Some(EVENT_EXPECTED);
            black_box(input_event);
        }
        correct
    });
    assert!(
        correct,
        "el KeyEvent decodificado difiere del evento preparado"
    );
    assert_eq!(
        reservations, 0,
        "la decodificación de KeyEvent reservó memoria"
    );
}

#[test]
fn shortcut_variants_and_writes_do_not_reserve_on_caller_thread() {
    use infrastructure_dbus::{Amount, TypeUnique};
    use infrastructure_wayland::shortcuts::{
        MasksLock, variants_with_locks, write_set_key_grabs_with_locks,
    };

    // explicit test masks, without assuming the real mapping of the compositor.
    let masks = MasksLock {
        numeric: 0x8000_0000,
        capital_letters: 0x4000_0000,
    };
    // the first entry already contains the numeric lock: it deduplicates only its variants.
    let keystrokes = [(97, 0x8000_0001), (98, 2)];
    let modifiers = [0xFFE3_u32];
    let anticipated = [
        (97, 0x8000_0001),
        (97, 0xC000_0001),
        (98, 2),
        (98, 0x8000_0002),
        (98, 0x4000_0002),
        (98, 0xC000_0002),
    ];
    let (_, control) = count_reservations(|| black_box(vec![0_u8; 4096]));
    assert!(control > 0);

    for order in [OrderBytes::Small, OrderBytes::Large] {
        // Capacity prepared before the counter starts.
        let mut buffer_data = [0_u8; 2048];
        let ((outcome, iterator_correct), reservations) = count_reservations(|| {
            let iterator_correct = variants_with_locks(black_box(&keystrokes), masks)
                .eq(black_box(&anticipated).iter().copied());
            let outcome = write_set_key_grabs_with_locks(
                &mut buffer_data,
                order,
                19,
                OWNER,
                black_box(&modifiers),
                black_box(&keystrokes),
                masks,
            )
            .map(<[u8]>::len);
            (outcome, iterator_correct)
        });
        assert!(iterator_correct);
        assert_eq!(
            reservations, 0,
            "las variantes o el escritor reservaron memoria"
        );
        let sequence_length = outcome.unwrap();

        // The content is checked outside the measured zone.
        let correspondence = MessageText::decode_message(&buffer_data[..sequence_length]).unwrap();
        let masthead = correspondence.masthead();
        assert_eq!(masthead.fixed.order, order);
        assert_eq!(masthead.data_fields.signature_body().bytes(), b"aua(uu)");
        let mut message_body = correspondence.message_body();
        let Amount::List(mut listing) = message_body
            .fetch_value(TypeUnique::new_item(b"au").unwrap())
            .unwrap()
        else {
            panic!("teclado.test_modificadores_no_lista");
        };
        assert!(matches!(listing.next(), Some(Ok(Amount::U32(0xFFE3)))));
        assert!(listing.next().is_none());
        let Amount::List(mut listing) = message_body
            .fetch_value(TypeUnique::new_item(b"a(uu)").unwrap())
            .unwrap()
        else {
            panic!("teclado.test_pulsaciones_no_lista");
        };
        for (symbol, mask) in anticipated {
            let Some(Ok(Amount::Structure(mut data_fields))) = listing.next() else {
                panic!("teclado.test_variante_ausente");
            };
            assert!(
                matches!(data_fields.next(), Some(Ok(Amount::U32(input_value))) if input_value == symbol)
            );
            assert!(
                matches!(data_fields.next(), Some(Ok(Amount::U32(input_value))) if input_value == mask)
            );
            assert!(data_fields.next().is_none());
        }
        assert!(listing.next().is_none());
        assert_eq!(message_body.remaining(), 0);
    }
}

#[test]
fn virtual_modifiers_preserve_events_without_reserving_measured_paths() {
    use infrastructure_wayland::modifiers::{AssignmentModifier, ModifiersVirtual};
    let assignments = [
        AssignmentModifier {
            symbol: 0xff63,
            mask: 1,
        },
        AssignmentModifier {
            symbol: 0xff9e,
            mask: 1,
        },
        AssignmentModifier {
            symbol: 0xffe5,
            mask: 0x8000_0000,
        },
    ];
    let input_event = |released_resource, symbol, source_code| EventKeyboard {
        released_resource,
        current_status: 0x1234_5678,
        symbol,
        unichar: u32::MAX,
        source_code,
    };
    let events = [
        input_event(false, 0xff63, 10),
        input_event(false, 99, 10),
        input_event(false, 0xff9e, 11),
        input_event(true, 0, 10),
        input_event(false, 0xffe5, 12),
        input_event(true, 0, 11),
        input_event(false, 97, 50),
        input_event(true, 0, 12),
    ];
    let expected_values = [1, 1, 1, 1, 0x8000_0001, 0x8000_0000, 0x8000_0000, 0];
    let (_, control) = count_reservations(|| black_box(vec![0_u8; 4096]));
    assert!(control > 0);
    let (correct, reservations) = count_reservations(|| {
        let Ok(mut virtual_devices) = ModifiersVirtual::new_item(black_box(&assignments)) else {
            return false;
        };
        let mut correct = true;
        for (input_event, anticipated) in black_box(events).into_iter().zip(expected_values) {
            correct &= virtual_devices
                .execute_processing(input_event)
                .is_ok_and(|output_result| {
                    output_result.input_event == input_event
                        && output_result.modifiers_virtual == anticipated
                        && input_event.lock_numeric_active(std::num::NonZeroU32::new(0x8000_0000))
                            == Some(false)
                        && input_event.lock_numeric_active(None).is_none()
                });
        }
        virtual_devices.restart_service();
        correct && virtual_devices.current_items() == 0
    });
    assert!(
        correct,
        "el seguimiento cambió el evento o perdió el estado virtual"
    );
    assert_eq!(
        reservations, 0,
        "el seguimiento virtual reservó memoria en el hilo llamador"
    );
}

#[test]
fn reader_profiles_prepare_aliases_and_process_without_reserving() {
    use infrastructure_wayland::modifiers::{ProfileKeyboard, prepare_modifiers_reader};
    let (_, control) = count_reservations(|| black_box(vec![0_u8; 4096]));
    assert!(control > 0);
    for (user_profile, base) in [
        (ProfileKeyboard::Desktop, 0xff63),
        (ProfileKeyboard::Laptop, 0xffe5),
    ] {
        let events = [
            (base, 10, false, 1),
            (0xff9e, 11, false, 1),
            (0, 10, true, 1),
            (0, 11, true, 0),
        ];
        let (correct, reservations) = count_reservations(|| {
            let Ok(mut prepared_item) =
                prepare_modifiers_reader(black_box(user_profile), true, &[])
            else {
                return false;
            };
            let mut correct = prepared_item.symbols_captured() == [base, 0xff9e];
            for (symbol, source_code, released_resource, mask) in black_box(events) {
                let input_event = EventKeyboard {
                    symbol,
                    source_code,
                    released_resource,
                    ..EVENT_EXPECTED
                };
                correct &=
                    prepared_item
                        .execute_processing(input_event)
                        .is_ok_and(|delivered_value| {
                            delivered_value.input_event == input_event
                                && delivered_value.modifiers_virtual == mask
                        });
            }
            prepared_item.restart_service();
            correct && prepared_item.current_items() == 0
        });
        assert!(correct, "el perfil alteró símbolos, eventos o aliases");
        assert_eq!(
            reservations, 0,
            "preparar/procesar el perfil reservó memoria Rust"
        );
    }
}

#[test]
fn per_mode_table_is_prepared_and_resolved_without_allocation() {
    use domain::{OperatingMode, ReaderCommand};
    use infrastructure_wayland::{
        modifiers::EventWithModifiers,
        shortcut_table::{AssociationShortcut, TableShortcuts},
    };
    let associations = [AssociationShortcut {
        operation_mode: OperatingMode::Focus,
        symbol: 97,
        modifiers_virtual: 1,
        state_xkb: 4,
        reader_command: ReaderCommand::GoToTheCharacterNext,
    }];
    let input_event = EventWithModifiers {
        input_event: EventKeyboard {
            released_resource: false,
            current_status: 4,
            symbol: 97,
            unichar: 97,
            source_code: 30,
        },
        modifiers_virtual: 1,
    };
    let (_, control) = count_reservations(|| black_box(vec![0_u8; 4096]));
    assert!(control > 0);
    let (outcome, reservations) = count_reservations(|| {
        TableShortcuts::new_instance(black_box(&associations))
            .unwrap()
            .resolve_value(OperatingMode::Focus, black_box(input_event))
    });
    assert_eq!(outcome, Some(ReaderCommand::GoToTheCharacterNext));
    assert_eq!(reservations, 0);
}

#[test]
#[allow(clippy::too_many_lines)]
fn consumer_changes_mode_with_held_modifier_without_reservations() {
    use domain::{OperatingMode, ReaderCommand};
    use infrastructure_wayland::{
        modifiers::{ProfileKeyboard, prepare_modifiers_reader},
        shortcut_processor::ProcessorShortcuts,
        shortcut_table::{AssociationShortcut, TableShortcuts},
    };
    let associations = [
        AssociationShortcut {
            operation_mode: OperatingMode::Focus,
            symbol: 97,
            modifiers_virtual: 1,
            state_xkb: 4,
            reader_command: ReaderCommand::GoToTheCharacterNext,
        },
        AssociationShortcut {
            operation_mode: OperatingMode::Navigation,
            symbol: 97,
            modifiers_virtual: 1,
            state_xkb: 4,
            reader_command: ReaderCommand::GoTOTheWordNext,
        },
    ];
    let insert = EventKeyboard {
        released_resource: false,
        current_status: 0,
        symbol: 0xff63,
        unichar: 0,
        source_code: 118,
    };
    let letter = EventKeyboard {
        released_resource: false,
        current_status: 4,
        symbol: 97,
        unichar: 97,
        source_code: 30,
    };
    let (_, control) = count_reservations(|| black_box(vec![0_u8; 4096]));
    assert!(control > 0);
    let (correct, reservations) = count_reservations(|| {
        let user_profile = prepare_modifiers_reader(ProfileKeyboard::Desktop, false, &[]).unwrap();
        let mut processor = ProcessorShortcuts::new_item(
            TableShortcuts::new_instance(black_box(&associations)).unwrap(),
            user_profile,
            OperatingMode::Focus,
        );
        let mut correct = processor.symbols_captured() == [0xff63];
        correct &= processor
            .execute_processing(black_box(insert))
            .unwrap()
            .reader_command
            .is_none();
        for (operation_mode, reader_command) in [
            (
                OperatingMode::Focus,
                Some(ReaderCommand::GoToTheCharacterNext),
            ),
            (
                OperatingMode::Navigation,
                Some(ReaderCommand::GoTOTheWordNext),
            ),
            (OperatingMode::Sleeping, None),
            (
                OperatingMode::Focus,
                Some(ReaderCommand::GoToTheCharacterNext),
            ),
        ] {
            processor.change_mode(black_box(operation_mode));
            let solved_state = processor.execute_processing(black_box(letter)).unwrap();
            correct &= solved_state.input_event.input_event == letter
                && solved_state.input_event.modifiers_virtual == 1
                && solved_state.operation_mode == operation_mode
                && solved_state.reader_command == reader_command;
            let freed = processor
                .execute_processing(black_box(EventKeyboard {
                    released_resource: true,
                    ..letter
                }))
                .unwrap();
            correct &= freed.reader_command.is_none() && freed.input_event.modifiers_virtual == 1;
        }
        let freed = processor
            .execute_processing(black_box(EventKeyboard {
                released_resource: true,
                symbol: 0xdead,
                ..insert
            }))
            .unwrap();
        correct &= freed.input_event.modifiers_virtual == 0;
        processor.restart_service();
        correct
            && processor.current_items() == 0
            && processor.operation_mode() == OperatingMode::Focus
    });
    assert!(
        correct,
        "el cambio de modo perdió presiones, evento o comando"
    );
    assert_eq!(
        reservations, 0,
        "el consumidor de atajos reservó memoria Rust"
    );
}

#[test]
fn local_repeater_prepares_and_processes_deadlines_without_reservations() {
    use infrastructure_wayland::repetition::{ConfigurationRepetition, Repeater};
    use std::time::{Duration, Instant};
    let startup_state = Instant::now();
    let wait_delay = Duration::from_millis(10);
    let interval = Duration::from_millis(5);
    let letter = EventKeyboard {
        released_resource: false,
        current_status: 0,
        symbol: 97,
        unichar: 97,
        source_code: 30,
    };
    let insert = EventKeyboard {
        symbol: 0xff63,
        unichar: 0,
        source_code: 118,
        ..letter
    };
    let (_, control) = count_reservations(|| black_box(vec![0_u8; 4096]));
    assert!(control > 0);
    let (correct, reservations) = count_reservations(|| {
        let mut repeater = Repeater::prepare(
            black_box(&[0xff63]),
            ConfigurationRepetition {
                wait_delay,
                interval,
                keycaps: black_box(&[97]),
                alone: &[],
            },
        )
        .unwrap();
        let mut correct = repeater
            .execute_processing(black_box(insert), startup_state)
            .unwrap();
        correct &= repeater
            .execute_processing(black_box(letter), startup_state)
            .unwrap();
        correct &= repeater.reiterate(startup_state).unwrap().is_none();
        let expiry = startup_state + wait_delay;
        correct &= repeater.reiterate(black_box(expiry)).unwrap() == Some(letter);
        correct &= repeater.reiterate(expiry).unwrap().is_none();
        correct &= !repeater
            .execute_processing(black_box(letter), expiry)
            .unwrap();
        correct &= repeater.next_expiration() == Some(expiry + interval);
        correct &= repeater
            .execute_processing(
                black_box(EventKeyboard {
                    released_resource: true,
                    ..letter
                }),
                expiry,
            )
            .unwrap();
        correct &= repeater.reiterate(expiry + interval).unwrap().is_none();
        correct
    });
    assert!(correct, "el repetidor alteró eventos o plazos");
    assert_eq!(reservations, 0, "el repetidor local reservó memoria Rust");
}
