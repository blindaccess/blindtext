//! Light lexical segmentation that keeps all the text and allocates no memory.

mod special_tokens;

use special_tokens::start_segment_special;

/// Punctuation segmentation level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeSegmentation {
    Sentences,
    Clauses,
}

/// Iterator over borrowed fragments that keep the original separators.
///
/// Each fragment ends after a separator, and concatenating the fragments rebuilds the input text
/// exactly.
#[derive(Debug, Clone)]
pub struct Segmenter<'a> {
    text: &'a str,
    following: usize,
    value_type: TypeSegmentation,
    token: CacheToken,
}

impl<'a> Segmenter<'a> {
    fn new(text: &'a str, value_type: TypeSegmentation) -> Self {
        Self {
            text,
            following: 0,
            value_type,
            token: CacheToken::blank(),
        }
    }
}

impl Segmenter<'_> {
    /// Whether the separator at this place ends a fragment.
    fn is_cut(&self, token: CacheToken, position: usize, character: char) -> bool {
        !is_decimal(self.text, position, character)
            && !is_abbreviation_continued(self.text, position, character)
            && !token.is_score_internal(position)
            && is_point_final_or_following_of_space(self.text, position, character)
    }

    /// Where the separators that start at this place end.
    fn end_of_separators(&self, position: usize) -> usize {
        let rest = &self.text[position..];
        rest.find(|character| !is_separator(character, self.value_type))
            .map_or(self.text.len(), |length| position + length)
    }
}

impl<'a> Iterator for Segmenter<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<Self::Item> {
        let start = self.following;
        if start >= self.text.len() {
            return None;
        }

        let mut token = self.token;
        let mut end = self.text.len();
        for (offset, character) in self.text[start..].char_indices() {
            if !is_separator(character, self.value_type) {
                continue;
            }
            let position = start + offset;
            if position >= token.end_point {
                token = CacheToken::calculate(self.text, position);
            }
            if self.is_cut(token, position, character) {
                end = self.end_of_separators(position);
                break;
            }
        }

        self.following = end;
        self.token = token;
        Some(&self.text[start..end])
    }
}

/// Boundaries and properties of the current token, computed once per token.
#[derive(Debug, Clone, Copy)]
struct CacheToken {
    end_point: usize,
    start_special: Option<usize>,
    last_content: usize,
}

impl CacheToken {
    const fn blank() -> Self {
        Self {
            end_point: 0,
            start_special: None,
            last_content: 0,
        }
    }

    fn calculate(text: &str, item_position: usize) -> Self {
        let startup_state = text[..item_position]
            .char_indices()
            .rev()
            .find(|(_, character)| is_end_of_token(*character))
            .map_or(0, |(item_index, character)| {
                item_index + character.len_utf8()
            });

        let mut end_point = startup_state;
        let mut last_content = startup_state;
        for (comparative_relation, character) in text[startup_state..].char_indices() {
            if is_end_of_token(character) {
                break;
            }
            end_point = startup_state + comparative_relation + character.len_utf8();
            if !is_score(character) {
                last_content = end_point;
            }
        }

        let token = &text[startup_state..end_point];
        Self {
            end_point,
            start_special: start_segment_special(token)
                .map(|comparative_relation| startup_state + comparative_relation),
            last_content,
        }
    }

    const fn is_score_internal(self, item_position: usize) -> bool {
        match self.start_special {
            Some(startup_state) => {
                item_position >= startup_state && item_position < self.last_content
            }
            None => false,
        }
    }
}

/// Returns an iterator split at `.`, `!` and `?`, without cutting known abbreviations, decimals, or
/// the internal punctuation of recognizable URLs, emails and paths. As a precaution, a period only
/// ends a sentence at the end of the input or before a space; that is why periods between letters
/// in names like `main.rs` and `google.com` do not cut.
#[must_use]
pub fn sentences(text: &str) -> Segmenter<'_> {
    Segmenter::new(text, TypeSegmentation::Sentences)
}

/// Returns an iterator over sentence boundaries and at `,`, `;` and `:`.
#[must_use]
pub fn clauses(text: &str) -> Segmenter<'_> {
    Segmenter::new(text, TypeSegmentation::Clauses)
}

fn is_separator(character: char, value_type: TypeSegmentation) -> bool {
    match value_type {
        TypeSegmentation::Sentences => matches!(character, '.' | '!' | '?'),
        TypeSegmentation::Clauses => matches!(character, '.' | '!' | '?' | ';' | ':' | ','),
    }
}

