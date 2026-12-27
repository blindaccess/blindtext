//! Pronunciation index prepared outside the speech path.

/// Exact substitution, case-sensitive and without recursive expansion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DictionaryEntry<'a> {
    pub original: &'a str,
    pub pronunciation: &'a str,
}

/// Owning index of borrowed references, without copying the content of the strings.
///
/// Built when configuring the reader; `buscar` neither reserves nor modifies the index. It does not
/// validate or trim keys or pronunciations: an empty pronunciation is valid.
#[derive(Debug, Clone, Default)]
pub struct PronunciationDictionary<'a> {
    entries: Vec<DictionaryEntry<'a>>,
}

impl<'a> PronunciationDictionary<'a> {
    /// Empty dictionary without reservations, suitable for initializing static storage.
    pub const EMPTY: Self = Self {
        entries: Vec::new(),
    };

    /// Copies the references and sorts them when configuring, outside the speech path.
    ///
    /// Reserves memory for the index and for the stable sort; for duplicate keys it keeps the first
    /// entry of the original sequence, even if its pronunciation is empty. Does not change case
    /// sensitivity nor normalize Unicode.
    #[must_use]
    pub fn new_item(entries: &[DictionaryEntry<'a>]) -> Self {
        let mut entries = entries.to_vec();
        entries.sort_by(|left, right| left.original.cmp(right.original));
        entries.dedup_by(|following, previous| following.original == previous.original);
        Self { entries }
    }

    /// Exact binary search, with lexicographic comparison of the UTF-8 keys.
    #[must_use]
    pub fn look_up(&self, original: &str) -> Option<&'a str> {
        self.entries
            .binary_search_by(|input_entry| input_entry.original.cmp(original))
            .ok()
            .map(|item_index| self.entries[item_index].pronunciation)
    }

    /// `true` if the index has no entries; an empty dictionary cannot substitute anything.
    #[must_use]
    pub const fn is_empty_value(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod test_suite {
    use super::{DictionaryEntry, PronunciationDictionary};

    #[test]
    fn stable_index_preserves_first_entry_and_empty_pronunciation() {
        let entries = [
            DictionaryEntry {
                original: "ñ",
                pronunciation: "primera",
            },
            DictionaryEntry {
                original: "C++",
                pronunciation: "ce más más",
            },
            DictionaryEntry {
                original: "ñ",
                pronunciation: "segunda",
            },
            DictionaryEntry {
                original: "silencio",
                pronunciation: "",
            },
            DictionaryEntry {
                original: "silencio",
                pronunciation: "segunda",
            },
            DictionaryEntry {
                original: "",
                pronunciation: "clave vacía",
            },
        ];
        let dictionary = PronunciationDictionary::new_item(&entries);
        assert_eq!(dictionary.look_up("ñ"), Some("primera"));
        assert_eq!(dictionary.look_up("C++"), Some("ce más más"));
        assert_eq!(dictionary.look_up("c++"), None);
        assert_eq!(dictionary.look_up("silencio"), Some(""));
        assert_eq!(dictionary.look_up(""), Some("clave vacía"));
        assert_eq!(dictionary.look_up("Ñ"), None);
        assert_eq!(PronunciationDictionary::EMPTY.look_up("ñ"), None);
        assert_eq!(PronunciationDictionary::default().look_up(""), None);
    }

    #[test]
    fn indexed_search_matches_linear_first_match_model() {
        // Enumerates all sequences of six keys over four alternatives; also checks each prefix, to
        // cover empties, different orders and duplicates.
        let key_codes = ["", "a", "A", "ñ🦀"];
        let pronunciations = ["primera", "", "tercera", "cuarta", "quinta", "sexta"];
        for seed in 0..4096_usize {
            let mut input_value = seed;
            let mut entries = Vec::new();
            for pronunciation in pronunciations {
                entries.push(DictionaryEntry {
                    original: key_codes[input_value % key_codes.len()],
                    pronunciation,
                });
                input_value /= key_codes.len();
            }
            for length in 0..=entries.len() {
                let source_versions = &entries[..length];
                let dictionary = PronunciationDictionary::new_item(source_versions);
                for search_query in key_codes.into_iter().chain(["ausente", "Ñ🦀"]) {
                    let anticipated = source_versions
                        .iter()
                        .find(|input_entry| input_entry.original == search_query)
                        .map(|input_entry| input_entry.pronunciation);
                    assert_eq!(
                        dictionary.look_up(search_query),
                        anticipated,
                        "semilla {seed}, largo {length}, clave {search_query:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn is_empty_distinguishes_empty_index() {
        assert!(PronunciationDictionary::EMPTY.is_empty_value());
        assert!(PronunciationDictionary::new_item(&[]).is_empty_value());
        let entries = [DictionaryEntry {
            original: "a",
            pronunciation: "b",
        }];
        assert!(!PronunciationDictionary::new_item(&entries).is_empty_value());
    }
}
