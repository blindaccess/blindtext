//! What the reader knows of the field where a letter is typed.

use application_layer::known_objects::text_field::Field;

use crate::event_loop::ReaderLoop;

impl ReaderLoop {
    // Tell what is known of the focus.
    pub(in super::super) fn field_of_echo(&self) -> Field {
        let mirror = self.desk.live.service_ref().mirror();
        let view = mirror
            .id_of(self.desk.bus.as_str(), self.desk.path.as_str())
            .and_then(|id| mirror.accessible_object(id));
        Field::of_view(mirror, view.as_ref())
    }
}
