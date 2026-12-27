//! Keep isolated Daniela words on the phonemizer thread.

use std::ffi::CStr;
use std::fmt::Write as _;

use domain::TextFixed;
use ffi_espeak::ErrorEspeak;

const ENTRIES: usize = 32;
const TEXT_MAXIMUM: usize = 96;
const IPA_MAX: usize = 256;

// Keep the exact spelling and the complete adapted pronunciation together.
struct Entry {
    word: TextFixed<TEXT_MAXIMUM>,
    ipa: TextFixed<IPA_MAX>,
}

// The worker owns all entries and replaces the oldest on overflow.
pub(super) struct WordCache {
    entries: Vec<Entry>,
    following: usize,
}

impl WordCache {
    // Reserve the entire cache before processing requests.
    pub(super) fn new_instance() -> Self {
        Self {
            entries: Vec::with_capacity(ENTRIES),
            following: 0,
        }
    }

    // Discard pronunciations when engine settings change.
    pub(super) fn invalidate(&mut self) {
        self.entries.clear();
        self.following = 0;
    }

    // Preserve phrase context and skip keys that would need truncation.
    pub(super) fn phonemize(
        &mut self,
        spoken_text: &CStr,
        destination: &mut [u8],
        keep_going: &mut dyn FnMut() -> bool,
        execute: impl FnOnce(&mut [u8], &mut dyn FnMut() -> bool) -> Result<usize, ErrorEspeak>,
    ) -> Result<usize, ErrorEspeak> {
        let Some(word) = spoken_text.to_str().ok().filter(|word| {
            word.len() <= TEXT_MAXIMUM
                && word.chars().nth(1).is_some()
                && word.chars().all(char::is_alphabetic)
        }) else {
            return execute(destination, keep_going);
        };
        if let Some(entry) = self
            .entries
            .iter()
            .find(|entry| entry.word.as_str() == word)
        {
            let bytes = entry.ipa.as_str().as_bytes();
            let output = destination
                .get_mut(..bytes.len())
                .ok_or(ErrorEspeak::PhonemesInvalid)?;
            output.copy_from_slice(bytes);
            return Ok(bytes.len());
        }
        let length = execute(destination, keep_going)?;
        if length > 0
            && length <= IPA_MAX
            && keep_going()
            && let Some(bytes) = destination.get(..length)
            && let Ok(ipa) = std::str::from_utf8(bytes)
        {
            self.remember(word, ipa);
        }
        Ok(length)
    }

    // Only complete words and complete IPA reach this bounded store.
    fn remember(&mut self, word: &str, ipa: &str) {
        let mut entry = Entry {
            word: TextFixed::new_item(),
            ipa: TextFixed::new_item(),
        };
        let _ = entry.word.write_str(word);
        let _ = entry.ipa.write_str(ipa);
        if self.entries.len() < ENTRIES {
            self.entries.push(entry);
        } else {
            self.entries[self.following] = entry;
            self.following = (self.following + 1) % ENTRIES;
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // Count native calls while checking each returned byte.
    #[test]
    fn reuses_only_exact_words() {
        let mut cache = WordCache::new_instance();
        let mut calls = 0;
        let mut destination = [0; 12];
        for word in [
            c"árbol",
            c"árbol",
            c"Árbol",
            c"dos palabras",
            c"dos palabras",
            c"árbol.",
        ] {
            destination.fill(0);
            let outcome = cache.phonemize(word, &mut destination, &mut || true, |bytes, _| {
                calls += 1;
                bytes[..3].copy_from_slice(b"ipa");
                Ok(3)
            });
            assert!(matches!(outcome, Ok(3)));
            assert_eq!(&destination[..3], b"ipa");
        }
        assert_eq!(calls, 5);
        cache.invalidate();
        assert!(cache.entries.is_empty());
    }

    // A cancelled result, an error or a long pronunciation must never be reused.
    #[test]
    fn skips_incomplete_pronunciations() {
        let mut cache = WordCache::new_instance();
        let mut destination = [b'x'; IPA_MAX + 1];
        let _ = cache.phonemize(c"uno", &mut destination, &mut || false, |_, _| Ok(1));
        let _ = cache.phonemize(c"dos", &mut destination, &mut || true, |_, _| {
            Err(ErrorEspeak::PhonemesInvalid)
        });
        let _ = cache.phonemize(c"tres", &mut destination, &mut || true, |bytes, _| {
            Ok(bytes.len())
        });
        assert!(cache.entries.is_empty());
    }

    // Replacement must preserve the most recent distinct words.
    #[test]
    fn bounds_word_storage() {
        let mut cache = WordCache::new_instance();
        cache.remember("first", "a");
        for index in 1..=ENTRIES {
            cache.remember(&index.to_string(), "b");
        }
        assert_eq!(cache.entries.len(), ENTRIES);
        assert!(cache.entries.iter().all(|entry| entry.ipa.as_str() == "b"));
    }
}
