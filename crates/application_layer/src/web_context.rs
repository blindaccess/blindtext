//! Announces container boundaries when moving the web cursor.

use std::fmt;

use accessible_mirror::{
    Mirror, ViewObject,
    navigation_target::{HEIGHT_MAXIMUM, in_password},
    option_flags,
};
use domain::{ObjectId, Role, TablePosition, WebContainer, object_current};
use messages::{
    language::SessionLanguage,
    web::{write_web_cell_position, write_web_container},
};

/// How many containers are told at most when many of them change at once, the nearest ones.
const MAXIMUM_TOLD: usize = 12;

/// Identifies the document and the object under the reading cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WebContextOrigin {
    pub document: ObjectId,
    pub object: ObjectId,
}

// Keeps the identifier and the type so the exit can also be announced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Container {
    object: ObjectId,
    kind: WebContainer,
}

// Keeps the ARIA coordinates of the reviewed cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WebCell {
    object: ObjectId,
    position: TablePosition,
}

/// Groups the chain of zones and the position the table publishes.
#[derive(Debug, Default)]
pub struct DocumentContext {
    containers: Vec<Container>,
    cell: Option<WebCell>,
}

// What is above an object, and whether everything of it is of now.
struct Chain {
    context: DocumentContext,
    is_certain: bool,
}

/// Remembers the chain of containers that the web cursor already announced.
#[derive(Debug, Default)]
pub struct WebContext {
    origin: Option<WebContextOrigin>,
    context: DocumentContext,
}

