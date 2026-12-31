//! measures the decoding of an already built keyboard signal.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)] // an invalid setup has to fail before measuring.

use application_layer::reader_keys::{
    AssignmentModifier, AssociationShortcut, ModifiersVirtual, ProcessorShortcuts, ProfileKeyboard,
    TableShortcuts, prepare_modifiers_reader,
};
use domain::{KeyEvent, OperatingMode, ReaderCommand};
use ffi_linux::{AllocatorCounter, count_reservations};
use infrastructure_dbus::{
    Amount, DataFields, DirectoryPath, MessageText, MethodSignature, OrderBytes, StringValue,
    TypeUnique, WriterMessage,
};
use infrastructure_wayland::keyboard::{
    INTERFACE_MONITOR_KEYBOARD, MEMBER_EVENT_KEYBOARD, PATH_MONITOR_KEYBOARD,
    SIGNATURE_EVENT_KEYBOARD, decode_message,
};
use infrastructure_wayland::repetition::{ConfigurationRepetition, Repeater};
use infrastructure_wayland::shortcuts::{
    MasksLock, Shortcuts, variants_with_locks, write_set_key_grabs,
};
use std::hint::black_box;
use std::num::NonZeroU32;
use std::time::{Duration, Instant};

#[global_allocator]
static ALLOCATOR: AllocatorCounter = AllocatorCounter;

const OWNER: &str = ":1.42";
const EVENT_EXPECTED: KeyEvent = KeyEvent {
    released_resource: false,
    current_status: 0x1234,
    symbol: 0x41,
    unichar: 65,
    source_code: 30,
};

const LETTER: KeyEvent = KeyEvent {
    released_resource: false,
    current_status: 4,
    symbol: 97,
    unichar: 97,
    source_code: 30,
};
const INSERT: KeyEvent = KeyEvent {
    released_resource: false,
    current_status: 0,
    symbol: 0xff63,
    unichar: 0,
    source_code: 118,
};

// The counter of this thread sees a reservation.
fn check_counter() {
    let (_, control) = count_reservations(|| black_box(vec![0_u8; 4096]));
    assert!(control > 0);
}

const fn released(event: KeyEvent) -> KeyEvent {
    KeyEvent {
        released_resource: true,
        ..event
    }
}

// The signal of the monitor with that event, as the compositor writes it.
fn write_event(buffer: &mut [u8], event: KeyEvent) -> &[u8] {
    let path = DirectoryPath::new(PATH_MONITOR_KEYBOARD.as_bytes()).unwrap();
    let signature = MethodSignature::new(SIGNATURE_EVENT_KEYBOARD).unwrap();
    let data_fields = DataFields {
        sender: Some(StringValue::of_text(OWNER)),
        ..DataFields::event_signal(
            path,
            INTERFACE_MONITOR_KEYBOARD,
            MEMBER_EVENT_KEYBOARD,
            signature,
        )
    };
    let mut signal =
        WriterMessage::event_signal(buffer, OrderBytes::Small, 1, &data_fields).unwrap();
    let body = signal.message_body();
    body.write_boolean(event.released_resource).unwrap();
    for value in [event.current_status, event.symbol, event.unichar] {
        body.write_u32(value).unwrap();
    }
    body.write_u16(event.source_code).unwrap();
    signal.complete().unwrap()
}

#[test]
fn keyevent_decoding_does_not_allocate_memory() {
    let mut buffer = [0_u8; 512];
    let bytes = write_event(&mut buffer, EVENT_EXPECTED);
    check_counter();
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

// The body has the modifiers, and each key with its mask, in that order.
fn check_grabs(message: &[u8], modifiers: &[u32], keystrokes: &[(u32, u32)]) {
    let message = MessageText::decode_message(message).unwrap();
    let signature = message.masthead().data_fields.signature_body();
    assert_eq!(signature.bytes(), b"aua(uu)");
    let mut body = message.message_body();
    let mut list = |signature| match body.fetch_value(TypeUnique::new(signature).unwrap()) {
        Ok(Amount::List(list)) => list.map(Result::unwrap).collect::<Vec<_>>(),
        _ => panic!("teclado.test_no_lista"),
    };
    let number = |value: &Amount<'_>| match value {
        Amount::U32(number) => *number,
        _ => panic!("teclado.test_no_numero"),
    };
    let found: Vec<_> = list(b"au").iter().map(number).collect();
    assert_eq!(found, modifiers);
    let pairs = list(b"a(uu)").into_iter().map(|pair| match pair {
        Amount::Structure(fields) => {
            let fields: Vec<_> = fields.map(|field| number(&field.unwrap())).collect();
            <[u32; 2]>::try_from(fields).unwrap().into()
        }
        _ => panic!("teclado.test_variante_ausente"),
    });
    assert_eq!(pairs.collect::<Vec<(u32, u32)>>(), keystrokes);
    assert_eq!(body.remaining(), 0);
}

