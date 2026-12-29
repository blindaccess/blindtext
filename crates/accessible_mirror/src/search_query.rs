//! What the mirror needs to store the result of a standalone query or of a batch, and to decide
//! what to query.
//!
//! Queries arrive over the bus; this does not talk to the bus. Each write clears the stale bit
//! of the data it writes.

use domain::{ObjectId, StateSet};

use super::arena::{MAXIMUM_TEXT, crop};
use super::error::ErrorMirror;
use super::interfaces::Interfaces;
use super::item_set::{Mirror, PATH_NULL, PATH_ROOT};
use super::late_changes::{Asked, Question};
use super::table::{BIT_DEFUNCT, Field, Shared, TableApplication, UNKNOWN};
use crate::option_flags;

/// Bits that, while any of them is set, leave the object as a simple placeholder.
const DATA_MINIMUM: u16 = option_flags::OBSOLETE_ROLE
    | option_flags::OBSOLETE_STATES
    | option_flags::OBSOLETE_NAME
    | option_flags::OBSOLETE_DESCRIPTION
    | option_flags::OBSOLETE_PARENT
    | option_flags::OBSOLETE_CHILDREN
    | option_flags::OBSOLETE_INTERFACES;

/// What still needs to be requested from an object: one mark per request.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlanQuery {
    /// Name, description, parent, and child count (`Properties.GetAll` of `Accessible`).
    pub index_card: bool,
    pub item_index: bool,
    pub role: bool,
    pub states: bool,
    pub interfaces: bool,
    pub attributes: bool,
    pub relations: bool,
}

impl PlanQuery {
    /// Nothing is missing: it is answered without leaving the process.
    #[must_use]
    pub const fn blank(&self) -> bool {
        !(self.index_card
            || self.item_index
            || self.role
            || self.states
            || self.interfaces
            || self.attributes
            || self.relations)
    }

    /// How many requests are needed.
    #[must_use]
    pub fn requests(&self) -> usize {
        [
            self.index_card,
            self.item_index,
            self.role,
            self.states,
            self.interfaces,
            self.attributes,
            self.relations,
        ]
        .iter()
        .filter(|does_missing| **does_missing)
        .count()
    }
}

/// Writes queried data on an object, which is created as a placeholder if it was not there.
pub struct EditorObject<'e> {
    table: &'e mut TableApplication,
    shared_value: &'e mut Shared,
    slot_index: u32,
    /// Which question its data answer, and the order of the siblings when it was sent.
    asked: Asked,
    order: u32,
}

