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
    pub(super) fn new() -> Self {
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
        text: &CStr,
        destination: &mut [u8],
        keep_going: &mut dyn FnMut() -> bool,
        execute: impl FnOnce(&mut [u8], &mut dyn FnMut() -> bool) -> Result<usize, ErrorEspeak>,
    ) -> Result<usize, ErrorEspeak> {
        let Some(word) = text.to_str().ok().filter(|word| {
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
            word: TextFixed::new(),
            ipa: TextFixed::new(),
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
        let mut cache = WordCache::new();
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
        let mut cache = WordCache::new();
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

    // Ask for a word whose pronunciation is its own text backwards, and count the native calls.
    fn ask(cache: &mut WordCache, word: &str, calls: &mut usize) -> String {
        let own: String = word.chars().rev().collect();
        let text = std::ffi::CString::new(word).unwrap();
        let mut destination = [0; 64];
        let length = cache
            .phonemize(&text, &mut destination, &mut || true, |bytes, _| {
                *calls += 1;
                bytes[..own.len()].copy_from_slice(own.as_bytes());
                Ok(own.len())
            })
            .unwrap();
        String::from_utf8(destination[..length].to_vec()).unwrap()
    }

    // Each word keeps its own pronunciation, and only the oldest ones make room.
    #[test]
    fn each_word_has_its_own_pronunciation() {
        let letters = ('a'..='z').chain('A'..='Z');
        let words: Vec<_> = letters.map(|last| format!("pa{last}")).collect();
        let (kept, more) = words.split_at(ENTRIES);
        let mut cache = WordCache::new();
        let mut calls = 0;
        for word in kept {
            ask(&mut cache, word, &mut calls);
        }
        let backwards = |word: &str| word.chars().rev().collect::<String>();
        for word in kept.iter().rev() {
            assert_eq!(ask(&mut cache, word, &mut calls), backwards(word));
        }
        assert_eq!(calls, ENTRIES);
        for word in &more[..2] {
            ask(&mut cache, word, &mut calls);
        }
        // what was not evicted is still there, and the two oldest ones are asked again
        for word in kept[2..].iter().chain(&more[..2]).rev() {
            assert_eq!(ask(&mut cache, word, &mut calls), backwards(word));
        }
        assert_eq!((calls, cache.entries.len()), (ENTRIES + 2, ENTRIES));
        for word in kept[..2].iter().rev() {
            assert_eq!(ask(&mut cache, word, &mut calls), backwards(word));
        }
        assert_eq!(calls, ENTRIES + 4);
    }
}
