//! Retrieves text from cells whose accessible name is only a coordinate.

use crate::LoopError;
use crate::applications::BatchFocus;
use crate::applications::RequestObjectChild;
use crate::applications::RequestText;
use accessible_mirror::{Mirror, ViewObject, option_flags};
use application_layer::queries::{
    CardQueries, ChildQueries, Reply, Search, StateBatchFocus, TextQueries,
};
use domain::{
    ObjectAddress, ObjectId, Role, TextFixed, TextGranularity, hides_cell_content, object_current,
};

use super::super::REFERENCE_BYTES;
use super::ReaderLoop;
use super::cell_name::NAME_BYTES;

enum LookupStage {
    Child(RequestObjectChild),
    Metadata(Box<BatchFocus>),
    Text(ObjectId, Box<RequestText>),
}

pub(super) struct CellTextLookup {
    stage: LookupStage,
    cell: ObjectAddress,
    child_path: TextFixed<REFERENCE_BYTES>,
    fallback: TextFixed<NAME_BYTES>,
    cause: u32,
}

impl ReaderLoop {
    // Follows only the first child when the cell's name adds no content.
    pub(super) fn start_cell_text(
        &mut self,
        cell: &ObjectAddress,
        fallback: &TextFixed<NAME_BYTES>,
        cause: u32,
    ) -> bool {
        if !hides_cell_content(fallback.as_str()) {
            return false;
        }
        let mut request = RequestObjectChild::default();
        if self
            .live
            .service()
            .start_object_child(&mut request, cell.as_reference(), 0)
            .is_err()
        {
            return false;
        }
        self.commands.navigation.table.cell_text = Some(Box::new(CellTextLookup {
            stage: LookupStage::Child(request),
            cell: *cell,
            child_path: TextFixed::new(),
            fallback: *fallback,
            cause,
        }));
        true
    }

    // Returns the content, or keeps the coordinate if the provider does not expose it.
    pub(super) fn advance_cell_text(&mut self) -> Result<(), LoopError> {
        let Some(mut lookup) = self.commands.navigation.table.cell_text.take() else {
            return Ok(());
        };
        if matches!(lookup.stage, LookupStage::Text(..)) {
            return self.finish_cell_text(lookup);
        }
        if !self.resolve_cell_child(&mut lookup) {
            return self.say_cell_itself(&lookup);
        }
        self.commands.navigation.table.cell_text = Some(lookup);
        Ok(())
    }

    // Resolve the first child without requesting its contents.
    fn resolve_cell_child(&mut self, lookup: &mut CellTextLookup) -> bool {
        let bus = lookup.cell.as_reference().sender;
        let service = self.live.service();
        match &mut lookup.stage {
            LookupStage::Child(request) => {
                match service.advance_object_child(request, bus, &mut lookup.child_path) {
                    Ok(Search::Pending) => return true,
                    Ok(Search::Found) => {}
                    _ => return false,
                }
                let path = lookup.child_path.as_str();
                // the question about the paragraph also brings the card of the cell around it
                let is_known = service.mirror().id_of(bus, path).is_some();
                if !is_known || !is_public(service.mirror(), &lookup.cell) {
                    let Ok(batch) = service.start_batch_focus(bus, path) else {
                        return false;
                    };
                    lookup.stage = LookupStage::Metadata(Box::new(batch));
                    return true;
                }
            }
            LookupStage::Metadata(batch) => match service.advance_batch_focus(batch) {
                Ok(StateBatchFocus::InProgress) => return true,
                Ok(StateBatchFocus::Completed(_)) => {}
                Err(_) => return false,
            },
            LookupStage::Text(..) => return false,
        }
        self.request_cell_line(lookup)
    }

