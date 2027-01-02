//! What changes around the table that has the focus: its title, its description and its headers.

use std::fmt::Write as _;

use accessible_mirror::PATH_NULL;
use domain::{EventValue, FieldTable, ObjectId, TextFixed};

/// A text of a table, or the path of the object that has it.
pub type TableText = TextFixed<256>;

const FIELDS: usize = FieldTable::ALL_MASCULINE.len();

/// The new value of a field of the table.
#[derive(Clone, Copy, Debug)]
pub enum TableContent {
    Text(TableText),
    /// The object that has the words, whose name has to be asked.
    Header(TableText),
}

/// The changes of one table that have not been said, and what was said of each field.
#[derive(Debug)]
pub struct TableChanges {
    table: Option<ObjectId>,
    pending: [Option<TableContent>; FIELDS],
    said: [TableText; FIELDS],
}

impl Default for TableChanges {
    // Follow no table yet.
    fn default() -> Self {
        Self {
            table: None,
            pending: [None; FIELDS],
            said: [TableText::new(); FIELDS],
        }
    }
}

impl TableChanges {
    /// The table that is followed.
    #[must_use]
    pub const fn table(&self) -> Option<ObjectId> {
        self.table
    }

    /// Goes to a table. Of another one nothing was said yet.
    pub fn follow(&mut self, table: ObjectId) {
        if self.table != Some(table) {
            *self = Self {
                table: Some(table),
                ..Self::default()
            };
        }
    }

    /// Leaves the table and what waited to be said of it.
    pub const fn leave(&mut self) {
        self.table = None;
        self.pending = [None; FIELDS];
    }

    /// Takes the new value of a field, in the place of the one that waited.
    pub fn note(&mut self, field: FieldTable, value: EventValue<'_>, sender: &str) {
        let index = field.item_index();
        // a header that goes away may come back with the same name
        if matches!(value, EventValue::Object(header) if header.path == PATH_NULL) {
            self.said[index] = TableText::new();
        }
        self.pending[index] = content_of(field, value, sender);
    }

    /// The first field that waits, with its value.
    #[must_use]
    pub fn next(&self) -> Option<(FieldTable, TableContent)> {
        FieldTable::ALL_MASCULINE
            .into_iter()
            .find_map(|field| self.content(field).map(|content| (field, content)))
    }

    /// The value of a field that waits.
    #[must_use]
    pub const fn content(&self, field: FieldTable) -> Option<TableContent> {
        self.pending[field.item_index()]
    }

    /// Tells whether a text says something new of its field. Two that did not fit may differ in the end
    /// that is missing.
    #[must_use]
    pub fn is_news(&self, field: FieldTable, text: &TableText) -> bool {
        let said = &self.said[field.item_index()];
        let is_same = !text.trimmed() && !said.trimmed() && text.as_str() == said.as_str();
        !text.is_empty() && !is_same
    }

    /// The text of a field was said, or it said nothing new.
    pub const fn finish(&mut self, field: FieldTable, text: TableText) {
        self.said[field.item_index()] = text;
        self.drop_field(field);
    }

    /// Leaves a value that cannot be known.
    pub const fn drop_field(&mut self, field: FieldTable) {
        self.pending[field.item_index()] = None;
    }
}

// Copy the value of a field. One that the field cannot have says nothing.
fn content_of(field: FieldTable, value: EventValue<'_>, sender: &str) -> Option<TableContent> {
    let mut copy = TableText::new();
    match value {
        EventValue::Text(text) if field.describe() || field == FieldTable::Title => {
            let _ = copy.write_str(text.read()?);
            Some(TableContent::Text(copy))
        }
        EventValue::Object(header)
            if !field.describe() && header.sender == sender && header.path != PATH_NULL =>
        {
            let _ = copy.write_str(header.path);
            (!copy.trimmed()).then_some(TableContent::Header(copy))
        }
        _ => None,
    }
}

#[cfg(test)]
mod test_suite {
    use domain::{EventText, ReferenceObject};

    use super::*;

    const SENDER: &str = ":1.7";

    fn title(text: &str) -> EventValue<'_> {
        EventValue::Text(EventText::new(Some(text.as_bytes())))
    }

    // The title is said when it changes, and another table starts again.
    #[test]
    fn a_title_is_said_once_for_each_table() {
        let field = FieldTable::Title;
        let mut changes = TableChanges::default();
        for table in [1, 2].map(|id| ObjectId::new(id).unwrap()) {
            changes.follow(table);
            for is_news in [true, false] {
                changes.note(field, title("Prices"), SENDER);
                let Some((found, TableContent::Text(text))) = changes.next() else {
                    panic!("the title does not wait");
                };
                assert_eq!((found, text.as_str()), (field, "Prices"));
                assert_eq!(changes.is_news(field, &text), is_news);
                changes.finish(field, text);
                assert!(changes.next().is_none());
            }
        }
        changes.note(field, title("Costs"), SENDER);
        changes.leave();
        assert!(changes.next().is_none() && changes.table().is_none());
    }

    // What was cut had another end, so the same letters without it are another title.
    #[test]
    fn a_whole_title_is_not_the_one_that_was_cut() {
        let field = FieldTable::Title;
        let mut changes = TableChanges::default();
        changes.follow(ObjectId::new(1).unwrap());
        let letters = "a".repeat(257);
        for (length, is_news) in [(257, true), (256, true), (256, false)] {
            changes.note(field, title(&letters[..length]), SENDER);
            let Some((_, TableContent::Text(text))) = changes.next() else {
                panic!("the title does not wait");
            };
            assert_eq!(changes.is_news(field, &text), is_news, "{length}");
            changes.finish(field, text);
        }
    }

    // A header of another application is not asked, and one that goes away can be said again.
    #[test]
    fn only_a_header_of_the_same_application_is_asked() {
        let field = FieldTable::ALL_MASCULINE
            .into_iter()
            .find(|field| !field.describe() && *field != FieldTable::Title)
            .unwrap();
        let header = |sender, path| EventValue::Object(ReferenceObject { sender, path });
        let mut changes = TableChanges::default();
        changes.note(field, header(":1.9", "/header"), SENDER);
        assert!(changes.next().is_none());
        changes.note(field, header(SENDER, "/header"), SENDER);
        assert!(matches!(changes.next(), Some((_, TableContent::Header(_)))));
        let mut name = TableText::new();
        name.write_str("Total").unwrap();
        changes.finish(field, name);
        assert!(!changes.is_news(field, &name));
        changes.note(field, header(SENDER, PATH_NULL), SENDER);
        assert!(changes.next().is_none() && changes.is_news(field, &name));
    }
}
