//! Identify Electron applications by their accessible root names.

/// Known application families that share Chromium's toolkit label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElectronApplication {
    VisualStudioCode,
    Slack,
    Discord,
    Obsidian,
}

impl ElectronApplication {
    /// Require a complete application name, independent of the window title.
    #[must_use]
    pub fn from_root_name(name: &str) -> Option<Self> {
        [
            ("code", Self::VisualStudioCode),
            ("Code - OSS", Self::VisualStudioCode),
            ("code-oss", Self::VisualStudioCode),
            ("code-insiders", Self::VisualStudioCode),
            ("Visual Studio Code", Self::VisualStudioCode),
            ("VSCodium", Self::VisualStudioCode),
            ("Slack", Self::Slack),
            ("Discord", Self::Discord),
            ("Obsidian", Self::Obsidian),
        ]
        .into_iter()
        .find_map(|(candidate, app)| name.eq_ignore_ascii_case(candidate).then_some(app))
    }

    /// Restrict the editor announcement to Monaco text input controls.
    #[must_use]
    pub fn is_code_editor(self, classes: &str) -> bool {
        self == Self::VisualStudioCode
            && classes
                .split_ascii_whitespace()
                .any(|class| matches!(class, "native-edit-context" | "inputarea"))
    }
}

#[cfg(test)]
mod test_suite {
    use super::ElectronApplication;

    // A toolkit label or a file title cannot identify the application.
    #[test]
    fn requires_an_electron_root_name() {
        for name in ["Chromium", "filename - Visual Studio Code", "Code browser"] {
            assert_eq!(ElectronApplication::from_root_name(name), None);
        }
        for name in ["code", "Code - OSS", "VSCodium"] {
            assert_eq!(
                ElectronApplication::from_root_name(name),
                Some(ElectronApplication::VisualStudioCode)
            );
        }
    }

    // Exclude search boxes and embedded editors in other Electron applications.
    #[test]
    fn distinguishes_editor_input_from_search() {
        assert!(ElectronApplication::VisualStudioCode.is_code_editor("native-edit-context"));
        assert!(
            ElectronApplication::VisualStudioCode
                .is_code_editor("inputarea monaco-mouse-cursor-text")
        );
        assert!(!ElectronApplication::VisualStudioCode.is_code_editor("search-inputarea"));
        assert!(!ElectronApplication::Slack.is_code_editor("native-edit-context"));
    }
}
