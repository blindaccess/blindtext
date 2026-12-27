//! Finds the fields of a report line, in text or in json, as they were written.

use std::borrow::Cow;
use std::str::Chars;

/// The value of a field, without its quotes.
pub(super) fn data_field<'a>(line: &'a str, key: &str) -> Option<Cow<'a, str>> {
    match line.strip_prefix('{') {
        Some(object) => json_field(object, key),
        None => text_field(line, key),
    }
}

// Go through the fields of an object.
fn json_field<'a>(mut rest: &'a str, key: &str) -> Option<Cow<'a, str>> {
    while let Some((name, after)) = quoted(rest) {
        let (value, next) = value_at(after.strip_prefix(':')?, &[',', '}'])?;
        if name == key {
            return Some(value);
        }
        rest = next.trim_start_matches(',');
    }
    None
}

// Go through the words of a line. Its type, and any loose word, have no value.
fn text_field<'a>(mut rest: &'a str, key: &str) -> Option<Cow<'a, str>> {
    loop {
        let word = rest.trim_start();
        let end = word.find(|letter: char| letter == '=' || letter.is_whitespace())?;
        rest = &word[end..];
        if let Some(after) = rest.strip_prefix('=') {
            let (value, next) = value_at(after, &[' ', '\t'])?;
            if &word[..end] == key {
                return Some(value);
            }
            rest = next;
        }
    }
}

// The value that starts a text, and what comes after it.
fn value_at<'a>(text: &'a str, ends: &[char]) -> Option<(Cow<'a, str>, &'a str)> {
    if text.starts_with('"') {
        return quoted(text);
    }
    // a list or an object may have the same marks inside, and nobody asks for them
    if text.starts_with(['[', '{']) {
        return nested(text);
    }
    let end = text.find(ends).unwrap_or(text.len());
    Some((Cow::Borrowed(&text[..end]), &text[end..]))
}

// Skip a list or an object, whatever its texts have.
fn nested(text: &str) -> Option<(Cow<'_, str>, &str)> {
    let mut depth = 0_u32;
    let mut place = 0;
    while let Some(letter) = text[place..].chars().next() {
        if letter == '"' {
            place = text.len() - quoted(&text[place..])?.1.len();
            continue;
        }
        place += letter.len_utf8();
        match letter {
            '[' | '{' => depth += 1,
            ']' | '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Some((Cow::Borrowed(&text[..place]), &text[place..]));
        }
    }
    None
}

// Read a text between quotes with its escapes, and give what comes after it.
fn quoted(text: &str) -> Option<(Cow<'_, str>, &str)> {
    let inside = text.strip_prefix('"')?;
    let end = inside.find(['"', '\\'])?;
    if inside[end..].starts_with('"') {
        return Some((Cow::Borrowed(&inside[..end]), &inside[end + 1..]));
    }
    let mut value = String::new();
    let mut letters = inside.chars();
    loop {
        match letters.next()? {
            '"' => return Some((Cow::Owned(value), letters.as_str())),
            '\\' => value.push(escaped(&mut letters)?),
            letter => value.push(letter),
        }
    }
}

// The letter that an escape stands for.
fn escaped(letters: &mut Chars<'_>) -> Option<char> {
    Some(match letters.next()? {
        'n' => '\n',
        'r' => '\r',
        't' => '\t',
        'u' => {
            let code: String = letters.take(4).collect();
            char::from_u32(u32::from_str_radix(&code, 16).ok()?)?
        }
        letter => letter,
    })
}

#[cfg(test)]
mod test_suite {
    use super::data_field;
    use crate::diagnostics::text_line::{Data, Format, assemble};

    // Whatever the name of an application has, it is read as it was written.
    #[test]
    fn a_name_goes_and_comes_back_whole() {
        for name in [
            "Foo",
            "Foo One",
            "Foo,Two",
            "Foo}3",
            "a \"b\" \\ c",
            "nombre=x",
            "ñ\n\u{1}",
            "",
        ] {
            for format in [Format::TextContent, Format::Json] {
                let fields = [("toolkit", Data::from(name)), ("focos", Data::Number(7))];
                let line = assemble(format, "aciertos", &fields);
                assert_eq!(
                    data_field(&line, "toolkit").as_deref(),
                    Some(name),
                    "{line}"
                );
                assert_eq!(data_field(&line, "focos").as_deref(), Some("7"), "{line}");
                assert_eq!(data_field(&line, "x"), None, "{line}");
            }
        }
    }
}
