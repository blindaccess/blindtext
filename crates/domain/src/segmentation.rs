//! Light lexical segmentation that keeps all the text and allocates no memory.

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
    spoken_text: &'a str,
    following: usize,
    value_type: TypeSegmentation,
    token: CacheToken,
}

impl<'a> Segmenter<'a> {
    fn new_item(spoken_text: &'a str, value_type: TypeSegmentation) -> Self {
        Self {
            spoken_text,
            following: 0,
            value_type,
            token: CacheToken::blank(),
        }
    }
}

impl<'a> Iterator for Segmenter<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<Self::Item> {
        if self.following >= self.spoken_text.len() {
            return None;
        }

        let startup_state = self.following;
        let mut token = self.token;
        for (item_index, character) in self.spoken_text[startup_state..].char_indices() {
            let item_position = startup_state + item_index;
            if is_separator(character, self.value_type) {
                if item_position >= token.end_point {
                    token = CacheToken::calculate(self.spoken_text, item_position);
                }
                if !is_decimal(self.spoken_text, item_position, character)
                    && !is_abbreviation_continued(self.spoken_text, item_position, character)
                    && !token.is_score_internal(item_position)
                    && is_point_final_or_following_of_space(
                        self.spoken_text,
                        item_position,
                        character,
                    )
                {
                    let mut end_point = item_position + character.len_utf8();
                    while let Some(following) = self.spoken_text[end_point..].chars().next() {
                        if is_separator(following, self.value_type) {
                            end_point += following.len_utf8();
                        } else {
                            break;
                        }
                    }
                    self.following = end_point;
                    self.token = token;
                    return Some(&self.spoken_text[startup_state..end_point]);
                }
            }
        }

        self.following = self.spoken_text.len();
        self.token = token;
        Some(&self.spoken_text[startup_state..])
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

    fn calculate(spoken_text: &str, item_position: usize) -> Self {
        let startup_state = spoken_text[..item_position]
            .char_indices()
            .rev()
            .find(|(_, character)| is_end_of_token(*character))
            .map_or(0, |(item_index, character)| {
                item_index + character.len_utf8()
            });

        let mut end_point = startup_state;
        let mut last_content = startup_state;
        for (comparative_relation, character) in spoken_text[startup_state..].char_indices() {
            if is_end_of_token(character) {
                break;
            }
            end_point = startup_state + comparative_relation + character.len_utf8();
            if !is_score(character) {
                last_content = end_point;
            }
        }

        let token = &spoken_text[startup_state..end_point];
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
pub fn sentences(spoken_text: &str) -> Segmenter<'_> {
    Segmenter::new_item(spoken_text, TypeSegmentation::Sentences)
}

/// Returns an iterator over sentence boundaries and at `,`, `;` and `:`.
#[must_use]
pub fn clauses(spoken_text: &str) -> Segmenter<'_> {
    Segmenter::new_item(spoken_text, TypeSegmentation::Clauses)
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
fn is_decimal(spoken_text: &str, item_position: usize, character: char) -> bool {
    if !matches!(character, '.' | ',' | ':') {
        return false;
    }
    let previous = spoken_text[..item_position].chars().next_back();
    let following = spoken_text[item_position + character.len_utf8()..]
        .chars()
        .next();
    previous.is_some_and(|input_value| input_value.is_ascii_digit())
        && following.is_some_and(|input_value| input_value.is_ascii_digit())
}

// A period between letters does not end a sentence.
fn is_point_final_or_following_of_space(
    spoken_text: &str,
    item_position: usize,
    character: char,
) -> bool {
    if character != '.' {
        return true;
    }
    spoken_text[item_position + character.len_utf8()..]
        .chars()
        .next()
        .is_none_or(char::is_whitespace)
}

