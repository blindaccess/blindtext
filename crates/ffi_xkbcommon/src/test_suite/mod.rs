#![allow(clippy::unwrap_used)]

use crate::{CodeXkb, ErrorXkb, MapXkb, StateModifiersXkb, StateXkb};

const DISTRIBUTION: &[u8] = include_bytes!("../../tests/datos/distribucion.xkb");
const SIN_NUMLOCK: &[u8] = include_bytes!("../../tests/datos/sin_numlock.xkb");
const CAPACITY: &[u8] = include_bytes!("../../tests/datos/capacidad.xkb");

fn state_base() -> StateXkb {
    let mapping = MapXkb::from_text(DISTRIBUTION).unwrap();
    mapping.create_state(StateModifiersXkb::default()).unwrap()
}

fn symbols(current_status: &StateXkb, source_code: u32) -> Vec<u32> {
    current_status
        .translate(CodeXkb::new_item(source_code).unwrap())
        .unwrap()
        .symbols()
        .to_vec()
}

#[test]
fn codes_distinguish_spaces_and_reject_reserved_values() {
    assert_eq!(CodeXkb::desde_evdev(30).unwrap().input_value(), 38);
    assert_eq!(CodeXkb::desde_evdev(1).unwrap().input_value(), 9);
    assert_eq!(CodeXkb::desde_evdev(767).unwrap().input_value(), 775);
    for source_code in [0, 768, u16::MAX] {
        assert!(matches!(
            CodeXkb::desde_evdev(source_code),
            Err(ErrorXkb::CodeEvdevInvalid { .. })
        ));
    }
    for source_code in [0, 7, u32::MAX] {
        assert!(matches!(
            CodeXkb::new_item(source_code),
            Err(ErrorXkb::CodeInvalid { .. })
        ));
    }
    assert_eq!(CodeXkb::new_item(38).unwrap().input_value(), 38);
    assert_eq!(
        CodeXkb::new_item(u32::MAX - 1).unwrap().input_value(),
        u32::MAX - 1
    );
}

#[test]
fn rejects_empty_text_nul_overflow_and_malformed_map() {
    assert!(matches!(MapXkb::from_text(b""), Err(ErrorXkb::TextEmpty)));
    assert!(matches!(
        MapXkb::from_text(b"mapa\0"),
        Err(ErrorXkb::TextWithNul)
    ));
    let length = vec![b'a'; 1024 * 1024 + 1];
    assert!(matches!(
        MapXkb::from_text(&length),
        Err(ErrorXkb::TextTooMuchLong { .. })
    ));
    assert!(matches!(
        MapXkb::from_text(b"no es un mapa"),
        Err(ErrorXkb::MapInvalid)
    ));
}

#[test]
fn no_numlock_map_does_not_invent_mod2_and_other_map_uses_mod3() {
    let without_numlock = MapXkb::from_text(SIN_NUMLOCK).unwrap();
    assert_eq!(without_numlock.masks_lock().unwrap().numeric, None);
    let mapping = MapXkb::from_text(DISTRIBUTION).unwrap();
    let masks = mapping.masks_lock().unwrap();
    assert_eq!(masks.numeric.unwrap().get(), 0x20);
    assert_eq!(masks.capital_letters.unwrap().get(), 0x02);
}

#[test]
fn declared_virtual_numlock_without_real_mapping_is_unknown() {
    let spoken_text = std::str::from_utf8(SIN_NUMLOCK).unwrap().replace(
        "xkb_types \"prueba\" {",
        "xkb_types \"prueba\" { virtual_modifiers NumLock;",
    );
    let mapping = MapXkb::from_text(spoken_text.as_bytes()).unwrap();
    assert_eq!(mapping.masks_lock().unwrap().numeric, None);
}

#[test]
fn two_groups_and_shift_caps_change_key_translation() {
    let mut current_status = state_base();
    assert_eq!(symbols(&current_status, 38), [u32::from('a')]);
    for (depressed, blocked_values, object_group, anticipated) in [
        (0x01, 0, 0, 'A'),
        (0, 0x02, 0, 'A'),
        (0x01, 0x02, 0, 'a'),
        (0, 0, 1, 'q'),
        (0x01, 0, 1, 'Q'),
    ] {
        current_status
            .synchronize(StateModifiersXkb {
                depressed,
                blocked_values,
                object_group,
                held: 0,
            })
            .unwrap();
        assert_eq!(symbols(&current_status, 38), [u32::from(anticipated)]);
        let translation = current_status
            .translate(CodeXkb::new_item(38).unwrap())
            .unwrap();
        assert_eq!(translation.character(), Some(anticipated));
    }
}

