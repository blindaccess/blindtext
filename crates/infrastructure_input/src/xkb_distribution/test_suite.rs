#![cfg(test)]
#![cfg(target_os = "linux")]
#![allow(clippy::expect_used)]

use std::num::NonZeroU64;

use ffi_xkbcommon::{CodeXkb, ErrorXkb, MasksLockXkb, StateModifiersXkb, TranslationXkb};

use super::{ErrorDistribution, GenerationDistribution, TranslatorDistribution};

const MAP: &[u8] = include_bytes!("../../../ffi_xkbcommon/tests/datos/distribucion.xkb");

fn translator() -> TranslatorDistribution {
    TranslatorDistribution::new_item(MAP, StateModifiersXkb::default())
        .expect("mapa de prueba autocontenido")
}

fn source_code(input_value: u32) -> CodeXkb {
    CodeXkb::new_item(input_value).expect("código XKB válido")
}

struct Snapshot {
    generation: GenerationDistribution,
    masks: MasksLockXkb,
    translation: TranslationXkb,
}

impl Snapshot {
    fn record(translator: &TranslatorDistribution) -> Self {
        let generation = translator.generation();
        Self {
            translation: translator
                .translate(&generation, source_code(38))
                .expect("traducción"),
            generation,
            masks: translator.masks_lock(),
        }
    }

    fn inspect_state(&self, translator: &TranslatorDistribution) {
        assert_eq!(translator.generation(), self.generation);
        assert_eq!(translator.masks_lock(), self.masks);
        assert_eq!(
            translator
                .translate(&self.generation, source_code(38))
                .expect("estado anterior"),
            self.translation,
        );
    }
}

#[test]
fn clone_preserves_identity_and_generation() {
    let translator = translator();
    let original = translator.generation();
    let cloned_value = original.clone();
    assert_eq!(original, cloned_value);
    assert_eq!(original.number(), NonZeroU64::MIN);
    assert_eq!(
        translator
            .translate(&cloned_value, source_code(38))
            .expect("token clonado")
            .character(),
        Some('a'),
    );
}

#[test]
fn foreign_token_with_same_number_is_not_translated_or_updated() {
    let mut destination = translator();
    let unrelated = translator().generation();
    let previous = Snapshot::record(&destination);
    assert_eq!(previous.generation.number(), unrelated.number());
    assert_ne!(previous.generation, unrelated);
    assert!(matches!(
        destination.translate(&unrelated, source_code(38)),
        Err(ErrorDistribution::GenerationNoCurrent),
    ));
    let current_status = StateModifiersXkb {
        blocked_values: destination
            .masks_lock()
            .capital_letters
            .expect("Lock")
            .get(),
        object_group: 1,
        ..StateModifiersXkb::default()
    };
    assert!(matches!(
        destination.refresh_state(&unrelated, current_status),
        Err(ErrorDistribution::GenerationNoCurrent),
    ));
    previous.inspect_state(&destination);
}

#[test]
fn replacement_invalidates_old_token_even_with_same_map() {
    let mut translator = translator();
    let previous = translator.generation();
    let current_state = translator
        .replace_map(MAP, StateModifiersXkb::default())
        .expect("reemplazo válido");
    assert_ne!(previous, current_state);
    assert_eq!(current_state.number().get(), 2);
    assert!(matches!(
        translator.translate(&previous, source_code(38)),
        Err(ErrorDistribution::GenerationNoCurrent),
    ));
    assert!(matches!(
        translator.refresh_state(&previous, StateModifiersXkb::default()),
        Err(ErrorDistribution::GenerationNoCurrent),
    ));
    assert_eq!(
        translator
            .translate(&current_state, source_code(38))
            .expect("mapa vigente")
            .character(),
        Some('a')
    );
}

#[test]
fn noncompilable_map_preserves_state_masks_and_token() {
    let mut translator = translator();
    let generation = translator.generation();
    let current_status = StateModifiersXkb {
        blocked_values: translator.masks_lock().capital_letters.expect("Lock").get(),
        ..StateModifiersXkb::default()
    };
    translator
        .refresh_state(&generation, current_status)
        .expect("bloqueo vigente");
    let previous = Snapshot::record(&translator);
    assert_eq!(previous.translation.character(), Some('A'));
    assert!(matches!(
        translator.replace_map(
            b"xkb_keymap { texto invalido };",
            StateModifiersXkb::default()
        ),
        Err(ErrorDistribution::Xkb(ErrorXkb::MapInvalid)),
    ));
    previous.inspect_state(&translator);
}

