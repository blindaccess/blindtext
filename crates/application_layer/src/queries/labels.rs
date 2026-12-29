//! How an application names itself, and what it is made with.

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
        self.family() == Toolkit::Qt
    }

    /// Check whether the provider declared GTK.
    #[must_use]
    pub fn is_gtk(&self) -> bool {
        self.family() == Toolkit::Gtk
    }

    /// The family of the declared toolkit.
    #[must_use]
    pub fn family(&self) -> Toolkit {
        Toolkit::of_name(self.toolkit())
    }
}

/// where the name of a label came from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceLabel {
    /// the `ToolkitName` property of the application.
    Toolkit,
    /// the application did not state its toolkit: it is the name of its root object.
    ApplicationInstance,
}

/// Families of applications with their own behavior.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toolkit {
    Gtk,
    Qt,
    Other,
    Unknown,
}

impl Toolkit {
    /// The family of the name that an application gives.
    #[must_use]
    pub fn of_name(toolkit: Option<&str>) -> Self {
        let Some(name) = toolkit else {
            return Self::Unknown;
        };
        let starts_with = |family: &str| {
            name.as_bytes()
                .get(..family.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(family.as_bytes()))
        };
        if starts_with("qt") {
            Self::Qt
        } else if starts_with("gtk") {
            Self::Gtk
        } else {
            Self::Other
        }
    }
}
