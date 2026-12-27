//! Announces container boundaries when moving the web cursor.

use std::fmt;

use domain::{ObjectId, Role, TablePosition, WebContainer, object_current};
use infrastructure_atspi::{
    mirror::{Mirror, ViewObject, table::option_flags},
    navigation_target::HEIGHT_MAXIMUM,
};
use messages::{
    language::SessionLanguage,
    web::{write_web_cell_position, write_web_container},
};

const MAXIMUM_WEB_CONTEXTS: usize = 12;

// Identifies the document and the object under the reading cursor.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct WebContextOrigin {
    pub(super) document: ObjectId,
    pub(super) object: ObjectId,
}

// Keeps the identifier and the type so the exit can also be announced.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Container {
    object: ObjectId,
    kind: WebContainer,
}

// Keeps the ARIA coordinates of the reviewed cell.
#[derive(Clone, Copy, PartialEq, Eq)]
struct WebCell {
    object: ObjectId,
    position: TablePosition,
}

// Groups the chain of zones and the position the table publishes.
#[derive(Default)]
pub(super) struct DocumentContext {
    containers: Vec<Container>,
    cell: Option<WebCell>,
}

// Remembers the chain of containers that the web cursor already announced.
#[derive(Default)]
pub(super) struct WebContext {
    origin: Option<WebContextOrigin>,
    context: DocumentContext,
}

impl WebContext {
    // Closes the inner containers before opening the new ones.
    pub(super) fn write_transition(
        &mut self,
        output: &mut impl fmt::Write,
        mirror: &Mirror,
        origin: WebContextOrigin,
        language: SessionLanguage,
    ) -> fmt::Result {
        if let Some(current) = self.write_change(output, mirror, origin, language)? {
            self.origin = Some(origin);
            self.context = current;
        }
        Ok(())
    }

    // Write what a move would say without moving; `None` when the cursor stays in place.
    pub(super) fn write_change(
        &self,
        output: &mut impl fmt::Write,
        mirror: &Mirror,
        origin: WebContextOrigin,
        language: SessionLanguage,
    ) -> Result<Option<DocumentContext>, fmt::Error> {
        if self.origin == Some(origin) {
            return Ok(None);
        }
        let current = chain(mirror, origin);
        let previous = &self.context;
        let common = previous
            .containers
            .iter()
            .zip(&current.containers)
            .take_while(|(a, b)| a == b)
            .count();
        for &previous in previous.containers[common..].iter().rev() {
            write_container(output, mirror, previous, language, false)?;
        }
        for &container in &current.containers[common..] {
            write_container(output, mirror, container, language, true)?;
        }
        if let Some(cell) = current.cell.filter(|cell| Some(*cell) != previous.cell) {
            write_web_cell_position(output, language, cell.position)?;
        }
        Ok(Some(current))
    }
}

// Takes the current meaning of the name and keeps the container's role.
fn write_container(
    output: &mut impl fmt::Write,
    mirror: &Mirror,
    container: Container,
    language: SessionLanguage,
    entering: bool,
) -> fmt::Result {
    let name = mirror
        .accessible_object(container.object)
        .and_then(|view| view.as_domain().object_name);
    write_web_container(output, language, container.kind, name, entering)
}

// Goes up through current parents to the queried web root.
fn chain(mirror: &Mirror, origin: WebContextOrigin) -> DocumentContext {
    let mut context = DocumentContext::default();
    let mut current = origin.object;
    for _ in 0..HEIGHT_MAXIMUM {
        if current == origin.document {
            context.containers.reverse();
            return context;
        }
        let Some(view) = mirror.accessible_object(current) else {
            break;
        };
        context.visit(mirror, view);
        let Some(parent) = view
            .as_domain()
            .parent_node
            .filter(|parent| *parent != current)
        else {
            break;
        };
        current = parent;
    }
    DocumentContext::default()
}

impl DocumentContext {
    // Takes only current containers and cells from the chain.
    fn visit(&mut self, mirror: &Mirror, view: ViewObject<'_>) {
        if view.obsolete(option_flags::OBSOLETE_ROLE | option_flags::OBSOLETE_STATES)
            || !object_current(view.states)
        {
            return;
        }
        if self.cell.is_none() {
            self.cell = web_cell(mirror, view);
        }
        if self.containers.len() < MAXIMUM_WEB_CONTEXTS {
            let xml_roles = attribute(mirror, view, "xml-roles");
            if let Some(kind) = WebContainer::from_role(view.role, xml_roles) {
                self.containers.push(Container {
                    object: view.id,
                    kind,
                });
            }
        }
    }
}

// Reads the row declared in the cell or in its row, and the cell's column.
fn web_cell(mirror: &Mirror, view: ViewObject<'_>) -> Option<WebCell> {
    if !matches!(
        view.role,
        Role::SpreadsheetCell | Role::HeaderOfColumnOfTable | Role::HeaderOfRowOfTable
    ) {
        return None;
    }
    let column = attribute(mirror, view, "colindex")?;
    let row = attribute(mirror, view, "rowindex").or_else(|| {
        let parent = mirror.accessible_object(view.as_domain().parent_node?)?;
        (parent.role == Role::Row)
            .then(|| attribute(mirror, parent, "rowindex"))
            .flatten()
    })?;
    let position = TablePosition::new(
        row.parse::<i32>().ok()?.checked_sub(1)?,
        column.parse::<i32>().ok()?.checked_sub(1)?,
    )?;
    Some(WebCell {
        object: view.id,
        position,
    })
}

// Excludes expired attributes when interpreting the document.
fn attribute<'a>(mirror: &'a Mirror, view: ViewObject<'_>, key: &str) -> Option<&'a str> {
    if view.obsolete(option_flags::OBSOLETE_ATTRIBUTES) {
        return None;
    }
    mirror.attributes(view.id)?.retrieve_value(key)
}