#[test]
fn invalid_replacement_group_preserves_state_masks_and_token() {
    let mut translator = translator();
    let previous = Snapshot::record(&translator);
    let current_status = StateModifiersXkb {
        depressed: u32::MAX,
        held: u32::MAX,
        blocked_values: u32::MAX,
        object_group: 2,
    };
    assert!(matches!(
        translator.replace_map(MAP, current_status),
        Err(ErrorDistribution::Xkb(ErrorXkb::GroupInvalid {
            object_group: 2
        })),
    ));
    previous.inspect_state(&translator);
}

#[test]
fn valid_update_applies_and_can_remove_group_and_lock() {
    let mut translator = translator();
    let generation = translator.generation();
    let current_status = StateModifiersXkb {
        blocked_values: translator.masks_lock().capital_letters.expect("Lock").get(),
        object_group: 1,
        ..StateModifiersXkb::default()
    };
    translator
        .refresh_state(&generation, current_status)
        .expect("grupo y bloqueo válidos");
    let translation = translator
        .translate(&generation, source_code(38))
        .expect("segundo grupo");
    assert_eq!(translation.character(), Some('Q'));
    assert_eq!(translation.symbols(), &[u32::from('Q')]);
    translator
        .refresh_state(&generation, StateModifiersXkb::default())
        .expect("estado inicial");
    assert_eq!(
        translator
            .translate(&generation, source_code(38))
            .expect("primer grupo")
            .character(),
        Some('a')
    );
    assert_eq!(translator.generation(), generation);
}

#[test]
fn invalid_update_group_does_not_apply_other_modifiers() {
    let mut translator = translator();
    let previous = Snapshot::record(&translator);
    let current_status = StateModifiersXkb {
        depressed: u32::MAX,
        held: u32::MAX,
        blocked_values: u32::MAX,
        object_group: u32::MAX,
    };
    assert!(matches!(
        translator.refresh_state(&previous.generation, current_status),
        Err(ErrorDistribution::Xkb(ErrorXkb::GroupInvalid {
            object_group: u32::MAX
        })),
    ));
    previous.inspect_state(&translator);
}

#[test]
fn local_overflow_does_not_replace_resources_or_reuse_number() {
    let mut translator = translator();
    let greatest = NonZeroU64::new(u64::MAX).expect("máximo no cero");
    translator.generation = GenerationDistribution::new_instance(greatest);
    let previous = Snapshot::record(&translator);
    for spoken_text in [MAP, &b""[..]] {
        assert!(matches!(
            translator.replace_map(spoken_text, StateModifiersXkb::default()),
            Err(ErrorDistribution::GenerationsExhausted),
        ));
        previous.inspect_state(&translator);
    }
}

#[test]
fn translation_preserves_multiple_symbols_and_symbol_free_key() {
    let translator = translator();
    let generation = translator.generation();
    let multiple = translator
        .translate(&generation, source_code(40))
        .expect("varios símbolos");
    assert_eq!(
        multiple.symbols(),
        &[u32::from('a'), u32::from('b'), u32::from('c')]
    );
    assert_eq!(multiple.character(), None);
    let empties = translator
        .translate(&generation, source_code(41))
        .expect("tecla definida vacía");
    assert_eq!(empties.symbols().len(), 0);
    assert_eq!(empties.character(), None);
}

#[test]
fn masks_come_from_map_not_fixed_mod2() {
    let translator = translator();
    let masks = translator.masks_lock();
    assert_eq!(masks.numeric.map(std::num::NonZeroU32::get), Some(0x20));
    assert_eq!(
        masks.capital_letters.map(std::num::NonZeroU32::get),
        Some(0x02)
    );
}

#[test]
fn replacement_publishes_new_map_masks_and_state() {
    let mut translator = translator();
    let previous = translator.generation();
    let without_numlock = include_bytes!("../../../ffi_xkbcommon/tests/datos/sin_numlock.xkb");
    let current_state = translator
        .replace_map(without_numlock, StateModifiersXkb::default())
        .expect("mapa sin bloqueos");
    assert_ne!(current_state, previous);
    assert_eq!(translator.masks_lock().numeric, None);
    let translation = translator
        .translate(&current_state, source_code(38))
        .expect("nuevo mapa");
    assert_eq!(translation.character(), Some('a'));
    assert!(matches!(
        translator.refresh_state(
            &current_state,
            StateModifiersXkb {
                object_group: 1,
                ..StateModifiersXkb::default()
            },
        ),
        Err(ErrorDistribution::Xkb(ErrorXkb::GroupInvalid {
            object_group: 1
        })),
    ));
}