    // Read only a verified paragraph from a coordinate-only cell.
    fn request_cell_line(&mut self, lookup: &mut CellTextLookup) -> bool {
        let service = self.live.service();
        let Some(child) = lookup.paragraph(service.mirror()) else {
            return false;
        };
        let mut text = Box::new(RequestText::default());
        let bus = lookup.cell.as_reference().sender;
        let path = lookup.child_path.as_str();
        if service
            .start_text(&mut text, bus, path, 0, TextGranularity::Line)
            .is_err()
        {
            return false;
        }
        lookup.stage = LookupStage::Text(child, text);
        true
    }

    // Discard a reply if the child identity or role changed.
    fn finish_cell_text(&mut self, mut lookup: Box<CellTextLookup>) -> Result<(), LoopError> {
        let service = self.live.service();
        let current = lookup.paragraph(service.mirror());
        let LookupStage::Text(child, request) = &mut lookup.stage else {
            return Ok(());
        };
        if current != Some(*child) {
            service.cancel_text(request);
            return self.say_cell_itself(&lookup);
        }
        let mut text = TextFixed::<NAME_BYTES>::new();
        match service.advance_text(request, &mut text) {
            Ok(Reply::Pending) => {
                self.commands.navigation.table.cell_text = Some(lookup);
                Ok(())
            }
            Ok(Reply::Ready(())) if !text.as_str().trim().is_empty() => {
                self.say_cell_name(Some(&text), lookup.cause)
            }
            _ => self.say_cell_itself(&lookup),
        }
    }

    // Without a paragraph, says the place of the cell, or all that the mirror has of one without a name.
    fn say_cell_itself(&mut self, lookup: &CellTextLookup) -> Result<(), LoopError> {
        let cell = lookup.cell.as_reference();
        if !lookup.fallback.as_str().trim().is_empty()
            || !is_public(self.live.service_ref().mirror(), &lookup.cell)
        {
            return self.say_cell_name(Some(&lookup.fallback), lookup.cause);
        }
        self.commands.navigation.table.current = None;
        self.load_navigation_token(
            cell.sender.to_owned(),
            cell.file_path.to_owned(),
            lookup.cause,
        )
    }

    // Withdraws the child or text request if the user browses again.
    pub(super) fn cancel_cell_text(&mut self) {
        if let Some(mut lookup) = self.commands.navigation.table.cell_text.take() {
            let service = self.live.service();
            match &mut lookup.stage {
                LookupStage::Child(request) => service.cancel_object_child(request),
                LookupStage::Metadata(batch) => service.cancel_batch_focus(batch),
                LookupStage::Text(_, request) => service.cancel_text(request),
            }
        }
    }
}

// Tell whether a cell may be read: its role is known and it is not a secret one.
fn is_public(mirror: &Mirror, cell: &ObjectAddress) -> bool {
    mirror
        .id_of(cell.as_reference().sender, cell.as_reference().file_path)
        .and_then(|id| mirror.accessible_object(id))
        .is_some_and(|view| !view.obsolete(option_flags::OBSOLETE_ROLE) && !view.role.is_private())
}

impl CellTextLookup {
    // Tell whether the page has taken the paragraph out of the cell since it was asked.
    fn has_moved(&self, mirror: &Mirror, child: &ViewObject<'_>) -> bool {
        let cell = mirror.id_of(
            self.cell.as_reference().sender,
            self.cell.as_reference().file_path,
        );
        cell.is_none() || child.obsolete(option_flags::OBSOLETE_PARENT) || child.parent_node != cell
    }

