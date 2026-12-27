//! the label of each application, to group measurements by toolkit (f06.037).
//!
//! the mirror does not keep which toolkit each application belongs to; the service reads it once,
//! when incorporating the application, and keeps it here. querying a label reserves no memory: it
//! is a linear search over the few live applications.

use crate::toolkit::ToolkitAdapter;

/// where the name of a label came from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceLabel {
    /// the `ToolkitName` property of the application.
    Toolkit,
    /// the application did not state its toolkit: it is the name of its root object.
    ApplicationInstance,
}

/// the name under which an application is grouped and where it came from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LabelApplication<'a> {
    pub object_name: &'a str,
    pub origin_state: SourceLabel,
}

impl<'a> LabelApplication<'a> {
    /// the toolkit, only if the label came from `ToolkitName`; if it came from the application
    /// name, the toolkit is unknown.
    #[must_use]
    pub const fn toolkit(&self) -> Option<&'a str> {
        match self.origin_state {
            SourceLabel::Toolkit => Some(self.object_name),
            SourceLabel::ApplicationInstance => None,
        }
    }

    /// Check whether the provider declared Qt.
    #[must_use]
    pub fn is_qt(&self) -> bool {
        self.toolkit_adapter() == ToolkitAdapter::Qt
    }

    /// Check whether the provider declared GTK.
    #[must_use]
    pub fn is_gtk(&self) -> bool {
        self.toolkit_adapter() == ToolkitAdapter::Gtk
    }

    /// Apply toolkit rules to the declared provider label.
    pub(crate) fn toolkit_adapter(&self) -> ToolkitAdapter {
        ToolkitAdapter::from_toolkit_name(self.toolkit())
    }
}

/// a live application and its label.
#[derive(Debug)]
struct Input {
    bus: String,
    object_name: String,
    origin_state: SourceLabel,
}

/// the text, if it carries anything besides spaces.
fn with_text(spoken_text: Option<&str>) -> Option<&str> {
    spoken_text.filter(|t| !t.trim().is_empty())
}

/// the labels of the incorporated applications.
#[derive(Debug, Default)]
pub(super) struct Labels {
    entries: Vec<Input>,
}

impl Labels {
    /// notes the label of an application: the toolkit if it stated one, and otherwise the
    /// application name. without either of the two it notes nothing. replaces the previous one from
    /// the same bus.
    pub(super) fn note(
        &mut self,
        bus: &str,
        toolkit: Option<&str>,
        application_layer: Option<&str>,
    ) {
        let (object_name, origin_state) = match (with_text(toolkit), with_text(application_layer)) {
            (Some(toolkit), _) => (toolkit, SourceLabel::Toolkit),
            (None, Some(application_layer)) => {
                (application_layer, SourceLabel::ApplicationInstance)
            }
            (None, None) => return,
        };
        self.remove_from(bus);
        self.entries.push(Input {
            bus: bus.to_owned(),
            object_name: object_name.to_owned(),
            origin_state,
        });
    }

    /// forgets the label of an application that has left.
    pub(super) fn remove_from(&mut self, bus: &str) {
        self.entries.retain(|input_entry| input_entry.bus != bus);
    }

    /// the label of the application, if known.
    pub(super) fn de(&self, bus: &str) -> Option<LabelApplication<'_>> {
        self.entries
            .iter()
            .find(|input_entry| input_entry.bus == bus)
            .map(|input_entry| LabelApplication {
                object_name: input_entry.object_name.as_str(),
                origin_state: input_entry.origin_state,
            })
    }
}

impl super::ServiceMirror {
    /// stores the toolkit of the application, or its name if it did not state the toolkit.
    pub(super) fn note_label(
        &mut self,
        application_layer: &crate::access_path::AccessibleObject,
        summary: &super::SummaryApplication,
    ) {
        let object_name = self
            .mirror
            .id_de(&summary.bus, &application_layer.file_path)
            .and_then(|id| self.mirror.accessible_object(id))
            .and_then(|accessible_object| accessible_object.object_name);
        self.labels.note(
            &summary.bus,
            summary.project_data.name_toolkit.as_deref(),
            object_name,
        );
    }

    pub(super) fn note_name_if_missing(&mut self, bus: &str) {
        if self.labels.de(bus).is_some() {
            return;
        }
        let object_name = self
            .mirror
            .id_de(bus, crate::applications::PATH_DESKTOP)
            .and_then(|id| self.mirror.accessible_object(id))
            .and_then(|accessible_object| accessible_object.object_name);
        self.labels.note(bus, None, object_name);
    }

    /// the toolkit of the application (or its name, if it did not state the toolkit), read when
    /// incorporating it.
    #[must_use]
    pub fn label_of(&self, bus: &str) -> Option<LabelApplication<'_>> {
        self.labels.de(bus)
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn same_name_on_new_bus_does_not_keep_old_toolkit() {
        use crate::mirror::LimitsMirror;
        use crate::service::{AtspiServiceConfig, ServiceMirror};
        use crate::session::SessionBus;
        use crate::tests_common::private_bus::BusPrivate;
        use std::time::Duration;

        let first_element = BusPrivate::new_item();
        let second_item = BusPrivate::new_item();
        let deadline = Duration::from_secs(2);
        let session =
            SessionBus::open_resource(&first_element.direction_value, deadline, |_| {}).unwrap();
        let mut service = ServiceMirror::new_item(
            session,
            first_element.direction_value.clone(),
            LimitsMirror::default(),
            AtspiServiceConfig::with_environment(Some("1")),
        )
        .unwrap();
        let object_name = ":1.2";
        service.labels.note(object_name, Some("GTK"), None);
        assert_eq!(
            service.label_of(object_name).unwrap().toolkit(),
            Some("GTK")
        );

        let session =
            SessionBus::open_resource(&second_item.direction_value, deadline, |_| {}).unwrap();
        service
            .replace_bus(session, second_item.direction_value.clone())
            .unwrap();
        assert!(service.label_of(object_name).is_none());
        service.shut().unwrap();
    }

    #[test]
    fn toolkit_name_takes_precedence_over_application_name() {
        let mut labels = Labels::default();
        labels.note(":1.5", Some("GTK"), Some("mi app"));
        let accessible_label = labels.de(":1.5").unwrap();
        assert_eq!(accessible_label.object_name, "GTK");
        assert_eq!(accessible_label.origin_state, SourceLabel::Toolkit);
    }

    #[test]
    fn uses_application_name_without_toolkit() {
        let mut labels = Labels::default();
        labels.note(":1.5", None, Some("mi app"));
        let accessible_label = labels.de(":1.5").unwrap();
        assert_eq!(accessible_label.object_name, "mi app");
        assert_eq!(
            accessible_label.origin_state,
            SourceLabel::ApplicationInstance
        );
        labels.note(":1.6", Some("  "), Some(""));
        assert_eq!(labels.de(":1.6"), None);
    }

    #[test]
    fn remarking_replaces_and_removal_forgets() {
        let mut labels = Labels::default();
        labels.note(":1.5", Some("GTK"), None);
        labels.note(":1.5", Some("Qt"), None);
        assert_eq!(labels.de(":1.5").unwrap().object_name, "Qt");
        labels.remove_from(":1.5");
        assert_eq!(labels.de(":1.5"), None);
    }
}
