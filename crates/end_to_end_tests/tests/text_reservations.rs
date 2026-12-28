//! normalization reserves with data and space prepared before measuring.
#![forbid(unsafe_code)]
use ffi_linux::{AllocatorCounter, count_reservations};
use messages::{
    ContentKind, DictionaryEntry, NormalizationOptions, PronunciationDictionary, normalize,
};
use std::{fmt, hint::black_box};

#[global_allocator]
static ALLOCATOR: AllocatorCounter = AllocatorCounter;

struct Destination {
    project_data: [u8; 2048],
    used: usize,
}
impl fmt::Write for Destination {
    fn write_str(&mut self, spoken_text: &str) -> fmt::Result {
        let end_point = self.used.checked_add(spoken_text.len()).ok_or(fmt::Error)?;
        let destination = self
            .project_data
            .get_mut(self.used..end_point)
            .ok_or(fmt::Error)?;
        destination.copy_from_slice(spoken_text.as_bytes());
        self.used = end_point;
        Ok(())
    }
}

#[test]
fn normalization_does_not_reserve_and_propagates_capacity_errors() {
    let (_, positive_values) = count_reservations(|| black_box(vec![0_u8; 4096]));
    assert!(positive_values > 0);
    let entries = [DictionaryEntry {
        original: "orca",
        pronunciation: "lector anterior",
    }];
    let dictionary = PronunciationDictionary::new_item(&entries);
    let options = NormalizationOptions {
        threshold_repetition: 3,
        separate_identifiers: true,
        dictionary_application: &dictionary,
        ..NormalizationOptions::default()
    };
    let mut destination = Destination {
        project_data: [0; 2048],
        used: 0,
    };
    let (correct, reservations) = count_reservations(|| {
        let mut correct = true;
        for input_entry in [
            "Dr. gómez llega el 02/11/2026 a las 21:31.",
            "-9223372036854775808 orca aaa?b obtenerNombre_usuario2",
            "1.00.83 999999999999999999999999 31/02/2026 á🦀",
        ] {
            destination.used = 0;
            correct &= normalize(black_box(input_entry), options, &mut destination).is_ok();
        }
        for (input_entry, anticipated) in [
            ("231000 casas", "doscientas treinta y una mil casas"),
            ("1000000 casas", "un millón de casas"),
            ("-31 casas", "menos treinta y una casas"),
        ] {
            destination.used = 0;
            correct &= normalize(black_box(input_entry), options, &mut destination).is_ok();
            correct &= &destination.project_data[..destination.used] == anticipated.as_bytes();
        }
        destination.used = 0;
        correct &= normalize("USD21,50", options, &mut destination).is_ok();
        correct &= &destination.project_data[..destination.used]
            == "veintiún dólares estadounidenses con cincuenta centavos".as_bytes();
        destination.used = 0;
        correct &= normalize("1ª casa 3.ª 21ª 3.º", options, &mut destination).is_ok();
        correct &= &destination.project_data[..destination.used]
            == "primera casa tercera vigésima primera tercero".as_bytes();
        destination.used = 0;
        correct &= normalize("ARS1,!0", options, &mut destination).is_ok();
        correct &= &destination.project_data[..destination.used] == b"ARS1,!0";
        destination.used = 0;
        correct &= normalize("a!!!b", options, &mut destination).is_ok();
        correct &= &destination.project_data[..destination.used] == b"a!!!b";
        destination.used = 0;
        correct &= normalize(
            "/home/usuario/a.txt",
            NormalizationOptions {
                contents_value: ContentKind::DirectoryPath,
                ..options
            },
            &mut destination,
        )
        .is_ok();
        destination.used = destination.project_data.len();
        correct &= normalize("no cabe", options, &mut destination).is_err();
        correct &= normalize("USD21,50", options, &mut destination).is_err();
        correct
    });
    assert!(correct);
    assert_eq!(reservations, 0);
}

#[test]
fn apocopated_ordinals_and_rejections_normalize_without_reservations() {
    let options = NormalizationOptions::default();
    let mut destination = Destination {
        project_data: [0; 2048],
        used: 0,
    };
    let input_entry = "1.er piso 3.er informe 1.er casa 1.er2 piso";
    let anticipated = b"primer piso tercer informe 1.er casa 1.er2 piso";
    let (outcome, reservations) =
        count_reservations(|| normalize(black_box(input_entry), options, &mut destination));
    assert!(outcome.is_ok());
    assert_eq!(&destination.project_data[..destination.used], anticipated);
    assert_eq!(reservations, 0);
}

// Removes the file when the function that made it ends, however it ends.
struct Removed<'a>(&'a std::path::Path);

impl Drop for Removed<'_> {
    fn drop(&mut self) {
        // the failure that is being told matters more than a leftover
        let _ = std::fs::remove_file(self.0);
    }
}

type Loaded = Result<infrastructure_speech::DataDictionary, Box<dyn std::error::Error>>;

// Write a dictionary of its own, load it, and leave no file behind.
fn load_temporary(bytes: &[u8]) -> std::io::Result<(std::path::PathBuf, Loaded)> {
    use std::io::Write;
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let file_path = std::env::temp_dir().join(format!(
        "blindtext-diccionario-e2e-{}-{}-{}.tsv",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.as_nanos()),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let mut file_item = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&file_path)?;
    let removed = Removed(&file_path);
    file_item.write_all(bytes)?;
    drop(file_item);
    let loaded = infrastructure_speech::DataDictionary::load_data(removed.0).map_err(Into::into);
    drop(removed);
    Ok((file_path, loaded))
}

#[test]
fn a_dictionary_that_does_not_load_leaves_no_file() -> std::io::Result<()> {
    let (file_path, loaded) = load_temporary(b"\xff\xfe\tx\n")?;
    assert!(loaded.is_err());
    assert!(!file_path.exists());
    Ok(())
}

#[test]
fn loaded_dictionary_preserves_duplicate_silences_and_does_not_reserve_on_speech()
-> Result<(), Box<dyn std::error::Error>> {
    let (_, project_data) =
        load_temporary("C++\tce más más\nsilencio\t\nC++\tsegunda\nñ\teñe\n".as_bytes())?;
    let project_data = project_data?;
    let entries: Vec<_> = project_data
        .entries()
        .map(|(original, pronunciation)| DictionaryEntry {
            original,
            pronunciation,
        })
        .collect();
    assert_eq!(entries.len(), 4);
    let dictionary = PronunciationDictionary::new_item(&entries);
    let options = NormalizationOptions {
        dictionary_global: &dictionary,
        ..NormalizationOptions::default()
    };
    let mut destination = Destination {
        project_data: [0; 2048],
        used: 0,
    };
    let (_, positive_values) = count_reservations(|| black_box(vec![0_u8; 4096]));
    assert!(positive_values > 0);
    let (correct, reservations) = count_reservations(|| {
        let mut correct = project_data.entries().len() == 4;
        for _ in 0..1000 {
            destination.used = 0;
            correct &= normalize(black_box("C++ silencio ñ"), options, &mut destination).is_ok();
            correct &=
                &destination.project_data[..destination.used] == "ce más más  eñe".as_bytes();
        }
        correct
    });
    assert!(correct);
    assert_eq!(reservations, 0);
    Ok(())
}
