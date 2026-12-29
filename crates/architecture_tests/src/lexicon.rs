//! splits the already clean code into words and symbols, noting each piece's line.

/// a piece of code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Element {
    /// consecutive letters, digits and underscores: identifiers, keywords and numbers.
    Word(String),
    /// the path separator `::`.
    TwoPoints,
    /// any other single symbol.
    Symbol(char),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub element: Element,
    /// line, starting at 1.
    pub text_line: usize,
    /// written as `r#name`, so it is never a keyword.
    pub is_raw: bool,
}

impl Token {
    /// `true` if it is exactly the word `spoken_text`.
    #[must_use]
    pub fn is_word(&self, spoken_text: &str) -> bool {
        matches!(&self.element, Element::Word(lexical_item) if lexical_item == spoken_text)
    }

    /// `true` if it is exactly that keyword, and not a raw identifier spelled like it.
    #[must_use]
    pub fn is_keyword(&self, keyword: &str) -> bool {
        !self.is_raw && self.is_word(keyword)
    }

    #[must_use]
    pub fn is_symbol(&self, symbol: char) -> bool {
        self.element == Element::Symbol(symbol)
    }

    #[must_use]
    pub fn is_two_points(&self) -> bool {
        self.element == Element::TwoPoints
    }
}

fn is_of_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// the length of the mark of `r#name`, which is the same word as `name`.
fn raw_prefix(code: &[char]) -> usize {
    match code {
        ['r', '#', next, ..] if is_of_word(*next) => 2,
        _ => 0,
    }
}

/// tokenizes code that has already gone through [`crate::cleaner::clean_up`].
#[must_use]
pub fn tokenize(code_clean: &str) -> Vec<Token> {
    let c: Vec<char> = code_clean.chars().collect();
    let mut tokens = Vec::new();
    let mut text_line = 1_usize;
    let mut i = 0;
    while i < c.len() {
        let current_item = c[i];
        if current_item == '\n' {
            text_line += 1;
            i += 1;
        } else if current_item.is_whitespace() {
            i += 1;
        } else if is_of_word(current_item) {
            let prefix = raw_prefix(&c[i..]);
            i += prefix;
            let startup_state = i;
            while i < c.len() && is_of_word(c[i]) {
                i += 1;
            }
            tokens.push(Token {
                element: Element::Word(c[startup_state..i].iter().collect()),
                text_line,
                is_raw: prefix > 0,
            });
        } else if current_item == ':' && c.get(i + 1) == Some(&':') {
            tokens.push(Token {
                element: Element::TwoPoints,
                text_line,
                is_raw: false,
            });
            i += 2;
        } else {
            tokens.push(Token {
                element: Element::Symbol(current_item),
                text_line,
                is_raw: false,
            });
            i += 1;
        }
    }
    tokens
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn lexical_item(spoken_text: &str, text_line: usize) -> Token {
        Token {
            element: Element::Word(spoken_text.to_owned()),
            text_line,
            is_raw: false,
        }
    }

    #[test]
    fn splits_words_paths_and_symbols() {
        let tokens = tokenize("use a::b;");
        assert_eq!(
            tokens,
            [
                lexical_item("use", 1),
                lexical_item("a", 1),
                Token {
                    element: Element::TwoPoints,
                    text_line: 1,
                    is_raw: false
                },
                lexical_item("b", 1),
                Token {
                    element: Element::Symbol(';'),
                    text_line: 1,
                    is_raw: false
                },
            ]
        );
    }

    #[test]
    fn a_raw_identifier_is_its_word() {
        let tokens = tokenize("use r#speech as r;");
        assert!(tokens[1].is_word("speech") && tokens[1].is_raw);
        assert_eq!(tokens[3], lexical_item("r", 1));
    }

    #[test]
    fn counts_lines_from_one() {
        let tokens = tokenize("a\n\n  b\nc");
        let line_count: Vec<_> = tokens.iter().map(|t| t.text_line).collect();
        assert_eq!(line_count, [1, 3, 4]);
    }

    #[test]
    fn a_single_colon_is_a_symbol() {
        let tokens = tokenize("x: T");
        assert!(tokens[1].is_symbol(':'));
        let tokens = tokenize("a:::b");
        assert!(tokens[1].is_two_points());
        assert!(tokens[2].is_symbol(':'));
    }

    #[test]
    fn unsafe_code_is_one_token_distinct_from_unsafe() {
        let tokens = tokenize("#![forbid(unsafe_code)] unsafe { }");
        assert!(tokens.iter().any(|t| t.is_word("unsafe_code")));
        assert_eq!(tokens.iter().filter(|t| t.is_word("unsafe")).count(), 1);
    }

    #[test]
    fn accents_and_enye_count_as_letters() {
        let tokens = tokenize("año");
        assert!(tokens[0].is_word("año"));
    }
}
