//! Attributes and relations of an object, packed into bytes to store them in the arena.
//!
//! Attribute: `u16` key length, key, `u16` value length, value. Relation: `u32` type, `u16` bus
//! length, bus, `u16` path length, path; one per target. What is read from the arena is validated
//! too: a corrupt packet ends the list without failing.

/// Maximum bytes of a packet: whatever does not fit is discarded whole, entry by entry.
pub const MAXIMUM_PACKAGE: usize = 16 * 1024;

fn emit_text(destination: &mut Vec<u8>, spoken_text: &str) -> Option<()> {
    let length = u16::try_from(spoken_text.len()).ok()?;
    destination.extend_from_slice(&length.to_le_bytes());
    destination.extend_from_slice(spoken_text.as_bytes());
    Some(())
}

/// Adds an attribute to the packet. Returns `false` if it does not fit, and leaves the packet as it
/// was.
pub fn add_attribute(bundle: &mut Vec<u8>, keycode: &str, input_value: &str) -> bool {
    let before = bundle.len();
    let fits = before
        .saturating_add(4)
        .saturating_add(keycode.len())
        .saturating_add(input_value.len())
        <= MAXIMUM_PACKAGE;
    let written =
        fits && emit_text(bundle, keycode).is_some() && emit_text(bundle, input_value).is_some();
    if !written {
        bundle.truncate(before);
    }
    written
}

/// Adds a relation target to the packet. Returns `false` if it does not fit.
pub fn add_relation(bundle: &mut Vec<u8>, value_type: u32, bus: &str, file_path: &str) -> bool {
    let before = bundle.len();
    let fits = before
        .saturating_add(8)
        .saturating_add(bus.len())
        .saturating_add(file_path.len())
        <= MAXIMUM_PACKAGE;
    let written = fits && {
        bundle.extend_from_slice(&value_type.to_le_bytes());
        emit_text(bundle, bus).is_some() && emit_text(bundle, file_path).is_some()
    };
    if !written {
        bundle.truncate(before);
    }
    written
}

struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn bytes(&mut self, quantity: usize) -> Option<&'a [u8]> {
        let (list_head, remainder) = self.0.split_at_checked(quantity)?;
        self.0 = remainder;
        Some(list_head)
    }

    fn u16(&mut self) -> Option<u16> {
        let bytes: [u8; 2] = self.bytes(2)?.try_into().ok()?;
        Some(u16::from_le_bytes(bytes))
    }

    fn u32(&mut self) -> Option<u32> {
        let bytes: [u8; 4] = self.bytes(4)?.try_into().ok()?;
        Some(u32::from_le_bytes(bytes))
    }

    fn spoken_text(&mut self) -> Option<&'a str> {
        let length = usize::from(self.u16()?);
        std::str::from_utf8(self.bytes(length)?).ok()
    }
}

/// The attributes of a packet, in the order they arrived.
#[derive(Clone, Debug)]
pub struct Attributes<'a>(&'a [u8]);

impl<'a> Attributes<'a> {
    /// lee un paquete.
    #[must_use]
    pub const fn new_entries(bundle: &'a [u8]) -> Self {
        Self(bundle)
    }

    /// The first value of a key.
    #[must_use]
    pub fn retrieve_value(&self, keycode: &str) -> Option<&'a str> {
        self.clone()
            .find_map(|(object_name, input_value)| (object_name == keycode).then_some(input_value))
    }
}

impl<'a> Iterator for Attributes<'a> {
    type Item = (&'a str, &'a str);

    fn next(&mut self) -> Option<Self::Item> {
        let mut cursor = Cursor(self.0);
        let couple = cursor.spoken_text().zip(cursor.spoken_text());
        self.0 = if couple.is_some() { cursor.0 } else { &[] };
        couple
    }
}

/// A relation to an object: AT-SPI type and who it points to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Relation<'a> {
    pub value_type: u32,
    pub bus: &'a str,
    pub file_path: &'a str,
}