/// A property of the card of an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Property<'a> {
    Name(&'a str),
    Description(&'a str),
    /// How many children it has. A negative number is unknown.
    Children(i32),
    /// The bus and the path of its parent, if the answer has them.
    Parent(Option<(&'a str, &'a str)>),
}

/// Where the object's parent ended up and which flags apply: stale if the reply carried no parent
/// or it could not be interned; external if the parent lives on another bus.
struct ParentResolved {
    id: u32,
    option_flags: u16,
}

/// Resolves the parent that arrived in a record. A parent from another bus or null has no
/// identifier in this table.
fn resolve_parent(
    table: &mut TableApplication,
    slot_index: u32,
    shared_value: &mut Shared,
    parent_node: Option<(&str, &str)>,
) -> ParentResolved {
    let mut solved_state = ParentResolved {
        id: 0,
        option_flags: 0,
    };
    match parent_node {
        Some((bus, file_path)) if file_path != PATH_NULL && bus == table.bus() => {
            match table.get_or_create(file_path, Some(slot_index), shared_value) {
                Ok((item_position, _)) => {
                    solved_state.id = table.slot_index(item_position).map_or(0, |p| p.id);
                }
                Err(_) => solved_state.option_flags |= option_flags::OBSOLETE_PARENT,
            }
        }
        Some((_, file_path)) if file_path != PATH_NULL => {
            solved_state.option_flags |= option_flags::PARENT_EXTERNAL;
        }
        Some(_) => {}
        None => solved_state.option_flags |= option_flags::OBSOLETE_PARENT,
    }
    solved_state
}

impl EditorObject<'_> {
    /// Says which question the data answer, because what an event said after it is newer.
    #[must_use]
    pub fn of_question(mut self, question: Question) -> Self {
        if let Some(slot) = self.table.slot_index(self.slot_index) {
            self.asked = slot.late.asked(question);
            self.order = slot.late.order(self.asked);
        }
        self
    }

    // Write the flags of an answer. The data that an event declared old meanwhile stay old.
    fn option_flags(&mut self, clean_up: u16, put: u16) {
        let table = &mut *self.table;
        if let Some(r) = table.slot_mut(self.slot_index) {
            let old = clean_up & r.option_flags & r.late.newer_data(self.asked);
            r.late.answered |= old;
            r.option_flags = (r.option_flags & !(clean_up & !old)) | put;
            if r.option_flags & DATA_MINIMUM & !r.late.answered == 0 {
                r.option_flags &= !option_flags::MARKER;
            }
            r.usage_text.set(true);
        }
    }

    /// The stored object.
    #[must_use]
    pub fn id(&self) -> Option<ObjectId> {
        self.table
            .slot_index(self.slot_index)
            .and_then(|r| ObjectId::new(r.id))
    }

    /// Writes the role.
    pub fn role(&mut self, role: u32) {
        if self.is_late(option_flags::OBSOLETE_ROLE) {
            return;
        }
        if let Some(r) = self.table.slot_mut(self.slot_index) {
            // a text that was asked before belongs to a moment that may have been private
            let is_private = |role| domain::Role::from_value(role).is_private();
            let was_private = !r.has(option_flags::MARKER) && is_private(r.role);
            if was_private || is_private(role) {
                r.late.note_private();
            }
            r.role = role;
        }
        self.option_flags(option_flags::OBSOLETE_ROLE, 0);
    }

    /// Writes the states of an answer and gives those that hold, because an event may be newer.
    pub fn states(&mut self, mut states: StateSet) -> StateSet {
        let mut put = 0;
        if let Some(r) = self.table.slot_mut(self.slot_index) {
            r.states = r.late.merge_states(self.asked, states.bits(), r.states);
            states = StateSet::from_bits(r.states);
            if r.states & BIT_DEFUNCT != 0 {
                put = option_flags::DEFUNCT;
            }
        }
        self.option_flags(option_flags::OBSOLETE_STATES | option_flags::DEFUNCT, put);
        states
    }

    // Tell whether an event has already brought something newer than this answer.
    fn is_late(&mut self, data: u16) -> bool {
        let slot = self.table.slot_index(self.slot_index);
        let brought = slot
            .is_some_and(|slot| slot.late.newer_data(self.asked) & data != 0 && !slot.has(data));
        if brought {
            self.option_flags(0, 0);
        }
        brought
    }

    /// Writes the interfaces.
    pub fn interfaces(&mut self, interfaces: Interfaces) {
        if self.is_late(option_flags::OBSOLETE_INTERFACES) {
            return;
        }
        if let Some(r) = self.table.slot_mut(self.slot_index) {
            r.interfaces = interfaces.bits();
        }
        self.option_flags(option_flags::OBSOLETE_INTERFACES, 0);
    }

    /// Writes the index in the parent; negative means unknown.
    pub fn item_index(&mut self, item_index: i32) {
        if self.is_late(option_flags::OBSOLETE_INDEX) {
            return;
        }
        if let Some(r) = self.table.slot_mut(self.slot_index) {
            r.item_index = if item_index >= 0 { item_index } else { UNKNOWN };
            // The siblings may have changed their order after the question.
            r.index_known = self.order;
        }
        self.option_flags(option_flags::OBSOLETE_INDEX, 0);
    }

    /// Writes one property of the card, which came alone.
    pub fn property(&mut self, property: Property<'_>) {
        match property {
            Property::Name(name) => self.object_name(name),
            Property::Description(description) => self.details(description),
            Property::Children(children) => self.children(children),
            Property::Parent(parent) => self.parent_node(parent),
        }
    }

    // Writes the name; if it does not fit in the arena, the object keeps a stale name.
    fn object_name(&mut self, object_name: &str) {
        if self.is_late(option_flags::OBSOLETE_NAME) {
            return;
        }
        let text = crop(object_name, MAXIMUM_TEXT).as_bytes();
        self.bundle(Field::Name, text, option_flags::OBSOLETE_NAME);
    }

    // Writes the description; if it does not fit, it is left stale.
    fn details(&mut self, details: &str) {
        if self.is_late(option_flags::OBSOLETE_DESCRIPTION) {
            return;
        }
        let text = crop(details, MAXIMUM_TEXT).as_bytes();
        self.bundle(Field::Description, text, option_flags::OBSOLETE_DESCRIPTION);
    }

    // writes the number of children; a negative one is unknown. The children that came or left after
    // the question are already counted.
    fn children(&mut self, children: i32) {
        if let Some(r) = self.table.slot_mut(self.slot_index)
            && r.late.newer_data(self.asked) & option_flags::OBSOLETE_CHILDREN == 0
        {
            r.children = if children >= 0 { children } else { UNKNOWN };
        }
        self.option_flags(option_flags::OBSOLETE_CHILDREN, 0);
    }

    // Writes the parent. A parent from another bus or null has no identifier in this table; with
    // no parent (`None`) the data is left stale and the stored one is not touched.
    fn parent_node(&mut self, parent_node: Option<(&str, &str)>) {
        if self.is_late(option_flags::OBSOLETE_PARENT) {
            return;
        }
        let solved_state =
            resolve_parent(self.table, self.slot_index, self.shared_value, parent_node);
        if parent_node.is_some()
            && let Some(r) = self.table.slot_mut(self.slot_index)
        {
            r.set_parent(solved_state.id);
        }
        self.option_flags(
            option_flags::OBSOLETE_PARENT | option_flags::PARENT_EXTERNAL,
            solved_state.option_flags,
        );
    }

    /// Writes name, description, child count, and parent at once, as they arrive in
    /// `Properties.GetAll`.
    pub fn index_card(
        &mut self,
        object_name: &str,
        details: &str,
        children: i32,
        parent_node: Option<(&str, &str)>,
    ) {
        self.object_name(object_name);
        self.details(details);
        self.children(children);
        self.parent_node(parent_node);
    }

    fn bundle(&mut self, data_field: Field, bundle: &[u8], obsolete: u16) {
        let stored_value = self
            .table
            .place_text(self.slot_index, data_field, bundle, self.shared_value)
            .is_ok();
        self.option_flags(obsolete, if stored_value { 0 } else { obsolete });
    }

    /// stores the packet of attributes (see `attributes::add_attribute`). An answer from before
    /// they changed is kept as an old one, and never takes the place of a newer one.
    pub fn attributes(&mut self, bundle: &[u8]) {
        if self.is_late(option_flags::OBSOLETE_ATTRIBUTES) {
            return;
        }
        self.bundle(Field::Attributes, bundle, option_flags::OBSOLETE_ATTRIBUTES);
    }

    /// Stores the relations packet (see `attributes::add_relation`).
    pub fn relations(&mut self, bundle: &[u8]) {
        if self.is_late(option_flags::OBSOLETE_RELATIONS) {
            return;
        }
        self.bundle(Field::Relations, bundle, option_flags::OBSOLETE_RELATIONS);
    }
}

