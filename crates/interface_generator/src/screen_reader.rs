//! Introspection XML reader: elements, attributes, comments, declaration and doctype.

use crate::error::ErrorReader;
use crate::model::{Access, Argument, Direction, Interface, Method, Property, Signal};

/// Tag already split into name and attributes.
struct Caption {
    object_name: String,
    attributes: Vec<(String, String)>,
    shutdown_own: bool,
}

impl Caption {
    fn attribute_field(&self, object_name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(keycode, _)| keycode == object_name)
            .map(|(_, value)| value.as_str())
    }
}

/// What was read so far of a document.
#[derive(Default)]
struct Document {
    interfaces: Vec<Interface>,
    /// Names of the elements still open.
    open_elements: Vec<String>,
    /// Whether the element that has all the others has come.
    has_root: bool,
    /// Comment that describes the element that comes next.
    pending: Option<String>,
}

impl Document {
    /// Refuses a text that no element holds.
    fn check_text(&self, text: &str) -> Result<(), ErrorReader> {
        let is_outside = self.open_elements.is_empty() && !text.trim().is_empty();
        if is_outside {
            Err(ErrorReader::TextOutside)
        } else {
            Ok(())
        }
    }

    /// Reads the mark at the start of the text and returns what follows it.
    fn read_mark<'a>(&mut self, text: &'a str) -> Result<&'a str, ErrorReader> {
        if let Some(rest) = text.strip_prefix("<!--") {
            let (comment, following) = rest
                .split_once("-->")
                .ok_or(ErrorReader::EndUnexpected("un comentario"))?;
            self.pending = first_paragraph(comment);
            Ok(following)
        } else if let Some(rest) = text.strip_prefix("<?") {
            bypass(rest, "?>", "la declaracion")
        } else if let Some(rest) = text.strip_prefix("<!") {
            skip_doctype(rest)
        } else if let Some(rest) = text.strip_prefix("</") {
            self.close_element(rest)
        } else {
            self.open_element(&text[1..])
        }
    }

    /// Closes the last open element, which has to be the one named.
    fn close_element<'a>(&mut self, text: &'a str) -> Result<&'a str, ErrorReader> {
        let (name, following) = text
            .split_once('>')
            .ok_or(ErrorReader::EndUnexpected("una etiqueta de cierre"))?;
        let name = name.trim();
        if self.open_elements.pop().as_deref() == Some(name) {
            Ok(following)
        } else {
            Err(ErrorReader::ShutdownUnexpected(name.to_string()))
        }
    }

    /// Adds an element with the description that preceded it.
    fn open_element<'a>(&mut self, text: &'a str) -> Result<&'a str, ErrorReader> {
        let (label, following) = read_label(text)?;
        if self.open_elements.is_empty() && std::mem::replace(&mut self.has_root, true) {
            return Err(ErrorReader::ElementOutsideOfPlace(label.object_name));
        }
        let details = self.pending.take();
        apply(&label, &self.open_elements, &mut self.interfaces)?;
        let parent = self.open_elements.last().map(String::as_str);
        assign_description(&label, parent, &mut self.interfaces, details);
        if !label.shutdown_own {
            self.open_elements.push(label.object_name);
        }
        Ok(following)
    }
}

/// Reads all interfaces of a document.
///
/// # Errors
/// Returns `ErrorReader` if the XML is malformed or a required datum is missing.
pub fn read_interfaces(xml: &str) -> Result<Vec<Interface>, ErrorReader> {
    let mut document = Document::default();
    let mut remainder = xml;
    while let Some(position) = remainder.find('<') {
        document.check_text(&remainder[..position])?;
        remainder = document.read_mark(&remainder[position..])?;
    }
    document.check_text(remainder)?;
    match document.open_elements.pop() {
        Some(name) => Err(ErrorReader::WithoutClose(name)),
        None if !document.has_root => Err(ErrorReader::WithoutRoot),
        None => Ok(document.interfaces),
    }
}

