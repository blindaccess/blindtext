//! an output line: short text for the screen reader, or one json object per line.
//!
//! text: `tipo: clave=valor clave="valor con espacios"`. json: `{"tipo":"..","clave":..}`. no
//! colors or drawings. none of this is on the fast path: it is printed for a person or a script.

use std::fmt::Write as _;

/// a line's value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Data {
    TextContent(String),
    Number(i64),
    Boolean(bool),
    /// Names and values that somebody else chose, which are never taken for the fields of the line.
    Pairs(Vec<(String, String)>),
}

impl From<&str> for Data {
    fn from(spoken_text: &str) -> Self {
        Self::TextContent(spoken_text.to_owned())
    }
}

impl From<String> for Data {
    fn from(spoken_text: String) -> Self {
        Self::TextContent(spoken_text)
    }
}

impl From<i64> for Data {
    fn from(number: i64) -> Self {
        Self::Number(number)
    }
}

impl From<bool> for Data {
    fn from(input_value: bool) -> Self {
        Self::Boolean(input_value)
    }
}

/// output format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    TextContent,
    Json,
}

/// builds the line, without a newline at the end.
#[must_use]
pub fn assemble(value_format: Format, value_type: &str, data_fields: &[(&str, Data)]) -> String {
    match value_format {
        Format::TextContent => assemble_text(value_type, data_fields),
        Format::Json => assemble_json(value_type, data_fields),
    }
}

fn assemble_text(value_type: &str, data_fields: &[(&str, Data)]) -> String {
    let mut text_line = format!("{value_type}:");
    for (keycode, data_record) in data_fields {
        text_line.push(' ');
        text_line.push_str(keycode);
        text_line.push('=');
        match data_record {
            Data::TextContent(spoken_text) => write_text_flat(&mut text_line, spoken_text),
            Data::Number(number) => {
                let _ = write!(text_line, "{number}");
            }
            Data::Boolean(input_value) => {
                text_line.push_str(if *input_value { "si" } else { "no" });
            }
            Data::Pairs(pairs) => write_pairs(&mut text_line, pairs, ("=", " "), write_quoted),
        }
    }
    text_line
}

// Write a list of pairs with the marks of each format.
fn write_pairs(
    output: &mut String,
    pairs: &[(String, String)],
    (middle, between): (&str, &str),
    write: impl Fn(&mut String, &str),
) {
    let is_json = middle == ",";
    output.push('[');
    for (index, (name, value)) in pairs.iter().enumerate() {
        if index > 0 {
            output.push_str(between);
        }
        output.push_str(if is_json { "[" } else { "" });
        write(output, name);
        output.push_str(middle);
        write(output, value);
        output.push_str(if is_json { "]" } else { "" });
    }
    output.push(']');
}

/// the text goes in quotes if it has spaces, quotes, or is empty; line breaks are written as `\n`
/// so that each event takes up a single line.
fn write_text_flat(output_result: &mut String, spoken_text: &str) {
    let needs_quotes = spoken_text.is_empty()
        || spoken_text
            .chars()
            .any(|letter| letter.is_whitespace() || letter == '"' || letter.is_control());
    if needs_quotes {
        write_quoted(output_result, spoken_text);
    } else {
        output_result.push_str(spoken_text);
    }
}

// Write a text between quotes, in one line whatever it has.
fn write_quoted(output_result: &mut String, spoken_text: &str) {
    output_result.push('"');
    for letter in spoken_text.chars() {
        match letter {
            '"' => output_result.push_str("\\\""),
            '\\' => output_result.push_str("\\\\"),
            '\n' => output_result.push_str("\\n"),
            '\r' => output_result.push_str("\\r"),
            '\t' => output_result.push_str("\\t"),
            another_item if another_item.is_control() => {
                let _ = write!(output_result, "\\u{:04x}", u32::from(another_item));
            }
            another_item => output_result.push(another_item),
        }
    }
    output_result.push('"');
}

