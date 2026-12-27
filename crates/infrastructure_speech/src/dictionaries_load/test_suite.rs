#![allow(clippy::unwrap_used)]

use super::{
    ErrorLoadDictionaries, LoadsDictionaries, PathDictionaryApplication, SourceDictionary,
};
use domain::{ApplicationDictionaryKey, CodeErrorLoadDictionaries};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_DIRECTORY: AtomicUsize = AtomicUsize::new(0);

struct FilesTemporary(PathBuf);

impl FilesTemporary {
    fn new_item() -> Self {
        let item_index = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        let file_path = std::env::temp_dir().join(format!(
            "blindtext-cargas-diccionarios-{}-{item_index}",
            std::process::id()
        ));
        std::fs::create_dir(&file_path).unwrap();
        Self(file_path)
    }

    fn author(&self, object_name: &str, contents_value: &[u8]) -> PathBuf {
        let file_path = self.0.join(object_name);
        std::fs::write(&file_path, contents_value).unwrap();
        file_path
    }

    fn absent(&self) -> PathBuf {
        self.0.join("ausente.tsv")
    }
}

impl Drop for FilesTemporary {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn global_load_and_two_owned_keys_preserve_order_and_borrowed_data() {
    let files = FilesTemporary::new_item();
    let global = files.author("global.tsv", "hola\tóla\r\n".as_bytes());
    let loading = {
        let key_editor = ApplicationDictionaryKey::new_item("editor").unwrap();
        let key_terminal = ApplicationDictionaryKey::new_item("terminal").unwrap();
        let editor = files.author("editor.tsv", b"git\tyit\n");
        let terminal = files.author("terminal.tsv", b"git\tgit\n");
        let profiles = [
            PathDictionaryApplication {
                keycode: &key_editor,
                file_path: &editor,
            },
            PathDictionaryApplication {
                keycode: &key_terminal,
                file_path: &terminal,
            },
        ];
        LoadsDictionaries::load_data(&global, &profiles).unwrap()
    };
    assert_eq!(
        loading.global().entries().collect::<Vec<_>>(),
        [("hola", "óla")]
    );
    assert_eq!(loading.global().length_bytes(), "hola\tóla\r\n".len());
    let mut applications = loading.applications();
    assert_eq!(applications.len(), 2);
    let user_profile = applications.next().unwrap();
    assert_eq!(user_profile.keycode.string_view(), "editor");
    assert_eq!(
        user_profile.project_data.entries().collect::<Vec<_>>(),
        [("git", "yit")]
    );
    let reiterated_value = loading.applications().next().unwrap();
    assert!(std::ptr::eq(user_profile.keycode, reiterated_value.keycode));
    assert!(std::ptr::eq(
        user_profile.project_data,
        reiterated_value.project_data
    ));
    assert_eq!(applications.len(), 1);
    let user_profile = applications.next().unwrap();
    assert_eq!(user_profile.keycode.string_view(), "terminal");
    assert_eq!(
        user_profile.project_data.entries().collect::<Vec<_>>(),
        [("git", "git")]
    );
}

#[test]
fn rejects_duplicates_and_excess_profiles_before_opening_files() {
    let files = FilesTemporary::new_item();
    let absent = files.absent();
    let key_codes: Vec<_> = (0..33)
        .map(|item_index| {
            ApplicationDictionaryKey::new_item(&format!("perfil{item_index}")).unwrap()
        })
        .collect();
    let profiles: Vec<_> = key_codes
        .iter()
        .map(|keycode| PathDictionaryApplication {
            keycode,
            file_path: &absent,
        })
        .collect();
    let error = LoadsDictionaries::load_data(&absent, &profiles)
        .err()
        .unwrap();
    assert_eq!(
        error.source_code(),
        CodeErrorLoadDictionaries::TooManyProfiles
    );
    let duplicates = [
        PathDictionaryApplication {
            keycode: &key_codes[0],
            file_path: &absent,
        },
        PathDictionaryApplication {
            keycode: &key_codes[0],
            file_path: &absent,
        },
    ];
    let error = LoadsDictionaries::load_data(&absent, &duplicates)
        .err()
        .unwrap();
    assert_eq!(error.source_code(), CodeErrorLoadDictionaries::KeyDuplicate);
    let error = LoadsDictionaries::load_data(&absent, &profiles[..32])
        .err()
        .unwrap();
    assert!(matches!(
        error,
        ErrorLoadDictionaries::Load {
            source_object: SourceDictionary::Global,
            ..
        }
    ));
    assert_eq!(error.source_code(), CodeErrorLoadDictionaries::Io);
}

#[test]
fn renewal_failures_preserve_current_load_and_source() {
    let files = FilesTemporary::new_item();
    let global = files.author("global.tsv", b"hola\tactual\n");
    let current_state = LoadsDictionaries::load_data(&global, &[]).unwrap();
    let keycode = ApplicationDictionaryKey::new_item("editor").unwrap();
    let malformed = files.author("malformado.tsv", b"sin separador\n");
    let excessive = files.author("excesivo.tsv", &vec![b'\n'; 1024 * 1024 + 1]);
    for (file_path, anticipated) in [
        (files.absent(), CodeErrorLoadDictionaries::Io),
        (malformed, CodeErrorLoadDictionaries::LineInvalidates),
        (excessive, CodeErrorLoadDictionaries::LimitFile),
    ] {
        let profiles = [PathDictionaryApplication {
            keycode: &keycode,
            file_path: &file_path,
        }];
        let error = LoadsDictionaries::load_data(&global, &profiles)
            .err()
            .unwrap();
        assert_eq!(error.source_code(), anticipated);
        assert!(matches!(
            error,
            ErrorLoadDictionaries::Load {
                source_object: SourceDictionary::ApplicationInstance { item_index: 0 },
                ..
            }
        ));
        assert_eq!(
            current_state.global().entries().collect::<Vec<_>>(),
            [("hola", "actual")]
        );
        assert_eq!(current_state.applications().len(), 0);
    }
}

#[test]
fn limits_total_original_bytes_and_accepts_exact_limit() {
    let files = FilesTemporary::new_item();
    let megabyte = files.author("megabyte.tsv", &vec![b'\n'; 1024 * 1024]);
    let byte = files.author("byte.tsv", b"\n");
    let key_codes: Vec<_> = (0..4)
        .map(|item_index| {
            ApplicationDictionaryKey::new_item(&format!("perfil{item_index}")).unwrap()
        })
        .collect();
    let mut profiles: Vec<_> = key_codes[..3]
        .iter()
        .map(|keycode| PathDictionaryApplication {
            keycode,
            file_path: &megabyte,
        })
        .collect();
    let loading = LoadsDictionaries::load_data(&megabyte, &profiles).unwrap();
    assert_eq!(loading.applications().len(), 3);
    assert_eq!(loading.global().length_bytes(), 1024 * 1024);
    profiles.push(PathDictionaryApplication {
        keycode: &key_codes[3],
        file_path: &byte,
    });
    let error = LoadsDictionaries::load_data(&megabyte, &profiles)
        .err()
        .unwrap();
    assert_eq!(error.source_code(), CodeErrorLoadDictionaries::LimitTotal);
    assert!(matches!(
        error,
        ErrorLoadDictionaries::LimitTotal {
            source_object: SourceDictionary::ApplicationInstance { item_index: 3 }
        }
    ));
}

#[test]
fn propagates_utf8_input_limits_and_line_number_without_text_or_path_leaks() {
    let files = FilesTemporary::new_item();
    let utf8 = files.author("utf8.tsv", &[0xff]);
    let entries = files.author("entradas.tsv", "a\tb\n".repeat(4097).as_bytes());
    for (file_path, anticipated) in [
        (utf8, CodeErrorLoadDictionaries::Utf8),
        (entries, CodeErrorLoadDictionaries::LimitEntries),
    ] {
        let error = LoadsDictionaries::load_data(&file_path, &[]).err().unwrap();
        assert_eq!(error.source_code(), anticipated);
    }
    let private = files.author("ruta-privada.tsv", b"bien\tok\nsecreto invalido\n");
    let error = LoadsDictionaries::load_data(&private, &[]).err().unwrap();
    assert!(matches!(
        error,
        ErrorLoadDictionaries::Load {
            source_object: SourceDictionary::Global,
            cause: crate::ErrorLoadDictionary::LineInvalidates { number: 2 },
        }
    ));
    assert!(!format!("{error:?}").contains("secreto"));
    assert!(!error.to_string().contains("ruta-privada"));
}