#[test]
fn shortcut_variants_and_writes_do_not_reserve_on_caller_thread() {
    // explicit test masks, without assuming the real mapping of the compositor.
    let masks = MasksLock {
        numeric: 0x8000_0000,
        capital_letters: 0x4000_0000,
    };
    // the first entry already contains the numeric lock: it deduplicates only its variants.
    let keystrokes = [(97, 0x8000_0001), (98, 2)];
    let modifiers = [0xFFE3_u32];
    let expected = [
        (97, 0x8000_0001),
        (97, 0xC000_0001),
        (98, 2),
        (98, 0x8000_0002),
        (98, 0x4000_0002),
        (98, 0xC000_0002),
    ];
    check_counter();
    for order in [OrderBytes::Small, OrderBytes::Large] {
        // Capacity prepared before the counter starts.
        let mut buffer = [0_u8; 2048];
        let ((outcome, is_same), reservations) = count_reservations(|| {
            let variants = variants_with_locks(black_box(&keystrokes), masks);
            let is_same = variants.eq(black_box(&expected).iter().copied());
            let shortcuts =
                Shortcuts::with_locks(black_box(&modifiers), black_box(&keystrokes), masks);
            let written = write_set_key_grabs(&mut buffer, order, 19, OWNER, shortcuts);
            (written.map(<[u8]>::len), is_same)
        });
        assert!(is_same);
        assert_eq!(
            reservations, 0,
            "las variantes o el escritor reservaron memoria"
        );
        // The content is checked outside the measured zone.
        let message = &buffer[..outcome.unwrap()];
        let decoded = MessageText::decode_message(message).unwrap();
        assert_eq!(decoded.masthead().fixed.order, order);
        check_grabs(message, &modifiers, &expected);
    }
}

const fn assignment(symbol: u32, mask: u32) -> AssignmentModifier {
    AssignmentModifier { symbol, mask }
}

// Whether it is a release, the symbol, the code and the modifiers held after it.
const HELD: [(bool, u32, u16, u32); 8] = [
    (false, 0xff63, 10, 1),
    (false, 99, 10, 1),
    (false, 0xff9e, 11, 1),
    (true, 0, 10, 1),
    (false, 0xffe5, 12, 0x8000_0001),
    (true, 0, 11, 0x8000_0000),
    (false, 97, 50, 0x8000_0000),
    (true, 0, 12, 0),
];