impl Mirror {
    /// The object to write data to, creating it as a placeholder if it was not there. The
    /// application must be registered.
    ///
    /// # Errors
    /// The application is not registered, or there is no room even by evicting.
    pub fn edit(&mut self, bus: &str, file_path: &str) -> Result<EditorObject<'_>, ErrorMirror> {
        let application_layer = self
            .application_layer(bus)
            .ok_or(ErrorMirror::ApplicationUnknown)?;
        let (table, shared_value) = self
            .table_and_shared(application_layer)
            .ok_or(ErrorMirror::ApplicationUnknown)?;
        let (slot_index, _) = table.get_or_create(file_path, None, shared_value)?;
        if file_path == PATH_ROOT
            && let Some(r) = table.slot_mut(slot_index)
        {
            r.option_flags |= option_flags::ROOT;
        }
        let order = table.order_clock;
        Ok(EditorObject {
            table,
            shared_value,
            slot_index,
            asked: Asked::Last,
            order,
        })
    }

    /// What needs to be requested from an object to have everything the focus needs. `navigation_target` adds
    /// attributes and relations, which are only requested from the focused object. An object not
    /// even in the mirror needs everything. It does not count as a use of the object.
    #[must_use]
    pub fn plan_query(&self, bus: &str, file_path: &str, navigation_target: bool) -> PlanQuery {
        let project_data = self.application_layer(bus).and_then(|application_layer| {
            let table = self.table(application_layer)?;
            let item_position = table.look_up(file_path)?;
            table.slot_index(item_position)
        });
        let flags_object = project_data.map_or(option_flags::ALL_OBSOLETE, |r| r.option_flags);
        let known = project_data.is_some_and(|r| !r.has(option_flags::MARKER));
        let asks = |option_flag: u16| !known || flags_object & option_flag != 0;
        let outdated = project_data.is_some_and(|r| self.index_outdated(r));
        PlanQuery {
            index_card: !known
                || self.parent_is_gone(bus, file_path)
                || flags_object
                    & (option_flags::OBSOLETE_NAME
                        | option_flags::OBSOLETE_DESCRIPTION
                        | option_flags::OBSOLETE_PARENT
                        | option_flags::OBSOLETE_CHILDREN)
                    != 0,
            item_index: !known && project_data.is_none_or(|r| r.item_index == UNKNOWN)
                || outdated
                || flags_object & option_flags::OBSOLETE_INDEX != 0,
            role: asks(option_flags::OBSOLETE_ROLE),
            states: flags_object & option_flags::OBSOLETE_STATES != 0,
            interfaces: asks(option_flags::OBSOLETE_INTERFACES),
            attributes: navigation_target && flags_object & option_flags::OBSOLETE_ATTRIBUTES != 0,
            relations: navigation_target && flags_object & option_flags::OBSOLETE_RELATIONS != 0,
        }
    }

    /// The parent of an object as bus name and path, if the mirror knows it.
    #[must_use]
    pub fn parent_of(&self, bus: &str, file_path: &str) -> Option<(&str, &str)> {
        let id = self.id_of(bus, file_path)?;
        let parent_node = self.accessible_object(id)?.parent_node?;
        self.reference(parent_node)
    }
}
