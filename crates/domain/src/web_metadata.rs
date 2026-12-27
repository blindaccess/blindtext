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

// Distinguishes the values ARIA defines for the current element.
fn parse_current(value: &str) -> Option<AriaCurrent> {
    Some(match value {
        "false" | "" => return None,
        "page" => AriaCurrent::Page,
        "step" => AriaCurrent::Step,
        "location" => AriaCurrent::Location,
        "date" => AriaCurrent::Date,
        "time" => AriaCurrent::Time,
        _ => AriaCurrent::Other,
    })
}

// Keeps the reason when it is about spelling or grammar.
fn parse_invalid(value: &str) -> Option<AriaInvalid> {
    Some(match value {
        "false" | "" => return None,
        "grammar" => AriaInvalid::Grammar,
        "spelling" => AriaInvalid::Spelling,
        _ => AriaInvalid::Value,
    })
}

// Lists the popup classes the reader can announce.
fn parse_popup(value: &str) -> Option<AriaPopup> {
    Some(match value {
        "true" | "menu" => AriaPopup::Menu,
        "listbox" => AriaPopup::List,
        "tree" => AriaPopup::Tree,
        "grid" => AriaPopup::Grid,
        "dialog" => AriaPopup::Dialog,
        _ => return None,
    })
}

// Presents an author text only if it contains any word.
fn nonempty(text: &str) -> Option<&str> {
    let text = text.trim();
    (!text.is_empty()).then_some(text)
}