    // Reject protected, stale, moved and missing children.
    fn paragraph(&self, mirror: &Mirror) -> Option<ObjectId> {
        let child = mirror.id_of(self.cell.as_reference().sender, self.child_path.as_str())?;
        let view = mirror.accessible_object(child)?;
        (view.role == Role::Paragraph
            && !view.defunct()
            && object_current(view.states)
            && !view.obsolete(option_flags::OBSOLETE_ROLE)
            && !self.has_moved(mirror, &view)
            && is_public(mirror, &self.cell))
        .then_some(child)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;

    use accessible_mirror::{LimitsMirror, interfaces::Interfaces};
    use domain::{State, StateSet, is_cell_coordinate};
    const SENDER: &str = ":1.7";

    // Two cells of a table, and the question about the paragraph of the first one.
    fn cells() -> (Mirror, CellTextLookup) {
        let mut mirror = Mirror::new(LimitsMirror {
            applications: 1,
            objects_per_application: 8,
            bytes_arena: 4096,
        })
        .unwrap();
        mirror.register_application(SENDER).unwrap();
        for path in ["/cell", "/other"] {
            let mut cell = mirror.edit(SENDER, path).unwrap();
            cell.index_card("", "", 0, Some((SENDER, "/table")));
            cell.role(Role::SpreadsheetCell.input_value());
            cell.states(StateSet::default());
            cell.interfaces(Interfaces::default());
        }
        let mut lookup = CellTextLookup {
            cell: ObjectAddress::from_reference(domain::ReferenceObject {
                sender: SENDER,
                file_path: "/cell",
            })
            .unwrap(),
            child_path: TextFixed::new(),
            fallback: TextFixed::new(),
            stage: LookupStage::Child(RequestObjectChild::default()),
            cause: 1,
        };
        lookup.child_path.write_str("/child").unwrap();
        (mirror, lookup)
    }

    // Tell whether the paragraph is read once it has this role and this parent.
    fn is_read(
        mirror: &mut Mirror,
        lookup: &CellTextLookup,
        role: Role,
        parent: (&str, &str),
    ) -> bool {
        let mut states = StateSet::default();
        states.insert_item(State::VisibleInScreen);
        let mut child = mirror.edit(SENDER, "/child").unwrap();
        child.index_card("", "", 0, Some(parent));
        child.role(role.input_value());
        child.states(states);
        child.interfaces(Interfaces::default());
        lookup.paragraph(mirror).is_some()
    }

    // A role change must invalidate the pending text request.
    #[test]
    fn cell_rejects_password_child() {
        let (mut mirror, lookup) = cells();
        assert!(lookup.paragraph(&mirror).is_none());
        for role in [Role::Paragraph, Role::FieldOfPassword, Role::Unknown] {
            let was_read = is_read(&mut mirror, &lookup, role, (SENDER, "/cell"));
            assert_eq!(was_read, role == Role::Paragraph);
        }
    }

    // The cell itself may become a password while the line of its paragraph is asked.
    #[test]
    fn a_cell_that_becomes_secret_is_not_read() {
        let (mut mirror, lookup) = cells();
        let cell = (SENDER, "/cell");
        assert!(is_read(&mut mirror, &lookup, Role::Paragraph, cell));
        for role in [Role::FieldOfPassword, Role::Unknown] {
            let mut edited = mirror.edit(SENDER, "/cell").unwrap();
            edited.role(role.input_value());
            assert!(lookup.paragraph(&mirror).is_none(), "{role:?}");
        }
    }

    // The page may put the paragraph in another cell, or in none, while its line is asked.
    #[test]
    fn a_paragraph_that_left_the_cell_is_not_read() {
        let (mut mirror, lookup) = cells();
        for parent in [
            (SENDER, "/other"),
            (SENDER, "/org/a11y/atspi/null"),
            (":1.8", "/cell"),
        ] {
            for (parent, expected) in [((SENDER, "/cell"), true), (parent, false)] {
                let was_read = is_read(&mut mirror, &lookup, Role::Paragraph, parent);
                assert_eq!(was_read, expected, "{parent:?}");
            }
        }
    }

    // Keeps names with spaces or their own content.
    #[test]
    fn recognizes_only_spreadsheet_coordinates() {
        assert!(is_cell_coordinate("A1"));
        assert!(is_cell_coordinate("AA140"));
        for name in ["", "A0", "Año 2026", "Dato1", "C31 precio", "2026"] {
            assert!(!is_cell_coordinate(name), "{name}");
        }
    }
}