fn is_abbreviation_continued(spoken_text: &str, item_position: usize, character: char) -> bool {
    if character != '.' {
        return false;
    }
    let startup_state = spoken_text[..item_position]
        .char_indices()
        .rev()
        .find(|(_, input_value)| !input_value.is_alphabetic())
        .map_or(0, |(item_index, input_value)| {
            item_index + input_value.len_utf8()
        });
    let lexical_item = &spoken_text[startup_state..item_position];
    if lexical_item.is_empty() {
        return false;
    }

    if is_title_or_abbreviation_of_name(lexical_item) {
        return true;
    }
    if !is_abbreviation_contextual(lexical_item) {
        return false;
    }

    spoken_text[item_position + 1..]
        .chars()
        .find(|input_value| !input_value.is_whitespace())
        .is_some_and(|input_value| input_value.is_lowercase() || input_value.is_ascii_digit())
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

fn start_segment_special(token: &str) -> Option<usize> {
    [
        start_schema_url(token),
        start_www(token),
        start_mail(token),
        start_path(token),
    ]
    .into_iter()
    .flatten()
    .min()
}

// Walks backward from `://` only over the characters allowed in an ASCII scheme.
fn start_schema_url(token: &str) -> Option<usize> {
    let bytes = token.as_bytes();
    let mut lookup = 0;
    while let Some(comparative_relation) = token[lookup..].find("://") {
        let two_points = lookup + comparative_relation;
        let mut startup_state = two_points;
        while startup_state > 0 && is_character_schema(bytes[startup_state - 1]) {
            startup_state -= 1;
        }
        if startup_state < two_points && bytes[startup_state].is_ascii_alphabetic() {
            return Some(startup_state);
        }
        lookup = two_points + 3;
        if lookup >= token.len() {
            break;
        }
    }
    None
}

fn is_character_schema(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'.' | b'-')
}

fn start_www(token: &str) -> Option<usize> {
    let bytes = token.as_bytes();
    bytes.windows(4).enumerate().find_map(|(item_index, pane)| {
        (pane.eq_ignore_ascii_case(b"www.")
            && (item_index == 0 || is_delimiter_special(bytes[item_index - 1])))
        .then_some(item_index)
    })
}

fn start_mail(token: &str) -> Option<usize> {
    let bytes = token.as_bytes();
    for (at_sign, byte) in bytes.iter().enumerate() {
        if *byte != b'@' {
            continue;
        }
        let mut startup_state = at_sign;
        while startup_state > 0 && is_character_local_mail(bytes[startup_state - 1]) {
            startup_state -= 1;
        }
        if startup_state == at_sign {
            continue;
        }
        let mut end_domain = at_sign + 1;
        let mut there_is_letter_or_digit = false;
        while end_domain < bytes.len()
            && (bytes[end_domain].is_ascii_alphanumeric()
                || matches!(bytes[end_domain], b'.' | b'-'))
        {
            there_is_letter_or_digit |= bytes[end_domain].is_ascii_alphanumeric();
            end_domain += 1;
        }
        if there_is_letter_or_digit {
            return Some(startup_state);
        }
    }
    None
}

fn is_character_local_mail(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'%' | b'+' | b'-')
}

fn start_path(token: &str) -> Option<usize> {
    let bytes = token.as_bytes();
    for item_index in 0..bytes.len() {
        let upper_bound = item_index == 0 || is_delimiter_special(bytes[item_index - 1]);
        if !upper_bound {
            continue;
        }
        if bytes[item_index] == b'/'
            || (item_index + 1 < bytes.len()
                && bytes[item_index] == b'.'
                && bytes[item_index + 1] == b'/')
            || (item_index + 2 < bytes.len()
                && bytes[item_index] == b'.'
                && bytes[item_index + 1] == b'.'
                && bytes[item_index + 2] == b'/')
            || (item_index + 1 < bytes.len()
                && bytes[item_index] == b'~'
                && bytes[item_index + 1] == b'/')
            || (item_index + 2 < bytes.len()
                && bytes[item_index].is_ascii_alphabetic()
                && bytes[item_index + 1] == b':'
                && matches!(bytes[item_index + 2], b'/' | b'\\'))
        {
            return Some(item_index);
        }
    }
    None
}

fn is_delimiter_special(byte: u8) -> bool {
    !byte.is_ascii_alphanumeric() && byte != b'_'
}

/// Iterator over borrowed partitions of an identifier.
///
/// Underscores come out as their own fragments; camelCase boundaries and changes between letters
/// and digits cut fragments. Acronyms are kept together up to the last uppercase letter:
/// `XMLParser` produces `XML` and `Parser`.
#[derive(Debug, Clone)]
pub struct PartitionsIdentifier<'a> {
    spoken_text: &'a str,
    following: usize,
}

impl<'a> Iterator for PartitionsIdentifier<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<Self::Item> {
        if self.following >= self.spoken_text.len() {
            return None;
        }

        let startup_state = self.following;
        let mut characters = self.spoken_text[startup_state..].char_indices().peekable();
        let (_, first_element) = characters.next()?;
        if first_element == '_' {
            self.following = startup_state + first_element.len_utf8();
            return Some(&self.spoken_text[startup_state..self.following]);
        }

        let mut previous = first_element;
        while let Some((comparative_relation, current_item)) = characters.next() {
            let item_position = startup_state + comparative_relation;
            let following = characters.peek().map(|(_, input_value)| *input_value);
            if current_item == '_' || there_is_change_of_word(previous, current_item, following) {
                self.following = item_position;
                return Some(&self.spoken_text[startup_state..item_position]);
            }
            previous = current_item;
        }

        self.following = self.spoken_text.len();
        Some(&self.spoken_text[startup_state..])
    }
}