impl WebContext {
    /// Closes the inner containers before opening the new ones.
    ///
    /// # Errors
    ///
    /// If the output cannot be written.
    pub fn write_transition(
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

    /// Writes what a move would say without moving; `None` when nothing new is known of the place.
    ///
    /// # Errors
    ///
    /// If the output cannot be written.
    pub fn write_change(
        &self,
        output: &mut impl fmt::Write,
        mirror: &Mirror,
        origin: WebContextOrigin,
        language: SessionLanguage,
    ) -> Result<Option<DocumentContext>, fmt::Error> {
        let chain = chain(mirror, origin);
        // the same object may have another place by now, but not while part of it is unknown
        if self.origin == Some(origin) && !chain.is_certain {
            return Ok(None);
        }
        let current = chain.context;
        let previous = &self.context;
        let common = previous
            .containers
            .iter()
            .zip(&current.containers)
            .take_while(|(a, b)| a == b)
            .count();
        let left = previous.containers[common..].iter().rev();
        for &previous in left.take(MAXIMUM_TOLD) {
            write_container(output, mirror, previous, language, false)?;
        }
        let entered = &current.containers[common..];
        for &container in &entered[entered.len().saturating_sub(MAXIMUM_TOLD)..] {
            write_container(output, mirror, container, language, true)?;
        }
        if let Some(cell) = current.cell.filter(|cell| Some(*cell) != previous.cell) {
            write_web_cell_position(output, language, cell.position)?;
        }
        Ok(Some(current))
    }
}

// Keeps the container's role, and takes its name of now while it is still that container.
fn write_container(
    output: &mut impl fmt::Write,
    mirror: &Mirror,
    container: Container,
    language: SessionLanguage,
    entering: bool,
) -> fmt::Result {
    let name = mirror
        .accessible_object(container.object)
        .filter(|view| lends_name(mirror, *view, container.kind))
        .and_then(|view| view.as_domain().object_name);
    write_web_container(output, language, container.kind, name, entering)
}

// Tell whether the name of an object is still the one of a container of this kind.
fn lends_name(mirror: &Mirror, view: ViewObject<'_>, kind: WebContainer) -> bool {
    is_current(view)
        && !view.role.is_private()
        && !in_password(mirror, view.id)
        && (kind_of(mirror, view) == Some(kind)
            || WebContainer::depends_on_attributes(view.role)
                && view.obsolete(option_flags::OBSOLETE_ATTRIBUTES))
}

// The role and the states of an object are the ones of now.
fn is_current(view: ViewObject<'_>) -> bool {
    !view.obsolete(option_flags::OBSOLETE_ROLE | option_flags::OBSOLETE_STATES)
        && object_current(view.states)
}

// The container that an object is, if it is one.
fn kind_of(mirror: &Mirror, view: ViewObject<'_>) -> Option<WebContainer> {
    WebContainer::from_role(view.role, attribute(mirror, view, "xml-roles"))
}

// Goes up through current parents to the queried web root.
fn chain(mirror: &Mirror, origin: WebContextOrigin) -> Chain {
    let mut context = DocumentContext::default();
    let mut is_certain = true;
    let mut current = origin.object;
    for _ in 0..HEIGHT_MAXIMUM {
        if current == origin.document {
            context.containers.reverse();
            return Chain {
                context,
                is_certain,
            };
        }
        let Some(view) = mirror.accessible_object(current) else {
            break;
        };
        is_certain &= is_current(view) && !view.obsolete(option_flags::OBSOLETE_ATTRIBUTES);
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
    Chain {
        context: DocumentContext::default(),
        is_certain: false,
    }
}

impl DocumentContext {
    // Takes only current containers and cells from the chain.
    fn visit(&mut self, mirror: &Mirror, view: ViewObject<'_>) {
        if !is_current(view) {
            return;
        }
        if self.cell.is_none() {
            self.cell = web_cell(mirror, view);
        }
        if let Some(kind) = kind_of(mirror, view) {
            self.containers.push(Container {
                object: view.id,
                kind,
            });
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

#[cfg(test)]
mod tests {
    use super::*;
    use accessible_mirror::{attributes::add_attribute, test_objects::mirror_with};

    const SENDER: &str = ":1.7";

    // What is said on leaving a list whose object has this role and this name now.
    fn leave(role: Role) -> String {
        let mut mirror = mirror_with(SENDER, "/page", "", Role::DocumentWeb);
        let mut add = |path, parent, role: Role, name| {
            let mut object = mirror.edit(SENDER, path).unwrap();
            object.index_card(name, "", 0, Some((SENDER, parent)));
            object.role(role.number());
            object.states(domain::StateSet::default());
            object.interfaces(accessible_mirror::interfaces::Interfaces::default());
        };
        add("/list", "/page", Role::List, "Fruits");
        add("/item", "/list", Role::Paragraph, "");
        add("/after", "/page", Role::Paragraph, "");
        let origin = |mirror: &Mirror, path| WebContextOrigin {
            document: mirror.id_of(SENDER, "/page").unwrap(),
            object: mirror.id_of(SENDER, path).unwrap(),
        };
        let mut context = WebContext::default();
        let mut said = String::new();
        let language = SessionLanguage::English;
        let place = origin(&mirror, "/item");
        context
            .write_transition(&mut said, &mirror, place, language)
            .unwrap();
        assert!(said.contains("Fruits"));
        let mut object = mirror.edit(SENDER, "/list").unwrap();
        object.index_card("hunter2", "", 0, Some((SENDER, "/page")));
        object.role(role.number());
        said.clear();
        let place = origin(&mirror, "/after");
        context
            .write_transition(&mut said, &mirror, place, language)
            .unwrap();
        said
    }

    // A list that turned into a password is left without saying the name that it has now.
    #[test]
    fn a_container_that_is_another_thing_does_not_lend_its_name() {
        assert!(leave(Role::List).contains("hunter2"));
        for role in [Role::FieldOfPassword, Role::Caption] {
            let said = leave(role);
            assert!(!said.is_empty() && !said.contains("hunter2"), "{said}");
        }
    }

    // Moving between two deep lists only tells the one that changes, and a long way tells the nearest.
    #[test]
    fn a_deep_list_tells_only_what_changes() {
        let mut mirror = mirror_with(SENDER, "/page", "", Role::DocumentWeb);
        let mut add = |path: &str, parent: &str, role: Role, name: &str| {
            let mut object = mirror.edit(SENDER, path).unwrap();
            object.index_card(name, "", 0, Some((SENDER, parent)));
            object.role(role.number());
            object.states(domain::StateSet::default());
            object.interfaces(accessible_mirror::interfaces::Interfaces::default());
        };
        let mut parent = "/page".to_owned();
        for level in 1..=13 {
            let list = format!("/list{level}");
            add(&list, &parent, Role::List, &format!("level{level}."));
            add(&format!("/text{level}"), &list, Role::Paragraph, "");
            parent = list;
        }
        let mut context = WebContext::default();
        let mut told = |level: u32| {
            let origin = WebContextOrigin {
                document: mirror.id_of(SENDER, "/page").unwrap(),
                object: mirror.id_of(SENDER, &format!("/text{level}")).unwrap(),
            };
            let mut said = String::new();
            context
                .write_transition(&mut said, &mirror, origin, SessionLanguage::English)
                .unwrap();
            (1..=13)
                .filter(|level| said.contains(&format!("level{level}.")))
                .collect::<Vec<_>>()
        };
        assert_eq!(told(12), (1..=12).collect::<Vec<_>>());
        assert_eq!(told(13), [13]);
        assert_eq!(told(12), [13]);
        assert_eq!(told(1), (2..=12).collect::<Vec<_>>());
        assert_eq!(told(13), (2..=13).collect::<Vec<_>>());
    }

    // The table gives the same cell to another row, and its new place is told once.
    #[test]
    fn a_cell_that_changes_its_row_is_told_again() {
        let mut mirror = mirror_with(SENDER, "/page", "", Role::DocumentWeb);
        let place = |mirror: &mut Mirror, row: &str| {
            let mut object = mirror.edit(SENDER, "/cell").unwrap();
            object.index_card("", "", 0, Some((SENDER, "/page")));
            object.role(Role::SpreadsheetCell.number());
            object.states(domain::StateSet::default());
            object.interfaces(accessible_mirror::interfaces::Interfaces::default());
            let mut bundle = Vec::new();
            for (key, value) in [("rowindex", row), ("colindex", "3")] {
                assert!(add_attribute(&mut bundle, key, value));
            }
            object.attributes(&bundle);
        };
        place(&mut mirror, "2");
        let origin = WebContextOrigin {
            document: mirror.id_of(SENDER, "/page").unwrap(),
            object: mirror.id_of(SENDER, "/cell").unwrap(),
        };
        let mut context = WebContext::default();
        let mut read = |mirror: &Mirror| {
            let mut said = String::new();
            context
                .write_transition(&mut said, mirror, origin, SessionLanguage::English)
                .unwrap();
            said
        };
        assert!(read(&mirror).contains('2'));
        assert_eq!(read(&mirror), "");
        place(&mut mirror, "5");
        assert!(read(&mirror).contains('5'));
        assert_eq!(read(&mirror), "");
    }
}