#[test]
fn shift_altgr_select_four_levels() {
    let mut current_status = state_base();
    for (depressed, anticipated) in [(0, 'u'), (0x01, 'U'), (0x80, '@'), (0x81, '§')] {
        current_status
            .synchronize(StateModifiersXkb {
                depressed,
                ..StateModifiersXkb::default()
            })
            .unwrap();
        assert_eq!(symbols(&current_status, 39), [u32::from(anticipated)]);
    }
}

#[test]
fn numlock_mod3_and_held_keys_use_snapshot_state() {
    let mut current_status = state_base();
    assert_eq!(symbols(&current_status, 87), [0xff9c]);
    current_status
        .synchronize(StateModifiersXkb {
            blocked_values: 0x20,
            ..StateModifiersXkb::default()
        })
        .unwrap();
    assert_eq!(symbols(&current_status, 87), [0xffb1]);
    current_status
        .synchronize(StateModifiersXkb {
            blocked_values: 0x10,
            ..StateModifiersXkb::default()
        })
        .unwrap();
    assert_eq!(symbols(&current_status, 87), [0xff9c]);
    current_status
        .synchronize(StateModifiersXkb {
            held: 1,
            ..StateModifiersXkb::default()
        })
        .unwrap();
    assert_eq!(symbols(&current_status, 38), [u32::from('A')]);
}

#[test]
fn preserves_multi_symbol_keys_and_distinguishes_empty_from_missing_code() {
    let current_status = state_base();
    assert_eq!(symbols(&current_status, 40), [97, 98, 99]);
    assert_eq!(
        current_status
            .translate(CodeXkb::new_item(40).unwrap())
            .unwrap()
            .character(),
        None
    );
    assert_eq!(symbols(&current_status, 41).len(), 0);
    assert_eq!(
        current_status
            .translate(CodeXkb::new_item(41).unwrap())
            .unwrap()
            .character(),
        None
    );
    assert!(matches!(
        current_status.translate(CodeXkb::new_item(43).unwrap()),
        Err(ErrorXkb::CodeWithoutDefinition { source_code: 43 })
    ));
}

#[test]
fn accepts_32_symbols_and_rejects_33_without_truncation() {
    let mapping = MapXkb::from_text(CAPACITY).unwrap();
    let current_status = mapping.create_state(StateModifiersXkb::default()).unwrap();
    assert_eq!(symbols(&current_status, 38).len(), 32);
    assert!(matches!(
        current_status.translate(CodeXkb::new_item(39).unwrap()),
        Err(ErrorXkb::TooManySymbols { quantity: 33 })
    ));
}

#[test]
fn invalid_group_does_not_change_current_state() {
    let mut current_status = state_base();
    current_status
        .synchronize(StateModifiersXkb {
            object_group: 1,
            ..StateModifiersXkb::default()
        })
        .unwrap();
    assert!(matches!(
        current_status.synchronize(StateModifiersXkb {
            object_group: 2,
            depressed: 1,
            ..StateModifiersXkb::default()
        }),
        Err(ErrorXkb::GroupInvalid { object_group: 2 })
    ));
    assert_eq!(symbols(&current_status, 38), [u32::from('q')]);
}

#[test]
fn caps_transforms_single_symbol_without_case_level() {
    let mut current_status = state_base();
    assert_eq!(symbols(&current_status, 42), [u32::from('a')]);
    current_status
        .synchronize(StateModifiersXkb {
            blocked_values: 2,
            ..StateModifiersXkb::default()
        })
        .unwrap();
    let translation = current_status
        .translate(CodeXkb::new_item(42).unwrap())
        .unwrap();
    assert_eq!(translation.symbols(), [u32::from('A')]);
    assert_eq!(translation.character(), Some('A'));
}

#[test]
fn does_not_resolve_default_includes() {
    let spoken_text = std::str::from_utf8(DISTRIBUTION).unwrap().replace(
        "xkb_types \"prueba\" {",
        "xkb_types \"prueba\" { include \"complete\"",
    );
    assert!(matches!(
        MapXkb::from_text(spoken_text.as_bytes()),
        Err(ErrorXkb::MapInvalid)
    ));
}

#[test]
fn states_in_same_map_do_not_share_modifiers() {
    let mapping = MapXkb::from_text(DISTRIBUTION).unwrap();
    let first_element = mapping.create_state(StateModifiersXkb::default()).unwrap();
    let second_item = mapping
        .create_state(StateModifiersXkb {
            depressed: 1,
            ..StateModifiersXkb::default()
        })
        .unwrap();
    drop(mapping);
    assert_eq!(symbols(&first_element, 38), [u32::from('a')]);
    assert_eq!(symbols(&second_item, 38), [u32::from('A')]);
}
