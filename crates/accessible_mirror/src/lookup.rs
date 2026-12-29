//! The questions that the mirror answers by itself about an object.

use domain::{ObjectId, StateSet};

use super::attributes::{Attributes, Relations};
use super::interfaces::Interfaces;
use super::item_set::Mirror;
use super::table::{Field, TableApplication, UNKNOWN};
use super::view::{ApplicationId, ViewObject};
use super::{option_flags, web_role};

impl Mirror {
    /// The identifier of an object by its bus name and its path.
    #[must_use]
    pub fn id_of(&self, bus: &str, file_path: &str) -> Option<ObjectId> {
        let table = self.table(self.application_layer(bus)?)?;
        let slot_index = table.look_up(file_path)?;
        ObjectId::new(table.slot_index(slot_index)?.id)
    }

    /// Where an object is: its application and its slot.
    pub(super) fn locate(&self, id: ObjectId) -> Option<(ApplicationId, &TableApplication, u32)> {
        let destination = self.shared_value.global.look_up(id.input_value())?;
        let buffer_capacity = u32::try_from(self.limits.objects_per_application).ok()?;
        let application_layer =
            ApplicationId(u16::try_from(destination.checked_div(buffer_capacity)?).ok()?);
        let slot_index = destination.checked_rem(buffer_capacity)?;
        let table = self.table(application_layer)?;
        // The identifier must remain the one of the slot.
        (table.slot_index(slot_index)?.id == id.input_value()).then_some((
            application_layer,
            table,
            slot_index,
        ))
    }

    /// The application an object belongs to.
    #[must_use]
    pub fn application_of(&self, id: ObjectId) -> Option<ApplicationId> {
        self.locate(id)
            .map(|(application_layer, _, _)| application_layer)
    }

    /// Bus name and path of an object.
    #[must_use]
    pub fn reference(&self, id: ObjectId) -> Option<(&str, &str)> {
        let (_, table, slot_index) = self.locate(id)?;
        Some((
            table.bus(),
            table.spoken_text(slot_index, Field::DirectoryPath)?,
        ))
    }

    /// The data of an object, or `None` if it is not there or only its path is known. Marks the
    /// object as used, so that eviction respects it.
    #[must_use]
    pub fn accessible_object(&self, id: ObjectId) -> Option<ViewObject<'_>> {
        let (application_layer, table, item_position) = self.locate(id)?;
        let r = table.slot_index(item_position)?;
        if r.has(option_flags::MARKER) {
            return None;
        }
        r.usage_text.set(true);
        let outdated = u16::from(self.index_outdated(r)) * option_flags::OBSOLETE_INDEX;
        Some(ViewObject {
            id,
            application_layer,
            role: web_role::role_in(table, item_position, r),
            states: StateSet::from_bits(r.states),
            object_name: table.arena().spoken_text(r.object_name),
            details: table.arena().spoken_text(r.details),
            parent_node: ObjectId::new(r.parent_node),
            amount_children: u32::try_from(r.children)
                .ok()
                .filter(|_| r.children != UNKNOWN),
            index_in_parent: u32::try_from(r.item_index)
                .ok()
                .filter(|_| r.item_index != UNKNOWN),
            interfaces: Interfaces::from_bits(r.interfaces),
            option_flags: r.option_flags | outdated,
        })
    }

    /// The known objects of an application, without the placeholders.
    pub fn objects_of(
        &self,
        application_layer: ApplicationId,
    ) -> impl Iterator<Item = ViewObject<'_>> {
        self.table(application_layer)
            .into_iter()
            .flat_map(move |table| {
                table
                    .slots()
                    .filter(|(_, slot_index)| slot_index.occupied())
                    .filter_map(move |(_, slot_index)| {
                        self.accessible_object(ObjectId::new(slot_index.id)?)
                    })
            })
    }

    /// Attributes of the object, if they were already requested.
    #[must_use]
    pub fn attributes(&self, id: ObjectId) -> Option<Attributes<'_>> {
        let (_, table, slot_index) = self.locate(id)?;
        table
            .bytes(slot_index, Field::Attributes)
            .map(Attributes::new)
    }

    /// Relations of the object, if they were already requested.
    #[must_use]
    pub fn relations(&self, id: ObjectId) -> Option<Relations<'_>> {
        let (_, table, slot_index) = self.locate(id)?;
        table
            .bytes(slot_index, Field::Relations)
            .map(Relations::new)
    }
}
