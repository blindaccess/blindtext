//! The window of a control that got the focus before its window was in the mirror.

use accessible_mirror::navigation_target::ancestors_in;
use domain::Role;

use super::super::ReaderLoop;
use super::super::spoken_text::{AncestorPresentation, write_ancestors, write_window_title};
use super::PendingBatch;
use application_layer::{
    known_objects::shell::panel_in, spoken_focus::AncestorChain, window_notice::ActivatedWindow,
};

impl ReaderLoop {
    // The object of a focus that nobody said is known now. It may be another paragraph of a text.
    pub(super) fn meet_focus(&mut self, pending: &mut PendingBatch) {
        if !pending.only_error && !pending.declared_value.annotated {
            pending.declared_value = self.said_of_met_focus(pending.declared_value);
        }
    }

    // Keep a window and its title for the phrase that this batch completes.
    pub(in super::super) fn defer_titled_window(&mut self, window: Option<ActivatedWindow>) {
        if let Some(batch) = self.details.pending.as_mut() {
            batch.window = window;
        }
    }

    // Say the window of a control that arrived before its window was known.
    pub(super) fn write_deferred_window(&mut self, window: Option<&ActivatedWindow>) {
        let mirror = self.desk.live.service_ref().mirror();
        let Some(id) = mirror.id_of(self.desk.bus.as_str(), self.desk.path.as_str()) else {
            return;
        };
        let chain = AncestorChain::read(|ids| ancestors_in(mirror, id, ids));
        let ancestors = chain.as_slice();
        let Some(position) = ancestors.iter().rposition(|&ancestor| {
            mirror.accessible_object(ancestor).is_some_and(|view| {
                // The frame inside a window has the name of its document, not of the window.
                matches!(
                    view.role,
                    Role::Pane | Role::Dialog | Role::WindowOfApplication
                ) && view.object_name.is_some_and(|name| !name.is_empty())
            })
        }) else {
            let language = self.desk.language;
            if let Some(said) =
                write_window_title(&mut self.desk.phrase, window, ancestors, mirror, language)
            {
                self.announcement.titled = Some(said);
            }
            return;
        };
        let pane = ancestors[position];
        let known = self.announcement.last_focus.ancestors.known();
        if known.as_slice().contains(&pane) {
            return;
        }
        let bus = self.desk.bus.as_str();
        let overview = panel_in(mirror, ancestors, bus);
        write_ancestors(
            &mut self.desk.phrase,
            &[pane],
            mirror,
            AncestorPresentation {
                overview,
                announced_overview: self.announcement.overview.announced(),
                include_child_count: false,
            },
            self.desk.language,
        );
        let last_focus = &mut self.announcement.last_focus;
        last_focus.ancestors.know(chain.up_to(position + 1));
    }
}
