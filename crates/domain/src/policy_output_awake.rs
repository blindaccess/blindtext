//! pure policy to decide whether the audio output must be kept awake.

/// power source communicated by the host system.
///
/// Expresses only external power or battery; it does not describe the level, health, saving, the
/// charger, or a user preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceEnergy {
    External,
    Battery,
    Unrecognized,
}

/// When the silent audio output stays awake (decision 0127).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PolicyOutputAwake {
    /// The first sound never waits for the output.
    #[default]
    Always,
    /// The output rests only on battery.
    PluggedIn,
    /// The output rests with any power source.
    Never,
}

impl PolicyOutputAwake {
    /// Every choice, in the order that the user hears them.
    pub const ALL: [Self; 3] = [Self::Always, Self::PluggedIn, Self::Never];

    /// Say whether the silent output stays awake with this power source.
    #[must_use]
    pub const fn maintain_awake(self, source_object: SourceEnergy) -> bool {
        match self {
            Self::Always => true,
            Self::PluggedIn => !matches!(source_object, SourceEnergy::Battery),
            Self::Never => false,
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::{PolicyOutputAwake, SourceEnergy};

    #[test]
    fn complete_policy_and_source_matrix() {
        let cases = [
            (PolicyOutputAwake::Always, SourceEnergy::External, true),
            (PolicyOutputAwake::Always, SourceEnergy::Battery, true),
            (PolicyOutputAwake::Always, SourceEnergy::Unrecognized, true),
            (PolicyOutputAwake::PluggedIn, SourceEnergy::External, true),
            (PolicyOutputAwake::PluggedIn, SourceEnergy::Battery, false),
            (
                PolicyOutputAwake::PluggedIn,
                SourceEnergy::Unrecognized,
                true,
            ),
            (PolicyOutputAwake::Never, SourceEnergy::External, false),
            (PolicyOutputAwake::Never, SourceEnergy::Battery, false),
            (PolicyOutputAwake::Never, SourceEnergy::Unrecognized, false),
        ];
        for (policy, source_object, anticipated) in cases {
            assert_eq!(policy.maintain_awake(source_object), anticipated);
        }
    }

    // Nobody loses the start of a phrase without having asked for a rest.
    #[test]
    fn stays_awake_by_default() {
        assert_eq!(PolicyOutputAwake::default(), PolicyOutputAwake::Always);
    }
}
