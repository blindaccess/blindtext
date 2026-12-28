use super::super::extents::{component_extents_method, read_extents};
use super::{
    EndIndividual, MethodIndividual, RequestReview, ReviewScope, StateReview, Step,
    protocol::{Container, box_validated, sequence_length},
    skips_bounded_ranges,
};
use crate::batch::{ArgumentsBatch, INTERFACE_PROPERTIES, METHOD_PROPERTIES_GET};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_COMPONENT, INTERFACE_ORG_A11Y_ATSPI_TEXT,
    PROPERTY_ORG_A11Y_ATSPI_TEXT_CHARACTER_COUNT,
};
use crate::input_event::ReferenceObject;
use crate::mirror::{Extents, ExtentsRevision, table::option_flags};
use crate::service::{ErrorService, ServiceMirror};

impl RequestReview {
    // Reads the complete lines and uses the geometry only to group them.
    pub(in crate::service::batch) fn new_document_lines(
        accessible_object: ReferenceObject<'_>,
    ) -> Self {
        Self {
            scope: ReviewScope::Document,
            ..Self::new_item(accessible_object)
        }
    }
}

impl ServiceMirror {
    // Reuses the current box or requests only the geometry of this object.
    pub(super) fn start_review_bounds(
        &mut self,
        request: &mut RequestReview,
    ) -> Result<(), ErrorService> {
        let reference = ReferenceObject {
            sender: &request.accessible_object.sender,
            file_path: &request.accessible_object.file_path,
        };
        let id = self.mirror.id_de(reference.sender, reference.file_path);
        // Read logical lines directly when the object exposes no geometry interface.
        if request.scope == ReviewScope::Document
            && id
                .and_then(|id| self.mirror.accessible_object(id))
                .is_some_and(|view| {
                    !view.obsolete(option_flags::OBSOLETE_INTERFACES)
                        && !view.interfaces.has(INTERFACE_ORG_A11Y_ATSPI_COMPONENT)
                })
        {
            request.read_without_geometry();
            return Ok(());
        }
        let label = self.label_of(reference.sender);
        request
            .awakening
            .note_toolkit(label.and_then(|label| label.toolkit()));
        let known = id.and_then(|id| self.mirror.extents(id));
        if let Some(extents) =
            known.filter(|extents| !request.awakening.awaits_position(request.scope, *extents))
        {
            self.review_with_bounds(request, extents);
            return Ok(());
        }
        let source = id.and_then(|id| self.mirror.extents_revision(id));
        self.send_individual(
            &mut request.search_query,
            reference,
            component_extents_method(),
        )?;
        request.step = Step::PendingBounds(source);
        Ok(())
    }

    // Stores the reply if the geometry did not change while in flight.
    pub(super) fn advance_box_review(
        &mut self,
        request: &mut RequestReview,
        source: Option<ExtentsRevision>,
    ) -> Result<(), ErrorService> {
        match self.advance_individual(&mut request.search_query, read_extents)? {
            EndIndividual::InProgress => {}
            EndIndividual::Response(Some(extents))
                if request.awakening.awaits_position(request.scope, extents) =>
            {
                request.step = Step::Container;
            }
            EndIndividual::Response(Some(extents)) => {
                if source.is_some_and(|source| !self.mirror.store_extents(source, extents)) {
                    request.step = Step::Container;
                } else {
                    self.review_with_bounds(request, extents);
                }
            }
            _ if request.scope == ReviewScope::Document => request.read_without_geometry(),
            _ => request.incomplete(),
        }
        Ok(())
    }

    // Queries the length before walking the lines.
    pub(super) fn advance_length_review(
        &mut self,
        request: &mut RequestReview,
        view: Container,
    ) -> Result<(), ErrorService> {
        let method = MethodIndividual {
            interface: INTERFACE_PROPERTIES,
            member: METHOD_PROPERTIES_GET,
            call_arguments: ArgumentsBatch::TwoTexts(
                INTERFACE_ORG_A11Y_ATSPI_TEXT,
                PROPERTY_ORG_A11Y_ATSPI_TEXT_CHARACTER_COUNT,
            ),
        };
        match self.query_review(request, method, sequence_length)? {
            EndIndividual::InProgress => {}
            EndIndividual::Response(Some(0)) => request.complete(StateReview::CompleteState),
            EndIndividual::Response(Some(quantity)) => {
                request.sequence_length = quantity;
                request.step = if request.without_geometry || request.scope == ReviewScope::Document
                {
                    Step::Line(view, 0)
                } else {
                    Step::Point(view, 0)
                };
            }
            _ => request.incomplete(),
        }
        Ok(())
    }

    // Chooses how to read the text inside the provider's box.
    fn review_with_bounds(&self, request: &mut RequestReview, extents: Extents) {
        let toolkit = self
            .label_of(&request.accessible_object.sender)
            .and_then(|label| label.toolkit());
        request.chromium = toolkit.is_some_and(|toolkit| toolkit.eq_ignore_ascii_case("chromium"));
        if geometry_unknown(extents) {
            request.read_without_geometry();
            return;
        }
        let Some(view) = box_validated(extents.x, extents.y, extents.width, extents.height) else {
            if request.scope == ReviewScope::Document {
                request.read_without_geometry();
                return;
            }
            request.incomplete();
            return;
        };
        request.without_geometry = false;
        if request.scope == ReviewScope::Document {
            request.step = Step::Length(view);
            return;
        }
        request.step = if request.chromium || toolkit.is_some_and(skips_bounded_ranges) {
            Step::Length(view)
        } else {
            Step::Bounded(view)
        };
    }
}

impl RequestReview {
    // Starts from the first line when the provider lacks coordinates.
    pub(super) fn read_without_geometry(&mut self) {
        self.without_geometry = true;
        self.step = Step::Length(Container {
            x: 0,
            y: 0,
            width: 1,
            high: 1,
        });
    }
}

// Firefox on Wayland returns -1 in all four measurements: it does not know where the object is.
pub(super) fn geometry_unknown(extents: Extents) -> bool {
    [extents.x, extents.y, extents.width, extents.height] == [-1; 4]
}