fn assemble_json(value_type: &str, data_fields: &[(&str, Data)]) -> String {
    let mut text_line = String::from("{\"tipo\":");
    write_text_json(&mut text_line, value_type);
    for (keycode, data_record) in data_fields {
        text_line.push(',');
        write_text_json(&mut text_line, keycode);
        text_line.push(':');
        match data_record {
            Data::TextContent(spoken_text) => write_text_json(&mut text_line, spoken_text),
            Data::Number(number) => {
                let _ = write!(text_line, "{number}");
            }
            Data::Boolean(input_value) => {
                text_line.push_str(if *input_value { "true" } else { "false" });
            }
            Data::Pairs(pairs) => write_pairs(&mut text_line, pairs, (",", ","), write_text_json),
        }
    }
    text_line.push('}');
    text_line
}

fn write_text_json(output_result: &mut String, spoken_text: &str) {
    output_result.push('"');
    for letter in spoken_text.chars() {
        match letter {
            '"' => output_result.push_str("\\\""),
            '\\' => output_result.push_str("\\\\"),
            '\n' => output_result.push_str("\\n"),
            '\r' => output_result.push_str("\\r"),
            '\t' => output_result.push_str("\\t"),
            another_item if u32::from(another_item) < 0x20 => {
                let _ = write!(output_result, "\\u{:04x}", u32::from(another_item));
            }
            another_item => output_result.push(another_item),
        }
    }
    output_result.push('"');
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn text_is_brief_and_quotes_only_necessary_content() {
        let text_line = assemble(
            Format::TextContent,
            "evento",
            &[
                ("nombre", "object:state-changed:focused".into()),
                ("dato1", 1_i64.into()),
                ("etiqueta", "Aceptar y salir".into()),
                ("sistema", false.into()),
            ],
        );
        assert_eq!(
            text_line,
            "evento: nombre=object:state-changed:focused dato1=1 etiqueta=\"Aceptar y salir\" sistema=no"
        );
    }

    #[test]
    fn newline_in_text_does_not_split_line() {
        let spoken_text = assemble(
            Format::TextContent,
            "evento",
            &[("valor", "uno\ndos".into())],
        );
        assert!(!spoken_text.contains('\n'));
        assert_eq!(spoken_text, "evento: valor=\"uno\\ndos\"");
        let json = assemble(
            Format::Json,
            "evento",
            &[("valor", "uno\ndos\u{1}\"".into())],
        );
        assert!(!json.contains('\n'));
        assert_eq!(
            json,
            "{\"tipo\":\"evento\",\"valor\":\"uno\\ndos\\u0001\\\"\"}"
        );
    }

    #[test]
    fn empty_text_is_shown_as_quotes() {
        assert_eq!(
            assemble(Format::TextContent, "x", &[("a", "".into())]),
            "x: a=\"\""
        );
    }

    // An application may call a property like a field of the event, or break its line.
    #[test]
    fn the_names_of_others_are_not_fields() {
        let pairs = [("evento", "falso"), ("a\nb", "1 2")]
            .map(|(name, value)| (name.to_owned(), value.to_owned()));
        let fields = [
            ("evento", "real".into()),
            ("lista", Data::Pairs(pairs.to_vec())),
        ];
        assert_eq!(
            assemble(Format::Json, "x", &fields),
            "{\"tipo\":\"x\",\"evento\":\"real\",\"lista\":[[\"evento\",\"falso\"],[\"a\\nb\",\"1 2\"]]}"
        );
        assert_eq!(
            assemble(Format::TextContent, "x", &fields),
            "x: evento=real lista=[\"evento\"=\"falso\" \"a\\nb\"=\"1 2\"]"
        );
    }

    #[test]
    fn json_distinguishes_numbers_from_booleans() {
        let json = assemble(
            Format::Json,
            "evento",
            &[("dato1", (-1_i64).into()), ("sistema", true.into())],
        );
        assert_eq!(json, "{\"tipo\":\"evento\",\"dato1\":-1,\"sistema\":true}");
    }
}
