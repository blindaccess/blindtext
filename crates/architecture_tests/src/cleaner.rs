//! Rust source cleaner: erases comments, strings and characters so that searches cover only code.
//!
//! each erased character is replaced by a space and line breaks are kept, so the result's lines
//! match the original's.

fn is_identifier(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn begins_with(c: &[char], i: usize, pattern: &str) -> bool {
    pattern
        .chars()
        .enumerate()
        .all(|(k, anticipated)| c.get(i + k) == Some(&anticipated))
}

/// `//` up to the end of the line, not including the line break.
fn end_comment_of_line(c: &[char], i: usize) -> usize {
    c[i..]
        .iter()
        .position(|&x| x == '\n')
        .map_or(c.len(), |p| i + p)
}

/// `/* ... */` with nesting. If it does not close, it runs to the end.
fn end_comment_of_block(c: &[char], i: usize) -> usize {
    let mut j = i + 2;
    let mut depth = 1_usize;
    while j < c.len() {
        if begins_with(c, j, "/*") {
            depth += 1;
            j += 2;
        } else if begins_with(c, j, "*/") {
            depth -= 1;
            j += 2;
            if depth == 0 {
                return j;
            }
        } else {
            j += 1;
        }
    }
    c.len()
}

/// normal string opening at `c[i] == '"'`, with escapes. If it does not close, it runs to the end.
fn end_string(c: &[char], i: usize) -> usize {
    let mut j = i + 1;
    while j < c.len() {
        match c[j] {
            '\\' => j += 2,
            '"' => return j + 1,
            _ => j += 1,
        }
    }
    c.len()
}

/// whether the `r` of a raw string can be here: it is not the end of an identifier, and `b` and `c`
/// before it are prefixes.
fn starts_word_r(c: &[char], i: usize) -> bool {
    c[i] == 'r'
        && match i.checked_sub(1).map(|k| c[k]) {
            None => true,
            Some('b' | 'c') => i < 2 || !is_identifier(c[i - 2]),
            Some(previous) => !is_identifier(previous),
        }
}

/// raw string `r"..."`, `r#"..."#`, and the byte or C strings (`br`, `cr`), which start at the `r`.
fn end_string_raw(c: &[char], i: usize) -> Option<usize> {
    if !starts_word_r(c, i) {
        return None;
    }
    let mut j = i + 1;
    let mut hash_marks = 0_usize;
    while c.get(j) == Some(&'#') {
        hash_marks += 1;
        j += 1;
    }
    if c.get(j) != Some(&'"') {
        return None; // `r#tipo` is a raw identifier
    }
    j += 1;
    while j < c.len() {
        if c[j] == '"' && (1..=hash_marks).all(|k| c.get(j + k) == Some(&'#')) {
            return Some(j + 1 + hash_marks);
        }
        j += 1;
    }
    Some(c.len())
}

/// character literal opening at `c[i] == '\''`. If it is a lifetime or a label (`'a`), `None`.
fn end_character(c: &[char], i: usize) -> Option<usize> {
    let following = *c.get(i + 1)?;
    if following == '\\' {
        // escape: the escaped character is skipped and the closing quote is searched for on the
        // same line
        let mut j = i + 3;
        while j < c.len() && c[j] != '\'' && c[j] != '\n' {
            j += 1;
        }
        return (c.get(j) == Some(&'\'')).then_some(j + 1);
    }
    // `'x'` with a single character between quotes; `'a ` or `'static` do not close and are
    // lifetimes
    (following != '\'' && following != '\n' && c.get(i + 2) == Some(&'\'')).then_some(i + 3)
}

/// end of the comment or literal starting at `i`, or `None` if there is code at `i`.
fn end_of_deletable(c: &[char], i: usize) -> Option<usize> {
    if begins_with(c, i, "//") {
        Some(end_comment_of_line(c, i))
    } else if begins_with(c, i, "/*") {
        Some(end_comment_of_block(c, i))
    } else if let Some(end_point) = end_string_raw(c, i) {
        Some(end_point)
    } else if c[i] == '"' {
        Some(end_string(c, i))
    } else if c[i] == '\'' {
        end_character(c, i)
    } else {
        None
    }
}

/// returns the code without line or block comments (nested), normal and raw strings, or character
/// literals. Lifetimes such as `'a` are kept.
#[must_use]
pub fn clean_up(source_code: &str) -> String {
    let c: Vec<char> = source_code.chars().collect();
    let mut output_result = String::with_capacity(source_code.len());
    let mut i = 0;
    while i < c.len() {
        if let Some(end_point) = end_of_deletable(&c, i) {
            let end_point = end_point.min(c.len());
            output_result.extend(
                c[i..end_point]
                    .iter()
                    .map(|&x| if x == '\n' { '\n' } else { ' ' }),
            );
            i = end_point;
        } else {
            output_result.push(c[i]);
            i += 1;
        }
    }
    output_result
}

#[cfg(test)]
mod test_suite {
    use super::*;

    /// compares without spaces, so as not to depend on how many the erasure leaves.
    fn dense(source_code: &str) -> String {
        clean_up(source_code)
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect()
    }

    #[test]
    fn code_without_deletions_remains_unchanged() {
        let source_code = "fn main() {\n    let x = 1;\n}\n";
        assert_eq!(clean_up(source_code), source_code);
    }

    #[test]
    fn removes_line_and_documentation_comments() {
        assert_eq!(dense("let a = 1; // unsafe\nlet b;"), "leta=1;letb;");
        assert_eq!(dense("/// unsafe en doc\nfn f() {}"), "fnf(){}");
        assert_eq!(dense("//! unsafe interno\nfn f() {}"), "fnf(){}");
    }

    #[test]
    fn line_comment_ends_at_newline() {
        assert_eq!(clean_up("a // x\nb"), "a     \nb");
    }

    #[test]
    fn removes_block_comments() {
        assert_eq!(dense("a /* unsafe */ b"), "ab");
        assert_eq!(dense("a /** doc unsafe */ b"), "ab");
    }

    #[test]
    fn block_comments_can_nest() {
        assert_eq!(dense("a /* uno /* dos unsafe */ aun comentario */ b"), "ab");
        assert_eq!(dense("a /* /* /* */ */ */ b"), "ab");
    }

    #[test]
    fn unterminated_block_comment_runs_to_end_of_file() {
        assert_eq!(dense("a /* unsafe\nsigue"), "a");
    }

    #[test]
    fn strings_inside_comments_are_not_interpreted() {
        // the quote inside the comment does not open a string
        assert_eq!(dense("/* una \" comilla */ unsafe"), "unsafe");
        assert_eq!(dense("// una \" comilla\nunsafe"), "unsafe");
    }

    #[test]
    fn removes_regular_strings() {
        assert_eq!(dense(r#"let s = "unsafe";"#), "lets=;");
    }

    #[test]
    fn strings_preserve_escape_sequences() {
        assert_eq!(
            dense(r#"let s = "a \" unsafe \" b"; unsafe"#),
            "lets=;unsafe"
        );
        assert_eq!(dense(r#"let s = "barra \\"; unsafe"#), "lets=;unsafe");
    }

    #[test]
    fn strings_can_span_multiple_lines() {
        assert_eq!(clean_up("\"a\nunsafe\"\nx"), "  \n       \nx");
    }

    #[test]
    fn strings_do_not_contain_comments() {
        assert_eq!(dense(r#"let s = "http://x"; unsafe"#), "lets=;unsafe");
        assert_eq!(dense(r#"let s = "/* no cierra"; unsafe"#), "lets=;unsafe");
    }

    #[test]
    fn removes_raw_strings_without_hashes() {
        assert_eq!(dense(r#"let s = r"unsafe \"; x"#), "lets=;x");
    }

    #[test]
    fn raw_strings_with_hashes_and_quotes_are_removed() {
        assert_eq!(dense(r##"let s = r#"dice "unsafe" ok"#; x"##), "lets=;x");
        assert_eq!(dense(r###"let s = r##"a "# unsafe "## b"###), "lets=b");
    }

    #[test]
    fn removes_byte_and_c_strings() {
        assert_eq!(dense(r#"let a = b"unsafe";"#), "leta=b;");
        assert_eq!(dense(r##"let a = br#"unsafe"#;"##), "leta=b;");
        assert_eq!(dense(r#"let a = c"unsafe";"#), "leta=c;");
    }

    #[test]
    fn raw_identifier_is_not_raw_string() {
        assert_eq!(dense("let r#tipo = 1; unsafe"), "letr#tipo=1;unsafe");
    }

    #[test]
    fn variable_ending_in_r_does_not_start_raw_string() {
        // `ur` ends in r; what follows is a normal string
        assert_eq!(dense(r#"f(ur, "x"); unsafe"#), "f(ur,);unsafe");
    }

    #[test]
    fn removes_character_literals() {
        assert_eq!(dense("let c = 'u'; unsafe"), "letc=;unsafe");
        assert_eq!(dense("let c = b'x';"), "letc=b;");
    }

    #[test]
    fn quotes_and_backslashes_do_not_confuse_character_parser() {
        assert_eq!(dense(r#"let c = '"'; unsafe"#), "letc=;unsafe");
        assert_eq!(dense(r"let c = '\''; unsafe"), "letc=;unsafe");
        assert_eq!(dense(r"let c = '\\'; unsafe"), "letc=;unsafe");
        assert_eq!(dense(r"let c = '\n'; unsafe"), "letc=;unsafe");
        assert_eq!(dense(r"let c = '\u{1F600}'; unsafe"), "letc=;unsafe");
        assert_eq!(
            dense("let c = '/'; let d = '*'; unsafe"),
            "letc=;letd=;unsafe"
        );
    }

    #[test]
    fn non_ascii_characters_are_erased() {
        assert_eq!(dense("let c = 'ñ'; let d = '😀'; x"), "letc=;letd=;x");
    }

    #[test]
    fn preserves_lifetimes() {
        assert_eq!(
            dense("fn f<'a>(x: &'a str) -> &'a str { x }"),
            "fnf<'a>(x:&'astr)->&'astr{x}"
        );
        assert_eq!(
            dense("struct S<'a, 'b> { x: &'static str }"),
            "structS<'a,'b>{x:&'staticstr}"
        );
        assert_eq!(dense("impl<'a> T for &'a U {}"), "impl<'a>Tfor&'aU{}");
    }

    #[test]
    fn lifetime_does_not_consume_following_code() {
        // if `'a` were taken as a character, everything up to the next quote would be erased
        let source_code = "fn f<'a>(x: &'a str) { unsafe { g() } }";
        assert!(clean_up(source_code).contains("unsafe"));
    }

    #[test]
    fn loop_labels_are_preserved() {
        assert_eq!(
            dense("'externo: loop { break 'externo; }"),
            "'externo:loop{break'externo;}"
        );
    }

    #[test]
    fn lifetime_and_character_on_same_line() {
        assert_eq!(
            dense("fn f<'a>(x: &'a str) { let c = 'z'; unsafe }"),
            "fnf<'a>(x:&'astr){letc=;unsafe}"
        );
    }

    #[test]
    fn single_quote_inside_string_does_not_start_character_literal() {
        assert_eq!(dense(r#"let s = "it's"; unsafe"#), "lets=;unsafe");
    }

    #[test]
    fn preserves_character_and_line_counts() {
        let source_code = "a /* x\ny */ b\n\"s\nt\" c // z\n'q' d\n";
        let clean = clean_up(source_code);
        assert_eq!(clean.chars().count(), source_code.chars().count());
        assert_eq!(
            clean.matches('\n').count(),
            source_code.matches('\n').count()
        );
    }

    #[test]
    fn empty_text_returns_empty_text() {
        assert_eq!(clean_up(""), "");
    }

    #[test]
    fn unterminated_constructs_do_not_panic() {
        for source_code in [
            "\"sin cerrar",
            "r#\"sin cerrar",
            "'",
            "'\\",
            "/*",
            "//",
            "r",
            "r#",
            "b'",
        ] {
            let _ = clean_up(source_code);
        }
    }
}
