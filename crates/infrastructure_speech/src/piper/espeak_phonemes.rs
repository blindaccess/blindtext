//! Prepares per-clause IPA for the Piper phoneme table.

use unicode_normalization::UnicodeNormalization;

// Pause, intonation and clause type fields of eSpeak NG 1.52.
const MASK_PAUSE: i32 = 0x0000_0fff;
const MASK_INTONATION: i32 = 0x0000_7000;
const MASK_TYPE: i32 = 0x000f_0000;
const COMMA: i32 = 0x0000_1000;
const QUESTION: i32 = 0x0000_2000;
const EXCLAMATION: i32 = 0x0000_3000;
const CUTOFF_TECHNICAL: i32 = 0x0000_4000;
const SENTENCE: i32 = 0x0008_0000;
const END_OF_INPUT: i32 = 0x0009_0000;
const PAUSE_OF_SEMICOLON: i32 = 30;

/// IPA and punctuation in NFD, with the sentence boundary detected by eSpeak.
#[derive(Debug, PartialEq, Eq)]
pub struct ClausePiper {
    pub phonemes: String,
    pub end_sentence: bool,
}

/// A mark the model cannot represent without changing its meaning.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ErrorClausePiper {
    #[error("piper.etiqueta_idioma_invalida")]
    LabelInvalidates,
}

/// Adapts the IPA output without eSpeak separators. The sentence closes when the boundary marked by
/// eSpeak is received. The encoder validates the voice's table.
///
/// # Errors
/// Rejects truncated or invalid language tags.
pub fn adapt_clause_espeak(ipa: &str, terminator: i32) -> Result<ClausePiper, ErrorClausePiper> {
    let mut clean = String::with_capacity(ipa.len());
    let mut phonemes = String::new();
    let end_sentence = adapt_in(ipa, terminator, &mut clean, &mut phonemes)?;
    Ok(ClausePiper {
        phonemes,
        end_sentence,
    })
}

/// Reuses work areas to prepare a full clause in NFD.
pub(crate) fn adapt_in(
    ipa: &str,
    terminator: i32,
    clean: &mut String,
    phonemes: &mut String,
) -> Result<bool, ErrorClausePiper> {
    clean.clear();
    phonemes.clear();
    let (score, end_sentence) = prepare_terminator(terminator);
    remove_labels(ipa, clean)?;
    clean.push_str(score);
    phonemes.extend(clean.nfd());
    Ok(end_sentence)
}

// Choose the mark of any terminator, because rejecting one would silence the whole phrase.
const fn prepare_terminator(terminator: i32) -> (&'static str, bool) {
    if terminator & SENTENCE != 0 {
        (mark_of_sentence(terminator), true)
    } else {
        (mark_of_clause(terminator), false)
    }
}

// The mark that closes a sentence; the end of the input adds none.
const fn mark_of_sentence(terminator: i32) -> &'static str {
    match terminator & MASK_INTONATION {
        QUESTION => "?",
        EXCLAMATION => "!",
        _ if terminator & MASK_TYPE == END_OF_INPUT => "",
        _ => ".",
    }
}

// The mark between two clauses of a sentence.
const fn mark_of_clause(terminator: i32) -> &'static str {
    let long = terminator & MASK_PAUSE >= PAUSE_OF_SEMICOLON;
    match (terminator & MASK_INTONATION, long) {
        // eSpeak splits a very long clause, almost always between words.
        (CUTOFF_TECHNICAL, _) => " ",
        (COMMA, true) => "; ",
        (_, true) => ": ",
        (_, false) => ", ",
    }
}

fn remove_labels(mut ipa: &str, outcome: &mut String) -> Result<(), ErrorClausePiper> {
    while let Some((spoken_text, remainder)) = ipa.split_once('(') {
        if spoken_text.contains(')') {
            return Err(ErrorClausePiper::LabelInvalidates);
        }
        let (accessible_label, following) = remainder
            .split_once(')')
            .ok_or(ErrorClausePiper::LabelInvalidates)?;
        if !label_validates(accessible_label) {
            return Err(ErrorClausePiper::LabelInvalidates);
        }
        outcome.push_str(spoken_text);
        ipa = following;
    }
    if ipa.contains(')') {
        return Err(ErrorClausePiper::LabelInvalidates);
    }
    outcome.push_str(ipa);
    Ok(())
}

fn label_validates(accessible_label: &str) -> bool {
    accessible_label
        .split('-')
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    #[test]
    fn preserves_nfd_accent_and_clause_punctuation() {
        let clause = adapt_clause_espeak("ˈõ(en)tʃ(es-419)", 0x0004_1014).unwrap();
        assert_eq!(clause.phonemes, "ˈo\u{303}tʃ, ");
        assert!(!clause.end_sentence);
        let clause = adapt_clause_espeak("sˈi", 0x0048_2028).unwrap();
        assert_eq!(clause.phonemes, "sˈi?");
        assert!(clause.end_sentence);
    }

    #[test]
    fn reuses_areas_and_matches_public_api() {
        let mut clean = String::new();
        let mut output_result = String::new();
        for (ipa, terminator) in [
            ("á(en)õ", 0x0004_1014),
            ("(es-419)é", 0x0008_2028),
            ("a", 0x0009_0028),
        ] {
            let expected_item = adapt_clause_espeak(ipa, terminator).unwrap();
            let end_point = adapt_in(ipa, terminator, &mut clean, &mut output_result).unwrap();
            assert_eq!(output_result, expected_item.phonemes);
            assert_eq!(end_point, expected_item.end_sentence);
        }
        assert_eq!(
            adapt_in("(incompleta", 0x0008_0028, &mut clean, &mut output_result),
            Err(ErrorClausePiper::LabelInvalidates)
        );
        adapt_in("é", 0x0009_0028, &mut clean, &mut output_result).unwrap();
        assert_eq!(output_result, "e\u{301}");
    }

    #[test]
    fn distinguishes_end_of_input_from_unsigned_cutoffs() {
        let cut = adapt_clause_espeak("palˈaβɾa", 0x0000_4000).unwrap();
        assert_eq!(cut.phonemes, "palˈaβɾa ");
        assert!(!cut.end_sentence);

        let last_item = adapt_clause_espeak("ˈa", 0x0009_0028).unwrap();
        assert_eq!(last_item.phonemes, "ˈa");
        assert!(last_item.end_sentence);
    }

    // The marks of eSpeak's ellipsis, dash, short comma, paragraph and long pause.
    #[test]
    fn every_terminator_has_a_mark() {
        for (terminator, expected, end) in [
            (0x0024_901e, "sˈi; ", false),
            (0x0004_1004, "sˈi, ", false),
            (0x0004_0004, "sˈi, ", false),
            (0x0004_001e, "sˈi: ", false),
            (0x0008_0046, "sˈi.", true),
            (0x0088_2028, "sˈi?", true),
            (0x0008_302d, "sˈi!", true),
        ] {
            let clause = adapt_clause_espeak("sˈi", terminator).unwrap();
            assert_eq!(clause.phonemes, expected, "{terminator:#x}");
            assert_eq!(clause.end_sentence, end, "{terminator:#x}");
        }
    }

    #[test]
    fn rejects_damaged_labels() {
        for accessible_label in ["(incompleta", ")", "()", "(en-é)", "(en-)"] {
            assert_eq!(
                adapt_clause_espeak(accessible_label, 0x0008_0028),
                Err(ErrorClausePiper::LabelInvalidates)
            );
        }
    }
}