// First paragraph of a comment, on a single line.
fn first_paragraph(message_body: &str) -> Option<String> {
    let line_count: Vec<&str> = message_body
        .lines()
        .map(str::trim)
        .skip_while(|l| l.is_empty())
        .take_while(|l| !l.is_empty())
        .collect();
    if line_count.is_empty() {
        None
    } else {
        Some(line_count.join(" "))
    }
}

// The description belongs to the comment that precedes the member.
fn assign_description(
    accessible_label: &Caption,
    parent_node: Option<&str>,
    interfaces: &mut [Interface],
    details: Option<String>,
) {
    if parent_node != Some("interface") || details.is_none() {
        return;
    }
    let Some(interface) = interfaces.last_mut() else {
        return;
    };
    match accessible_label.object_name.as_str() {
        "method" => {
            if let Some(m) = interface.methods.last_mut() {
                m.details = details;
            }
        }
        "signal" => {
            if let Some(s) = interface.signals.last_mut() {
                s.details = details;
            }
        }
        "property" => {
            if let Some(p) = interface.properties.last_mut() {
                p.details = details;
            }
        }
        _ => {}
    }
}

fn bypass<'a>(
    xml: &'a str,
    end_point: &str,
    expected: &'static str,
) -> Result<&'a str, ErrorReader> {
    xml.split_once(end_point)
        .map(|(_, remainder)| remainder)
        .ok_or(ErrorReader::EndUnexpected(expected))
}

// The doctype may carry an internal subset in brackets.
fn skip_doctype(xml: &str) -> Result<&str, ErrorReader> {
    let mut depth = 0_usize;
    for (item_index, character) in xml.char_indices() {
        match character {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            '>' if depth == 0 => return Ok(&xml[item_index + 1..]),
            _ => {}
        }
    }
    Err(ErrorReader::EndUnexpected("el doctype"))
}

fn read_label(xml: &str) -> Result<(Caption, &str), ErrorReader> {
    let end_name = xml
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .ok_or(ErrorReader::EndUnexpected("una etiqueta"))?;
    let object_name = xml[..end_name].to_string();
    let mut remainder = &xml[end_name..];
    let mut attributes = Vec::new();
    loop {
        remainder = remainder.trim_start();
        if let Some(following) = remainder.strip_prefix("/>") {
            return Ok((
                Caption {
                    object_name,
                    attributes,
                    shutdown_own: true,
                },
                following,
            ));
        }
        if let Some(following) = remainder.strip_prefix('>') {
            return Ok((
                Caption {
                    object_name,
                    attributes,
                    shutdown_own: false,
                },
                following,
            ));
        }
        let (keycode, tras) = remainder
            .split_once('=')
            .ok_or_else(|| ErrorReader::AttributeInvalid(object_name.clone()))?;
        let tras = tras.trim_start();
        let quotation_mark = tras
            .chars()
            .next()
            .filter(|c| *c == '"' || *c == '\'')
            .ok_or_else(|| ErrorReader::AttributeInvalid(object_name.clone()))?;
        let (value, following) = tras[1..]
            .split_once(quotation_mark)
            .ok_or(ErrorReader::EndUnexpected("un atributo"))?;
        attributes.push((keycode.trim().to_string(), decode_message(value)));
        remainder = following;
    }
}

// Basic XML entities.
fn decode_message(value: &str) -> String {
    value
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn required_item<'a>(
    accessible_label: &'a Caption,
    element: &'static str,
    attribute_field: &'static str,
) -> Result<&'a str, ErrorReader> {
    accessible_label
        .attribute_field(attribute_field)
        .ok_or(ErrorReader::MissingAttribute {
            element,
            attribute_field,
        })
}

fn outside_of_place(accessible_label: &Caption) -> ErrorReader {
    ErrorReader::ElementOutsideOfPlace(accessible_label.object_name.clone())
}

