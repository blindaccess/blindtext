//! Explicit loading and selection; does not attribute identity to a real application.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]
use domain::{ApplicationDictionaryKey, CodeErrorLoadDictionaries};
use ffi_linux::{AllocatorCounter, count_reservations};
use infrastructure_speech::{
    DataDictionary, ErrorLoadDictionaries, ErrorLoadDictionary, LoadsDictionaries,
    PathDictionaryApplication, SourceDictionary,
};
use messages::{
    DictionaryEntry, NormalizationOptions, ProfileDictionary, PronunciationDictionary,
    RecordDictionaries, normalize,
};
use std::fs;
use std::hint::black_box;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[global_allocator]
static ALLOCATOR: AllocatorCounter = AllocatorCounter;
static NEXT_DIRECTORY: AtomicUsize = AtomicUsize::new(0);

struct Files {
    directory: PathBuf,
    global: PathBuf,
    editor: PathBuf,
    browser: PathBuf,
}

impl Files {
    fn new_entries() -> Self {
        let seal = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let item_index = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "blindtext-perfiles-e2e-{}-{seal}-{item_index}",
            std::process::id()
        ));
        fs::create_dir(&directory).unwrap();
        let files = Self {
            global: directory.join("global.tsv"),
            editor: directory.join("editor.tsv"),
            browser: directory.join("navegador.tsv"),
            directory,
        };
        fs::write(
            &files.global,
            "orca\tlector global\nsilencio\tglobal audible\ncomun\tcomún\n",
        )
        .unwrap();
        fs::write(
            &files.editor,
            "orca\teditor\nsilencio\t\nduplicado\tprimero\nduplicado\tsegundo\n",
        )
        .unwrap();
        fs::write(&files.browser, "orca\tnavegador\nsilencio\tvoz\n").unwrap();
        files
    }

    fn load_data(&self, key_codes: &[ApplicationDictionaryKey; 2]) -> LoadsDictionaries {
        LoadsDictionaries::load_data(&self.global, &self.routes(key_codes)).unwrap()
    }

    fn routes<'a>(
        &'a self,
        key_codes: &'a [ApplicationDictionaryKey; 2],
    ) -> [PathDictionaryApplication<'a>; 2] {
        [
            PathDictionaryApplication {
                keycode: &key_codes[0],
                file_path: &self.editor,
            },
            PathDictionaryApplication {
                keycode: &key_codes[1],
                file_path: &self.browser,
            },
        ]
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.directory).unwrap();
    }
}

fn key_codes() -> [ApplicationDictionaryKey; 2] {
    [
        ApplicationDictionaryKey::new_item("editor").unwrap(),
        ApplicationDictionaryKey::new_item("navegador").unwrap(),
    ]
}

fn item_index(project_data: &DataDictionary) -> PronunciationDictionary<'_> {
    let entries: Vec<_> = project_data
        .entries()
        .map(|(original, pronunciation)| DictionaryEntry {
            original,
            pronunciation,
        })
        .collect();
    PronunciationDictionary::new_item(&entries)
}

fn registration(loading: &LoadsDictionaries) -> RecordDictionaries<'_> {
    let profiles = loading
        .applications()
        .map(|user_profile| ProfileDictionary {
            keycode: user_profile.keycode,
            dictionary: item_index(user_profile.project_data),
        })
        .collect();
    RecordDictionaries::new_item(item_index(loading.global()), profiles).unwrap()
}

#[test]
fn alternates_selection_from_real_tsv_without_caller_reservations() {
    let files = Files::new_entries();
    let key_codes = key_codes();
    let unrecognized = ApplicationDictionaryKey::new_item("Editor").unwrap();
    let loading = files.load_data(&key_codes);
    let registration = registration(&loading);
    let cases = [
        (Some(&key_codes[0]), "editor  común primero"),
        (Some(&key_codes[1]), "navegador voz común duplicado"),
        (
            Some(&unrecognized),
            "lector global global audible común duplicado",
        ),
        (None, "lector global global audible común duplicado"),
    ];
    let mut output_result = String::with_capacity(2048);
    let mut options = NormalizationOptions::default();
    let (_, control) = count_reservations(|| black_box(vec![0_u8; 1024]));
    assert!(control > 0);
    let (correct, reservations) = count_reservations(|| {
        let mut correct = true;
        for _ in 0..100 {
            for (keycode, anticipated) in cases {
                output_result.clear();
                options = registration.options(keycode, options);
                correct &=
                    normalize("orca silencio comun duplicado", options, &mut output_result).is_ok();
                correct &= output_result == anticipated;
            }
        }
        correct
    });
    assert!(correct, "se mezclaron diccionarios o precedencias");
    assert_eq!(
        reservations, 0,
        "se reservó durante selección/normalización"
    );
}

#[test]
fn failed_candidate_preserves_old_data_and_requires_explicit_refresh() {
    let files = Files::new_entries();
    let key_codes = key_codes();
    let previous = files.load_data(&key_codes);
    let record_previous = registration(&previous);
    fs::write(&files.editor, [0xff]).unwrap();
    let error = LoadsDictionaries::load_data(&files.global, &files.routes(&key_codes))
        .err()
        .unwrap();
    assert_eq!(error.source_code(), CodeErrorLoadDictionaries::Utf8);
    assert!(matches!(
        error,
        ErrorLoadDictionaries::Load {
            source_object: SourceDictionary::ApplicationInstance { item_index: 0 },
            cause: ErrorLoadDictionary::Utf8,
        }
    ));
    assert_eq!(pronounce(&record_previous, &key_codes[0]), "editor");
    fs::write(&files.editor, "orca\tnuevo editor\n").unwrap();
    let candidate_option = files.load_data(&key_codes);
    let record_candidate = registration(&candidate_option);
    assert_eq!(pronounce(&record_candidate, &key_codes[0]), "nuevo editor");
    assert_eq!(pronounce(&record_previous, &key_codes[0]), "editor");
    assert_eq!(pronounce(&record_candidate, &key_codes[1]), "navegador");
}

#[test]
fn removing_profile_from_new_candidate_restores_global_without_contaminating_others() {
    let files = Files::new_entries();
    let key_codes = key_codes();
    let previous = files.load_data(&key_codes);
    let routes = files.routes(&key_codes);
    let candidate_option = LoadsDictionaries::load_data(&files.global, &routes[1..]).unwrap();
    let current_state = registration(&candidate_option);
    assert_eq!(pronounce(&current_state, &key_codes[0]), "lector global");
    assert_eq!(pronounce(&current_state, &key_codes[1]), "navegador");
    assert_eq!(pronounce(&registration(&previous), &key_codes[0]), "editor");
}

fn pronounce(registration: &RecordDictionaries<'_>, keycode: &ApplicationDictionaryKey) -> String {
    let mut output_result = String::new();
    let options = registration.options(Some(keycode), NormalizationOptions::default());
    normalize("orca", options, &mut output_result).unwrap();
    output_result
}
