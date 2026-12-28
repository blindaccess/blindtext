//! ARIA attributes that complete the presentation of a web object.

/// Type of element the document marks as current.
#[derive(Clone, Copy)]
pub enum AriaCurrent {
    Page,
    Step,
    Location,
    Date,
    Time,
    Other,
}

/// Error declared by the author for the input data.
#[derive(Clone, Copy)]
pub enum AriaInvalid {
    Value,
    Grammar,
    Spelling,
}

/// Class of popup that a control opens.
#[derive(Clone, Copy)]
pub enum AriaPopup {
    Menu,
    List,
    Tree,
    Grid,
    Dialog,
}

/// Author texts and states that can accompany the name and role.
pub struct WebMetadata<'a> {
    pub current: Option<AriaCurrent>,
    pub invalid: Option<AriaInvalid>,
    pub popup: Option<AriaPopup>,
    pub role_description: Option<&'a str>,
    pub key_shortcuts: Option<&'a str>,
}

impl<'a> WebMetadata<'a> {
    /// Interprets the five provider attributes without copying their texts.
    #[must_use]
    pub fn read(mut attribute: impl FnMut(&str) -> Option<&'a str>) -> Self {
        Self {
            current: attribute("current").and_then(parse_current),
            invalid: attribute("invalid").and_then(parse_invalid),
            popup: attribute("haspopup").and_then(parse_popup),
            role_description: attribute("roledescription").and_then(nonempty),
            key_shortcuts: attribute("keyshortcuts").and_then(nonempty),
        }
    }
}

// Give what a value means. Some providers keep the capitals and the spaces of the page.
fn meaning<T: Copy>(value: &str, known: &[(&str, T)]) -> Option<T> {
    let value = value.trim();
    known
        .iter()
        .find(|(name, _)| value.eq_ignore_ascii_case(name))
        .map(|(_, meaning)| *meaning)
}

// Tell whether an attribute says no.
fn is_denied(value: &str) -> bool {
    meaning(value, &[("false", ()), ("", ())]).is_some()
}

// Distinguishes the values ARIA defines for the current element.
fn parse_current(value: &str) -> Option<AriaCurrent> {
    let known = [
        ("page", AriaCurrent::Page),
        ("step", AriaCurrent::Step),
        ("location", AriaCurrent::Location),
        ("date", AriaCurrent::Date),
        ("time", AriaCurrent::Time),
    ];
    (!is_denied(value)).then(|| meaning(value, &known).unwrap_or(AriaCurrent::Other))
}

// Keeps the reason when it is about spelling or grammar.
fn parse_invalid(value: &str) -> Option<AriaInvalid> {
    let known = [
        ("grammar", AriaInvalid::Grammar),
        ("spelling", AriaInvalid::Spelling),
    ];
    (!is_denied(value)).then(|| meaning(value, &known).unwrap_or(AriaInvalid::Value))
}

// Lists the popup classes the reader can announce.
fn parse_popup(value: &str) -> Option<AriaPopup> {
    let known = [
        ("true", AriaPopup::Menu),
        ("menu", AriaPopup::Menu),
        ("listbox", AriaPopup::List),
        ("tree", AriaPopup::Tree),
        ("grid", AriaPopup::Grid),
        ("dialog", AriaPopup::Dialog),
    ];
    meaning(value, &known)
}

// Presents an author text only if it contains any word.
fn nonempty(text: &str) -> Option<&str> {
    let text = text.trim();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    // A valid control is not told as a wrong one because its page writes in capitals.
    #[test]
    fn the_capitals_of_a_value_do_not_matter() {
        for value in ["false", "False", "FALSE", " false ", ""] {
            assert!(parse_current(value).is_none(), "{value:?}");
            assert!(parse_invalid(value).is_none(), "{value:?}");
            assert!(parse_popup(value).is_none(), "{value:?}");
        }
        for value in ["true", "TRUE", "other"] {
            assert!(matches!(parse_current(value), Some(AriaCurrent::Other)));
            assert!(matches!(parse_invalid(value), Some(AriaInvalid::Value)));
        }
        assert!(matches!(parse_current("Page"), Some(AriaCurrent::Page)));
        assert!(matches!(
            parse_invalid(" Spelling"),
            Some(AriaInvalid::Spelling)
        ));
        assert!(matches!(parse_popup("ListBox"), Some(AriaPopup::List)));
    }
}