fn is_score(character: char) -> bool {
    matches!(character, '.' | '!' | '?' | ';' | ':' | ',')
}

// Avoids numeric separators between ASCII digits, including decimal and time.
fn is_decimal(text: &str, item_position: usize, character: char) -> bool {
    if !matches!(character, '.' | ',' | ':') {
        return false;
    }
    let previous = text[..item_position].chars().next_back();
    let following = text[item_position + character.len_utf8()..].chars().next();
    previous.is_some_and(|neighbor| neighbor.is_ascii_digit())
        && following.is_some_and(|neighbor| neighbor.is_ascii_digit())
}

// A period between letters does not end a sentence.
fn is_point_final_or_following_of_space(text: &str, item_position: usize, character: char) -> bool {
    if character != '.' {
        return true;
    }
    text[item_position + character.len_utf8()..]
        .chars()
        .next()
        .is_none_or(char::is_whitespace)
}

fn is_abbreviation_continued(text: &str, item_position: usize, character: char) -> bool {
    if character != '.' {
        return false;
    }
    let startup_state = text[..item_position]
        .char_indices()
        .rev()
        .find(|(_, letter)| !letter.is_alphabetic())
        .map_or(0, |(item_index, letter)| item_index + letter.len_utf8());
    let lexical_item = &text[startup_state..item_position];
    if lexical_item.is_empty() {
        return false;
    }

    if is_title_or_abbreviation_of_name(lexical_item) {
        return true;
    }
    if !is_abbreviation_contextual(lexical_item) {
        return false;
    }

    text[item_position + 1..]
        .chars()
        .find(|letter| !letter.is_whitespace())
        .is_some_and(|letter| letter.is_lowercase() || letter.is_ascii_digit())
}

fn is_title_or_abbreviation_of_name(lexical_item: &str) -> bool {
    ["dr", "dra", "sr", "sra", "srta", "ud", "uds", "av"]
        .iter()
        .any(|abbreviation| lexical_item.eq_ignore_ascii_case(abbreviation))
        || matches!(lexical_item, "dña" | "Dña" | "DÑA")
}

fn is_abbreviation_contextual(lexical_item: &str) -> bool {
    ["etc", "aprox", "pag", "num", "nro", "tel", "p", "ej"]
        .iter()
        .any(|abbreviation| lexical_item.eq_ignore_ascii_case(abbreviation))
        || matches!(lexical_item, "pág" | "Pág" | "PÁG" | "núm" | "Núm" | "NÚM")
}

fn is_end_of_token(character: char) -> bool {
    character.is_whitespace()
        || matches!(
            character,
            '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '\'' | '"'
        )
}

/// Iterator over borrowed partitions of an identifier.
///
/// Underscores come out as their own fragments; camelCase boundaries and changes between letters
/// and digits cut fragments. Acronyms are kept together up to the last uppercase letter:
/// `XMLParser` produces `XML` and `Parser`.
#[derive(Debug, Clone)]
pub struct PartitionsIdentifier<'a> {
    text: &'a str,
    following: usize,
}

impl<'a> Iterator for PartitionsIdentifier<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<Self::Item> {
        if self.following >= self.text.len() {
            return None;
        }

        let startup_state = self.following;
        let mut characters = self.text[startup_state..].char_indices().peekable();
        let (_, first_element) = characters.next()?;
        if first_element == '_' {
            self.following = startup_state + first_element.len_utf8();
            return Some(&self.text[startup_state..self.following]);
        }

        let mut previous = first_element;
        while let Some((comparative_relation, character)) = characters.next() {
            let item_position = startup_state + comparative_relation;
            let following = characters.peek().map(|(_, next)| *next);
            if character == '_' || there_is_change_of_word(previous, character, following) {
                self.following = item_position;
                return Some(&self.text[startup_state..item_position]);
            }
            previous = character;
        }

        self.following = self.text.len();
        Some(&self.text[startup_state..])
    }
}

/// Returns the partitions of an identifier without altering or copying its characters.
#[must_use]
pub fn partitions_identifier(identifier: &str) -> PartitionsIdentifier<'_> {
    PartitionsIdentifier {
        text: identifier,
        following: 0,
    }
}

