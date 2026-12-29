//! Bounded load of keys and lendable pronunciations, without depending on messages.

use std::collections::TryReserveError;
use std::io::{self, Read};
use std::ops::Range;
use std::path::Path;

const MAX_FILE: usize = 1024 * 1024;
const MAX_ENTRIES: usize = 4096;
const MAX_TOKEN: usize = 256;
const MAX_PRONUNCIATION: usize = 2048;

#[derive(Debug, thiserror::Error)]
pub enum ErrorLoadDictionary {
    #[error("voz.diccionario.io")]
    Io(#[source] io::Error),
    #[error("voz.diccionario.utf8")]
    Utf8,
    #[error("voz.diccionario.limite_archivo")]
    LimitFile,
    #[error("voz.diccionario.limite_entradas")]
    LimitEntries,
    #[error("voz.diccionario.linea_invalida({number})")]
    LineInvalidates { number: usize },
    #[error("voz.diccionario.reserva")]
    Reserve(#[source] TryReserveError),
}

#[derive(Debug)]
struct RangesInput {
    token: Range<usize>,
    pronunciation: Range<usize>,
}

/// Stores the UTF-8 content and ranges, with no self-referential references.
pub struct DataDictionary {
    contents_value: String,
    entries: Vec<RangesInput>,
}

impl DataDictionary {
    /// Loads at most one MiB plus one byte, to detect excess.
    /// # Errors
    /// Propagates invalid reading, encoding, limits or format. Do not use from audio.
    pub fn load_data(file_path: &Path) -> Result<Self, ErrorLoadDictionary> {
        let file_item = ffi_linux::open_regular(file_path).map_err(ErrorLoadDictionary::Io)?;
        let mut reading = file_item.take((MAX_FILE as u64) + 1);
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(MAX_FILE + 1)
            .map_err(ErrorLoadDictionary::Reserve)?;
        reading
            .read_to_end(&mut bytes)
            .map_err(ErrorLoadDictionary::Io)?;
        Self::from_bytes(bytes)
    }

    /// Parses bytes supplied by the caller; keeps the buffer when validating UTF-8.
    /// # Errors
    /// Rejects excess, invalid UTF-8, NUL and ambiguous lines, without publishing a partial load.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, ErrorLoadDictionary> {
        if bytes.len() > MAX_FILE {
            return Err(ErrorLoadDictionary::LimitFile);
        }
        let contents_value = String::from_utf8(bytes).map_err(|_| ErrorLoadDictionary::Utf8)?;
        let mut entries = Vec::new();
        entries
            .try_reserve_exact(MAX_ENTRIES)
            .map_err(ErrorLoadDictionary::Reserve)?;
        let mut start = 0;
        for (index, section) in contents_value.split_inclusive('\n').enumerate() {
            let line = section.strip_suffix('\n').unwrap_or(section);
            let line = line.strip_suffix('\r').unwrap_or(line);
            if !line.is_empty() {
                let number = index + 1;
                let entry =
                    entry_of(line, start).ok_or(ErrorLoadDictionary::LineInvalidates { number })?;
                if entries.len() == MAX_ENTRIES {
                    return Err(ErrorLoadDictionary::LimitEntries);
                }
                entries.push(entry);
            }
            start += section.len();
        }
        Ok(Self {
            contents_value,
            entries,
        })
    }

    /// Returns the original bytes of the file, including separators and empty lines.
    #[must_use]
    pub fn length_bytes(&self) -> usize {
        self.contents_value.len()
    }

    /// Delivers borrowed pairs in file order, without sorting or reserving.
    pub fn entries(&self) -> impl ExactSizeIterator<Item = (&str, &str)> + '_ {
        self.entries.iter().map(|ranges| {
            (
                &self.contents_value[ranges.token.clone()],
                &self.contents_value[ranges.pronunciation.clone()],
            )
        })
    }
}

// Find the word and its pronunciation in a line that begins at this byte of the file.
fn entry_of(line: &str, start: usize) -> Option<RangesInput> {
    let (token, pronunciation) = line.split_once('\t')?;
    let is_valid = !line.contains(['\r', '\0'])
        && !pronunciation.contains('\t')
        && !token.is_empty()
        && token.len() <= MAX_TOKEN
        && !token.chars().any(char::is_whitespace)
        && pronunciation.len() <= MAX_PRONUNCIATION;
    let end_token = start + token.len();
    is_valid.then_some(RangesInput {
        token: start..end_token,
        pronunciation: end_token + 1..start + line.len(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::{DataDictionary, ErrorLoadDictionary, MAX_ENTRIES, MAX_FILE};
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn parses_crlf_blank_lines_empty_pronunciations_and_duplicates_in_order() {
        let project_data =
            DataDictionary::from_bytes(b"uno\tprimero\r\n\r\ndos\t\r\nuno\tsegundo\n".to_vec())
                .unwrap();
        let entries: Vec<_> = project_data.entries().collect();
        assert_eq!(
            entries,
            [("uno", "primero"), ("dos", ""), ("uno", "segundo")]
        );
    }

    #[test]
    fn rejects_ambiguous_format_and_nul_and_reports_empty_line() {
        for (bytes, expected_item) in [
            (b"bien\tok\nmal\tuno\tdos".as_slice(), 2),
            (b"a b\tx".as_slice(), 1),
            (b"\tx".as_slice(), 1),
            (b"a\tx\0y".as_slice(), 1),
        ] {
            assert!(matches!(DataDictionary::from_bytes(bytes.to_vec()),
                Err(ErrorLoadDictionary::LineInvalidates { number }) if number == expected_item));
        }
        assert!(matches!(
            DataDictionary::from_bytes(vec![0xff]),
            Err(ErrorLoadDictionary::Utf8)
        ));
    }

    #[test]
    fn limits_dictionary_file_entries_token_and_pronunciation() {
        assert!(matches!(
            DataDictionary::from_bytes(vec![b'a'; MAX_FILE + 1]),
            Err(ErrorLoadDictionary::LimitFile)
        ));
        let many = (0..=MAX_ENTRIES).map(|_| "a\tb\n").collect::<String>();
        assert!(matches!(
            DataDictionary::from_bytes(many.into_bytes()),
            Err(ErrorLoadDictionary::LimitEntries)
        ));
        let token_long = format!("{}\tx", "a".repeat(257));
        let pronunciation_long = format!("a\t{}", "x".repeat(2049));
        for text_line in [token_long, pronunciation_long] {
            assert!(matches!(
                DataDictionary::from_bytes(text_line.into_bytes()),
                Err(ErrorLoadDictionary::LineInvalidates { number: 1 })
            ));
        }
    }

    #[test]
    fn loads_from_temporary_file() {
        let seal = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let file_path = std::env::temp_dir().join(format!(
            "blindtext-diccionario-{}-{seal}.tsv",
            std::process::id()
        ));
        let mut file_item = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&file_path)
            .unwrap();
        file_item.write_all("hola\tóla\r\n".as_bytes()).unwrap();
        drop(file_item);
        let project_data = DataDictionary::load_data(&file_path).unwrap();
        assert_eq!(
            project_data.entries().collect::<Vec<_>>(),
            [("hola", "óla")]
        );
        std::fs::remove_file(file_path).unwrap();
    }
}