/// Returns the partitions of an identifier without altering or copying its characters.
#[must_use]
pub fn partitions_identifier(spoken_text: &str) -> PartitionsIdentifier<'_> {
    PartitionsIdentifier {
        spoken_text,
        following: 0,
    }
}

fn there_is_change_of_word(previous: char, current_item: char, following: Option<char>) -> bool {
    (previous.is_lowercase() && current_item.is_uppercase())
        || (previous.is_uppercase()
            && current_item.is_uppercase()
            && following.is_some_and(char::is_lowercase))
        || (previous.is_alphabetic() && current_item.is_numeric())
        || (previous.is_numeric() && current_item.is_alphabetic())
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
        let spoken_text = "Dr. Pérez midió 3.14 m. Luego, revisó etc. después. ¡Listo 🦀!";
        let parts = sentences(spoken_text).collect::<Vec<_>>();
        assert_eq!(
            parts,
            [
                "Dr. Pérez midió 3.14 m.",
                " Luego, revisó etc. después.",
                " ¡Listo 🦀!"
            ]
        );
        assert_eq!(join_fragments(parts.iter().copied()), spoken_text);
    }

    #[test]
    fn keeps_internal_dots_in_names_and_reconstructs_unicode() {
        let spoken_text = "abrí main.rs y os.path.join y google.com. después seguí.";
        let parts = sentences(spoken_text).collect::<Vec<_>>();
        assert_eq!(
            parts,
            [
                "abrí main.rs y os.path.join y google.com.",
                " después seguí."
            ]
        );
        assert_eq!(join_fragments(parts.iter().copied()), spoken_text);
    }

    #[test]
    fn clauses_preserve_delimiters_and_reconstruct_original() {
        let spoken_text = "Hola, Ana; ¿probaste esto? Sí: funciona. 🦀";
        let parts = clauses(spoken_text).collect::<Vec<_>>();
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
        assert_eq!(join_fragments(parts.iter().copied()), spoken_text);
    }

    #[test]
    fn clauses_do_not_split_decimals_or_times() {
        let spoken_text = "El valor es 3,14; la hora, 12:30.";
        let parts = clauses(spoken_text).collect::<Vec<_>>();
        assert_eq!(parts, ["El valor es 3,14;", " la hora,", " 12:30."]);
        assert_eq!(join_fragments(parts.iter().copied()), spoken_text);
    }

    #[test]
    fn preserves_internal_punctuation_in_urls_emails_and_paths() {
        let spoken_text = "https://ejemplo.org/a.b?q=2. ana.perez@example.org. /tmp/archivo.v1.txt. C:\\datos\\a.b.";
        let parts = sentences(spoken_text).collect::<Vec<_>>();
        assert_eq!(parts.len(), 4);
        assert_eq!(join_fragments(parts.iter().copied()), spoken_text);
        assert!(parts[0].ends_with("q=2."));
        assert!(parts[1].ends_with("example.org."));
        assert!(parts[2].ends_with("v1.txt."));
        assert!(parts[3].ends_with("a.b."));
    }

    #[test]
    fn clauses_split_prefixes_before_url_email_and_path() {
        for (spoken_text, anticipated) in [
            ("hola,https://ejemplo.org", ["hola,", "https://ejemplo.org"]),
            ("hola,ana@example.org", ["hola,", "ana@example.org"]),
            ("hola,/tmp/archivo.v1.txt", ["hola,", "/tmp/archivo.v1.txt"]),
        ] {
            let parts = clauses(spoken_text).collect::<Vec<_>>();
            assert_eq!(parts, anticipated);
            assert_eq!(join_fragments(parts.iter().copied()), spoken_text);
        }
    }

    #[test]
    fn long_url_token_and_path_reconstruct_with_punctuation() {
        let url = format!("https://ejemplo.org/{}.", "a.b?c=1;".repeat(512));
        let file_path = format!("/{}.", "archivo.v2/".repeat(512));
        for spoken_text in [url, file_path] {
            let parts = sentences(&spoken_text).collect::<Vec<_>>();
            assert_eq!(parts.len(), 1);
            assert_eq!(join_fragments(parts.iter().copied()), spoken_text);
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