fn there_is_change_of_word(previous: char, character: char, following: Option<char>) -> bool {
    (previous.is_lowercase() && character.is_uppercase())
        || (previous.is_uppercase()
            && character.is_uppercase()
            && following.is_some_and(char::is_lowercase))
        || (previous.is_alphabetic() && character.is_numeric())
        || (previous.is_numeric() && character.is_alphabetic())
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]

    use super::{clauses, partitions_identifier, sentences};

    fn join_fragments<'a>(fragments: impl Iterator<Item = &'a str>) -> String {
        fragments.collect()
    }

    #[test]
    fn splits_sentences_with_decimal_abbreviations_and_unicode_without_text_loss() {
        let text = "Dr. Pérez midió 3.14 m. Luego, revisó etc. después. ¡Listo 🦀!";
        let parts = sentences(text).collect::<Vec<_>>();
        assert_eq!(
            parts,
            [
                "Dr. Pérez midió 3.14 m.",
                " Luego, revisó etc. después.",
                " ¡Listo 🦀!"
            ]
        );
        assert_eq!(join_fragments(parts.iter().copied()), text);
    }

    #[test]
    fn keeps_internal_dots_in_names_and_reconstructs_unicode() {
        let text = "abrí main.rs y os.path.join y google.com. después seguí.";
        let parts = sentences(text).collect::<Vec<_>>();
        assert_eq!(
            parts,
            [
                "abrí main.rs y os.path.join y google.com.",
                " después seguí."
            ]
        );
        assert_eq!(join_fragments(parts.iter().copied()), text);
    }

    #[test]
    fn clauses_preserve_delimiters_and_reconstruct_original() {
        let text = "Hola, Ana; ¿probaste esto? Sí: funciona. 🦀";
        let parts = clauses(text).collect::<Vec<_>>();
        assert_eq!(
            parts,
            [
                "Hola,",
                " Ana;",
                " ¿probaste esto?",
                " Sí:",
                " funciona.",
                " 🦀"
            ]
        );
        assert_eq!(join_fragments(parts.iter().copied()), text);
    }

    #[test]
    fn clauses_do_not_split_decimals_or_times() {
        let text = "El valor es 3,14; la hora, 12:30.";
        let parts = clauses(text).collect::<Vec<_>>();
        assert_eq!(parts, ["El valor es 3,14;", " la hora,", " 12:30."]);
        assert_eq!(join_fragments(parts.iter().copied()), text);
    }

    #[test]
    fn preserves_internal_punctuation_in_urls_emails_and_paths() {
        let text = "https://ejemplo.org/a.b?q=2. ana.perez@example.org. /tmp/archivo.v1.txt. C:\\datos\\a.b.";
        let parts = sentences(text).collect::<Vec<_>>();
        assert_eq!(parts.len(), 4);
        assert_eq!(join_fragments(parts.iter().copied()), text);
        assert!(parts[0].ends_with("q=2."));
        assert!(parts[1].ends_with("example.org."));
        assert!(parts[2].ends_with("v1.txt."));
        assert!(parts[3].ends_with("a.b."));
    }

    #[test]
    fn clauses_split_prefixes_before_url_email_and_path() {
        for (text, anticipated) in [
            ("hola,https://ejemplo.org", ["hola,", "https://ejemplo.org"]),
            ("hola,ana@example.org", ["hola,", "ana@example.org"]),
            ("hola,/tmp/archivo.v1.txt", ["hola,", "/tmp/archivo.v1.txt"]),
        ] {
            let parts = clauses(text).collect::<Vec<_>>();
            assert_eq!(parts, anticipated);
            assert_eq!(join_fragments(parts.iter().copied()), text);
        }
    }

    #[test]
    fn long_url_token_and_path_reconstruct_with_punctuation() {
        let url = format!("https://ejemplo.org/{}.", "a.b?c=1;".repeat(512));
        let path = format!("/{}.", "archivo.v2/".repeat(512));
        for text in [url, path] {
            let parts = sentences(&text).collect::<Vec<_>>();
            assert_eq!(parts.len(), 1);
            assert_eq!(join_fragments(parts.iter().copied()), text);
        }
    }

    #[test]
    fn splits_camel_snake_acronyms_and_digits_at_valid_unicode_offsets() {
        let identifier = "mañanaTarde_XMLParser_v2";
        let parts = partitions_identifier(identifier).collect::<Vec<_>>();
        assert_eq!(
            parts,
            ["mañana", "Tarde", "_", "XML", "Parser", "_", "v", "2"]
        );
        assert_eq!(join_fragments(parts.iter().copied()), identifier);
    }

    #[test]
    fn partitions_empty_text_without_emitting_fragments() {
        assert_eq!(sentences("").count(), 0);
        assert_eq!(clauses("").count(), 0);
        assert_eq!(partitions_identifier("").count(), 0);
    }
}