impl Relation<'_> {
    /// Relation known to the domain; keeps the original code if it is a future one.
    #[must_use]
    pub const fn type_known(&self) -> Option<domain::Relation> {
        domain::Relation::from_value(self.value_type)
    }
}

/// The relations of a packet.
#[derive(Clone, Debug)]
pub struct Relations<'a>(&'a [u8]);

impl<'a> Relations<'a> {
    /// lee un paquete.
    #[must_use]
    pub const fn new_items(bundle: &'a [u8]) -> Self {
        Self(bundle)
    }
}

impl<'a> Iterator for Relations<'a> {
    type Item = Relation<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let mut cursor = Cursor(self.0);
        let relation = cursor.u32().and_then(|value_type| {
            Some(Relation {
                value_type,
                bus: cursor.spoken_text()?,
                file_path: cursor.spoken_text()?,
            })
        });
        self.0 = if relation.is_some() { cursor.0 } else { &[] };
        relation
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn attributes_round_trip_in_order() {
        let mut bundle = Vec::new();
        assert!(add_attribute(&mut bundle, "class", "GtkButton"));
        assert!(add_attribute(&mut bundle, "vacio", ""));
        let pairs: Vec<_> = Attributes::new_entries(&bundle).collect();
        assert_eq!(pairs, [("class", "GtkButton"), ("vacio", "")]);
        assert_eq!(
            Attributes::new_entries(&bundle).retrieve_value("class"),
            Some("GtkButton")
        );
        assert_eq!(
            Attributes::new_entries(&bundle).retrieve_value("nada"),
            None
        );
    }

    #[test]
    fn attribute_that_does_not_fit_is_dropped_without_residue() {
        let mut bundle = Vec::new();
        assert!(add_attribute(&mut bundle, "a", "b"));
        let length = bundle.len();
        let enormous = "x".repeat(MAXIMUM_PACKAGE);
        assert!(!add_attribute(&mut bundle, "k", &enormous));
        assert_eq!(bundle.len(), length);
    }

    #[test]
    fn truncated_or_corrupt_package_ends_list_without_error() {
        let mut bundle = Vec::new();
        add_attribute(&mut bundle, "uno", "1");
        let first = bundle.len();
        add_attribute(&mut bundle, "dos", "2");
        for cutoff in 0..bundle.len() {
            let pairs: Vec<_> = Attributes::new_entries(&bundle[..cutoff]).collect();
            let expected: &[_] = if cutoff < first { &[] } else { &[("uno", "1")] };
            assert_eq!(pairs, expected, "cut at {cutoff}");
        }
        assert_eq!(Attributes::new_entries(&[0xff, 0xff, 1]).count(), 0);
        assert_eq!(Relations::new_items(&[1, 0, 0, 0, 0xff, 0xff]).count(), 0);
    }

    #[test]
    fn known_type_preserves_future_codes() {
        let mut bundle = Vec::new();
        add_relation(&mut bundle, 2, ":1.5", "/a");
        add_relation(&mut bundle, 99, ":1.5", "/b");
        let relations: Vec<_> = Relations::new_items(&bundle).collect();
        assert_eq!(
            relations[0].type_known(),
            Some(domain::Relation::LabeledPer)
        );
        assert_eq!(relations[1].type_known(), None);
        assert_eq!(relations[1].value_type, 99);
    }

    #[test]
    fn relations_round_trip() {
        let mut bundle = Vec::new();
        assert!(add_relation(&mut bundle, 4, ":1.5", "/a/b"));
        assert!(add_relation(&mut bundle, 9, ":1.5", "/c"));
        let relations: Vec<_> = Relations::new_items(&bundle).collect();
        assert_eq!(
            relations,
            [
                Relation {
                    value_type: 4,
                    bus: ":1.5",
                    file_path: "/a/b"
                },
                Relation {
                    value_type: 9,
                    bus: ":1.5",
                    file_path: "/c"
                },
            ]
        );
    }
}