/// The elements that only make sense inside an interface.
const MEMBERS: [&str; 4] = ["method", "signal", "property", "arg"];

// Leave an element that says nothing here. A member out of its place would be taken for a part of the
// one before.
fn ignore(name: &str) -> Result<(), ()> {
    if MEMBERS.contains(&name) {
        Err(())
    } else {
        Ok(())
    }
}

// Start an interface. Inside another one, what comes after it would be taken for a part of it.
fn open_interface(
    accessible_label: &Caption,
    stack_frame: &[String],
) -> Result<Interface, ErrorReader> {
    if stack_frame.iter().any(|name| name == "interface") {
        return Err(outside_of_place(accessible_label));
    }
    Ok(Interface {
        object_name: required_item(accessible_label, "interface", "name")?.to_string(),
        methods: Vec::new(),
        signals: Vec::new(),
        properties: Vec::new(),
    })
}

fn apply(
    accessible_label: &Caption,
    stack_frame: &[String],
    interfaces: &mut Vec<Interface>,
) -> Result<(), ErrorReader> {
    let parent_node = stack_frame.last().map(String::as_str);
    let current = interfaces
        .last_mut()
        .ok_or_else(|| outside_of_place(accessible_label));
    match accessible_label.object_name.as_str() {
        "interface" => open_interface(accessible_label, stack_frame)
            .map(|interface| interfaces.push(interface)),
        "method" | "signal" | "property" if parent_node == Some("interface") => {
            add_member(accessible_label, current?)
        }
        "arg" if matches!(parent_node, Some("method" | "signal")) => {
            append_argument(accessible_label, parent_node == Some("method"), current?)
        }
        other => ignore(other).map_err(|()| outside_of_place(accessible_label)),
    }
}

fn add_member(accessible_label: &Caption, interface: &mut Interface) -> Result<(), ErrorReader> {
    let object_name = required_item(accessible_label, "miembro", "name")?.to_string();
    match accessible_label.object_name.as_str() {
        "method" => interface.methods.push(Method {
            object_name,
            call_arguments: Vec::new(),
            details: None,
        }),
        "signal" => interface.signals.push(Signal {
            object_name,
            call_arguments: Vec::new(),
            details: None,
        }),
        _ => {
            let access_path = match required_item(accessible_label, "property", "access")? {
                "read" => Access::Reading,
                "write" => Access::Writing,
                "readwrite" => Access::ReadingWriting,
                other_item => {
                    return Err(ErrorReader::ValueInvalid {
                        attribute_field: "access",
                        value: other_item.to_string(),
                    });
                }
            };
            let signature = required_item(accessible_label, "property", "type")?.to_string();
            interface.properties.push(Property {
                object_name,
                signature,
                access_path,
                details: None,
            });
        }
    }
    Ok(())
}

fn append_argument(
    accessible_label: &Caption,
    in_method: bool,
    interface: &mut Interface,
) -> Result<(), ErrorReader> {
    let signature = required_item(accessible_label, "arg", "type")?.to_string();
    // For signals the default direction is output; for methods, input.
    let direction_value = match accessible_label.attribute_field("direction") {
        Some("in") => Direction::Input,
        None if in_method => Direction::Input,
        Some("out") | None => Direction::Output,
        Some(other_item) => {
            return Err(ErrorReader::ValueInvalid {
                attribute_field: "direction",
                value: other_item.to_string(),
            });
        }
    };
    let argument = Argument {
        object_name: accessible_label.attribute_field("name").map(str::to_string),
        signature,
        direction_value,
    };
    let listing = if in_method {
        interface.methods.last_mut().map(|m| &mut m.call_arguments)
    } else {
        interface.signals.last_mut().map(|s| &mut s.call_arguments)
    };
    listing
        .ok_or_else(|| outside_of_place(accessible_label))?
        .push(argument);
    Ok(())
}