#[test]
fn virtual_modifiers_preserve_events_without_reserving_measured_paths() {
    let assignments = [
        assignment(0xff63, 1),
        assignment(0xff9e, 1),
        assignment(0xffe5, 0x8000_0000),
    ];
    let numeric = NonZeroU32::new(0x8000_0000);
    check_counter();
    let (correct, reservations) = count_reservations(|| {
        let Ok(mut modifiers) = ModifiersVirtual::new(black_box(&assignments)) else {
            return false;
        };
        let mut correct = true;
        for (released_resource, symbol, source_code, held) in black_box(HELD) {
            let event = KeyEvent {
                released_resource,
                current_status: 0x1234_5678,
                symbol,
                unichar: u32::MAX,
                source_code,
            };
            let processed = modifiers.execute_processing(event);
            correct &= processed
                .is_ok_and(|one| (one.input_event, one.modifiers_virtual) == (event, held));
            let locks = [
                event.lock_numeric_active(numeric),
                event.lock_numeric_active(None),
            ];
            correct &= locks == [Some(false), None];
        }
        modifiers.restart_service();
        correct && modifiers.current_items() == 0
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
    check_counter();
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
                let input_event = KeyEvent {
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
    use application_layer::reader_keys::EventWithModifiers;
    let associations = [AssociationShortcut {
        operation_mode: OperatingMode::Focus,
        symbol: 97,
        modifiers_virtual: 1,
        state_xkb: 4,
        reader_command: ReaderCommand::GoToTheCharacterNext,
    }];
    let input_event = EventWithModifiers {
        input_event: KeyEvent {
            released_resource: false,
            current_status: 4,
            symbol: 97,
            unichar: 97,
            source_code: 30,
        },
        modifiers_virtual: 1,
    };
    check_counter();
    let (outcome, reservations) = count_reservations(|| {
        TableShortcuts::new(black_box(&associations))
            .unwrap()
            .resolve_value(OperatingMode::Focus, black_box(input_event))
    });
    assert_eq!(outcome, Some(ReaderCommand::GoToTheCharacterNext));
    assert_eq!(reservations, 0);
}

const fn insert_and_letter(mode: OperatingMode, command: ReaderCommand) -> AssociationShortcut {
    AssociationShortcut {
        operation_mode: mode,
        symbol: 97,
        modifiers_virtual: 1,
        state_xkb: 4,
        reader_command: command,
    }
}

// The letter gives the command of the mode while Insert is held, and only when it is pressed.
fn check_letter(
    processor: &mut ProcessorShortcuts<'_>,
    mode: OperatingMode,
    command: Option<ReaderCommand>,
) -> bool {
    processor.change_mode(black_box(mode));
    let press = processor.execute_processing(black_box(LETTER)).unwrap();
    let release = processor
        .execute_processing(black_box(released(LETTER)))
        .unwrap();
    press.input_event.input_event == LETTER
        && press.input_event.modifiers_virtual == 1
        && press.operation_mode == mode
        && press.reader_command == command
        && release.reader_command.is_none()
        && release.input_event.modifiers_virtual == 1
}

#[test]
fn consumer_changes_mode_with_held_modifier_without_reservations() {
    use OperatingMode::{Focus, Navigation, Sleeping};
    use ReaderCommand::{GoTOTheWordNext, GoToTheCharacterNext};
    let associations = [
        insert_and_letter(Focus, GoToTheCharacterNext),
        insert_and_letter(Navigation, GoTOTheWordNext),
    ];
    let steps = [
        (Focus, Some(GoToTheCharacterNext)),
        (Navigation, Some(GoTOTheWordNext)),
        (Sleeping, None),
        (Focus, Some(GoToTheCharacterNext)),
    ];
    check_counter();
    let (correct, reservations) = count_reservations(|| {
        let modifiers = prepare_modifiers_reader(ProfileKeyboard::Desktop, false, &[]).unwrap();
        let table = TableShortcuts::new(black_box(&associations)).unwrap();
        let mut processor = ProcessorShortcuts::new(table, modifiers, Focus);
        let mut correct = processor.symbols_captured() == [0xff63];
        let press = processor.execute_processing(black_box(INSERT)).unwrap();
        correct &= press.reader_command.is_none();
        for (mode, command) in steps {
            correct &= check_letter(&mut processor, mode, command);
        }
        // the release is known by its code, whatever its symbol is by then
        let release = KeyEvent {
            symbol: 0xdead,
            ..released(INSERT)
        };
        let release = processor.execute_processing(black_box(release)).unwrap();
        correct &= release.input_event.modifiers_virtual == 0;
        processor.restart_service();
        correct && processor.current_items() == 0 && processor.operation_mode() == Focus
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
    let start = Instant::now();
    let wait_delay = Duration::from_millis(10);
    let interval = Duration::from_millis(5);
    let expiry = start + wait_delay;
    check_counter();
    let (correct, reservations) = count_reservations(|| {
        let config = ConfigurationRepetition {
            wait_delay,
            interval,
            keycaps: black_box(&[97]),
            alone: &[],
        };
        let mut repeater = Repeater::prepare(black_box(&[0xff63]), config).unwrap();
        // Whether the event is delivered, and what is repeated at each time.
        let mut deliver = |event, at| repeater.execute_processing(black_box(event), at).unwrap();
        let mut correct = deliver(INSERT, start) && deliver(LETTER, start);
        let mut said_at = |at| repeater.reiterate(black_box(at)).unwrap();
        correct &= [start, expiry, expiry].map(&mut said_at) == [None, Some(LETTER), None];
        // the compositor repeats it too, and it is not said twice
        correct &= !repeater
            .execute_processing(black_box(LETTER), expiry)
            .unwrap();
        correct &= repeater.next_expiration() == Some(expiry + interval);
        correct &= repeater
            .execute_processing(black_box(released(LETTER)), expiry)
            .unwrap();
        correct && repeater.reiterate(expiry + interval).unwrap().is_none()
    });
    assert!(correct, "el repetidor alteró eventos o plazos");
    assert_eq!(reservations, 0, "el repetidor local reservó memoria Rust");
}
