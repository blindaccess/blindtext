//! The loop of the reader: it receives each event, asks the parts and does what they say.
//!
//! Everything that it needs is mounted by `startup_layer`: the voice, the audio, the keyboard and the bus.

#![forbid(unsafe_code)]
// a reader whose errors nobody can write goes on talking
#![deny(clippy::print_stderr)]
// outside Linux the loop does not exist and its parts are left unused
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

#[cfg(target_os = "linux")]
mod applications;
#[cfg(target_os = "linux")]
pub mod event_loop;
pub mod journal;
#[cfg(target_os = "linux")]
mod loop_error;
pub mod origin_state;
pub mod surroundings;

#[cfg(target_os = "linux")]
pub use loop_error::LoopError;

/// What a step of the loop returns.
#[cfg(target_os = "linux")]
pub type Outcome = Result<(), LoopError>;

#[cfg(target_os = "linux")]
pub use applications::Live;

/// Whether the user has chosen the voice with the key while this reader was running. The choice is
/// in the preferences, and it is newer than the options of the first start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceKey {
    /// The voice has not been changed.
    Unused,
    /// The reader starts again because of it, so the new voice says its name.
    Now,
    /// It was used in an earlier start of this reader.
    Before,
}

impl VoiceKey {
    /// Where one start leaves it for the next.
    pub const VARIABLE: &str = "BLINDTEXT_VOICE_CHOSEN";
    const NOW: &str = "now";

    /// What the earlier start of this reader left for this one.
    #[must_use]
    pub fn of_environment() -> Self {
        Self::of_value(std::env::var_os(Self::VARIABLE).as_deref())
    }

    fn of_value(value: Option<&std::ffi::OsStr>) -> Self {
        match value {
            None => Self::Unused,
            Some(value) if value == Self::NOW => Self::Now,
            Some(_) => Self::Before,
        }
    }

    // What the next start has to know.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    #[must_use]
    pub fn for_next(self, is_choice: bool) -> Option<&'static str> {
        match self {
            _ if is_choice => Some(Self::NOW),
            Self::Unused => None,
            Self::Now | Self::Before => Some("before"),
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::VoiceKey;

    // After the key, no later start goes back to the voice of the options.
    #[test]
    fn the_choice_of_the_key_outlives_a_reload() {
        assert_eq!(VoiceKey::of_value(None), VoiceKey::Unused);
        assert_eq!(VoiceKey::Unused.for_next(false), None);
        let next = |key: VoiceKey, is_choice| {
            VoiceKey::of_value(key.for_next(is_choice).map(std::ffi::OsStr::new))
        };
        for key in [VoiceKey::Unused, VoiceKey::Now, VoiceKey::Before] {
            assert_eq!(next(key, true), VoiceKey::Now);
        }
        for key in [VoiceKey::Now, VoiceKey::Before] {
            assert_eq!(next(key, false), VoiceKey::Before);
        }
    }
}
