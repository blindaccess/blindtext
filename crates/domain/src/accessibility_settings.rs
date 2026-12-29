//! Pure decision on the two gsettings keys that announce accessibility (d28).
//!
//! `toolkit-accessibility` makes toolkits and browsers activate their bridge (and AT-SPI sets
//! `IsEnabled`). `screen-reader-enabled` announces a reader: gnome-session starts orca with it, so
//! it is only requested on purpose and never when orca would start by itself.

/// a gsettings key that the reader knows how to touch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeySetting {
    /// `org.gnome.desktop.interface toolkit-accessibility`.
    ToolkitAccessibility,
    /// `org.gnome.desktop.a11y.applications screen-reader-enabled`.
    ScreenReaderEnabled,
}

impl KeySetting {
    /// gsettings schema of the key.
    #[must_use]
    pub const fn schema(self) -> &'static str {
        match self {
            Self::ToolkitAccessibility => "org.gnome.desktop.interface",
            Self::ScreenReaderEnabled => "org.gnome.desktop.a11y.applications",
        }
    }

    /// name of the key within the schema.
    #[must_use]
    pub const fn keycode(self) -> &'static str {
        match self {
            Self::ToolkitAccessibility => "toolkit-accessibility",
            Self::ScreenReaderEnabled => "screen-reader-enabled",
        }
    }
}

/// what the user asked for. Everything is off by default: nothing is touched.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RequestSettings {
    /// set `toolkit-accessibility` to true (old systems).
    pub toolkit: bool,
    /// set `screen-reader-enabled` to true.
    pub screen_reader: bool,
    /// set `screen-reader-enabled` even though orca starts by itself with that key.
    pub even_with_orca: bool,
}

/// what was found in the session. `None` is a key that could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsSituation {
    pub toolkit: Option<bool>,
    pub screen_reader: Option<bool>,
    /// orca has an active autostart entry conditioned on `screen-reader-enabled`.
    pub orca_would_launch: bool,
}

/// a decided write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangeSetting {
    pub keycode: KeySetting,
    pub previous: bool,
    pub new_item: bool,
}

/// why a requested key is not touched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReasonOmission {
    /// already held what was requested.
    AlreadyActive,
    /// the key could not be read (schema missing or `gsettings` not responding).
    NoCouldRead,
    /// orca would start with this key and it was not requested to accept that.
    OrcaWouldLaunch,
}

/// result of deciding: what to write, what was left, and why.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanSettings {
    /// in the order they are written; restoring goes in reverse order.
    pub changes: Vec<ChangeSetting>,
    pub skipped_items: Vec<(KeySetting, ReasonOmission)>,
}

/// Decides what to write. It only raises keys to true and never lowers one.
#[must_use]
pub fn decide_settings(
    command_request: RequestSettings,
    situacion: SettingsSituation,
) -> PlanSettings {
    let mut plan = PlanSettings::default();
    if command_request.toolkit {
        decide_key(
            &mut plan,
            KeySetting::ToolkitAccessibility,
            situacion.toolkit,
            None,
        );
    }
    if command_request.screen_reader {
        let veto = (situacion.orca_would_launch && !command_request.even_with_orca)
            .then_some(ReasonOmission::OrcaWouldLaunch);
        decide_key(
            &mut plan,
            KeySetting::ScreenReaderEnabled,
            situacion.screen_reader,
            veto,
        );
    }
    plan
}

fn decide_key(
    plan: &mut PlanSettings,
    keycode: KeySetting,
    current_item: Option<bool>,
    veto: Option<ReasonOmission>,
) {
    match (current_item, veto) {
        (None, _) => plan
            .skipped_items
            .push((keycode, ReasonOmission::NoCouldRead)),
        (Some(true), _) => plan
            .skipped_items
            .push((keycode, ReasonOmission::AlreadyActive)),
        (Some(false), Some(reason_code)) => plan.skipped_items.push((keycode, reason_code)),
        (Some(false), None) => plan.changes.push(ChangeSetting {
            keycode,
            previous: false,
            new_item: true,
        }),
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    const OFF: SettingsSituation = SettingsSituation {
        toolkit: Some(false),
        screen_reader: Some(false),
        orca_would_launch: false,
    };

    fn ask_for(toolkit: bool, screen_reader: bool, even_with_orca: bool) -> RequestSettings {
        RequestSettings {
            toolkit,
            screen_reader,
            even_with_orca,
        }
    }

    #[test]
    fn no_request_leaves_state_untouched() {
        assert_eq!(
            decide_settings(RequestSettings::default(), OFF),
            PlanSettings::default()
        );
    }

    #[test]
    fn requests_both_values_and_writes_them_in_order() {
        let plan = decide_settings(ask_for(true, true, false), OFF);
        let key_codes: Vec<_> = plan.changes.iter().map(|c| c.keycode).collect();
        assert_eq!(
            key_codes,
            [
                KeySetting::ToolkitAccessibility,
                KeySetting::ScreenReaderEnabled
            ]
        );
        assert!(plan.changes.iter().all(|c| !c.previous && c.new_item));
        assert_eq!(plan.skipped_items.len(), 0);
    }

    #[test]
    fn already_active_key_is_not_written() {
        let situacion = SettingsSituation {
            toolkit: Some(true),
            ..OFF
        };
        let plan = decide_settings(ask_for(true, false, false), situacion);
        assert_eq!(plan.changes.len(), 0);
        assert_eq!(
            plan.skipped_items,
            [(
                KeySetting::ToolkitAccessibility,
                ReasonOmission::AlreadyActive
            )]
        );
    }

    #[test]
    fn reader_is_skipped_when_orca_starts() {
        let situacion = SettingsSituation {
            orca_would_launch: true,
            ..OFF
        };
        let plan = decide_settings(ask_for(true, true, false), situacion);
        assert_eq!(plan.changes.len(), 1);
        assert_eq!(plan.changes[0].keycode, KeySetting::ToolkitAccessibility);
        assert_eq!(
            plan.skipped_items,
            [(
                KeySetting::ScreenReaderEnabled,
                ReasonOmission::OrcaWouldLaunch
            )]
        );
    }

    #[test]
    fn accepting_orca_lifts_veto() {
        let situacion = SettingsSituation {
            orca_would_launch: true,
            ..OFF
        };
        let plan = decide_settings(ask_for(false, true, true), situacion);
        assert_eq!(plan.changes.len(), 1);
        assert_eq!(plan.changes[0].keycode, KeySetting::ScreenReaderEnabled);
    }

    #[test]
    fn unreadable_key_is_skipped_without_output() {
        let situacion = SettingsSituation {
            screen_reader: None,
            ..OFF
        };
        let plan = decide_settings(ask_for(false, true, true), situacion);
        assert_eq!(plan.changes.len(), 0);
        assert_eq!(
            plan.skipped_items,
            [(KeySetting::ScreenReaderEnabled, ReasonOmission::NoCouldRead)]
        );
    }

    #[test]
    fn schemas_and_keys_match_gsettings() {
        assert_eq!(
            KeySetting::ToolkitAccessibility.schema(),
            "org.gnome.desktop.interface"
        );
        assert_eq!(
            KeySetting::ToolkitAccessibility.keycode(),
            "toolkit-accessibility"
        );
        assert_eq!(
            KeySetting::ScreenReaderEnabled.schema(),
            "org.gnome.desktop.a11y.applications"
        );
        assert_eq!(
            KeySetting::ScreenReaderEnabled.keycode(),
            "screen-reader-enabled"
        );
    }
}
