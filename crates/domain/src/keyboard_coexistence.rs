//! what the reader does when another reader already holds the keyboard monitor (f08.002).
//!
//! The keyboard monitor is a session bus name (`org.gnome.Orca.KeyboardMonitor`) that is claimed
//! whole: the second one that requests it is left without a keyboard. When Orca holds it, fighting
//! for it leaves one of the two deaf and, if both read focus, the user hears everything twice.

/// what the reader answers at startup, depending on who holds the keyboard monitor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResponseToTheKeyboard {
    /// the monitor was free: it is taken and greets as usual.
    Take,
    /// another reader holds it: it yields without fighting, announces it and stays silent.
    Yield,
}

impl ResponseToTheKeyboard {
    /// the response to what the startup found: the monitor free or owned.
    #[must_use]
    pub const fn ante(busy_per_other: bool) -> Self {
        if busy_per_other {
            Self::Yield
        } else {
            Self::Take
        }
    }

    /// whether the monitor must be claimed and the keys captured.
    #[must_use]
    pub const fn takes_the_keyboard(self) -> bool {
        matches!(self, Self::Take)
    }

    /// whether, instead of the greeting, the notice that another reader has the keyboard is spoken.
    #[must_use]
    pub const fn notifies_per_the_keyboard(self) -> bool {
        matches!(self, Self::Yield)
    }

    /// whether the reader announces focus. Yielding implies being silent: the other reader is
    /// already saying it.
    #[must_use]
    pub const fn speaks_the_focus(self) -> bool {
        matches!(self, Self::Take)
    }
}

#[cfg(test)]
mod test_suite {
    use super::ResponseToTheKeyboard;

    #[test]
    fn greets_and_takes_keyboard_when_monitor_is_free() {
        let response = ResponseToTheKeyboard::ante(false);
        assert_eq!(response, ResponseToTheKeyboard::Take);
        assert!(response.takes_the_keyboard());
        assert!(!response.notifies_per_the_keyboard());
        assert!(response.speaks_the_focus());
    }

    #[test]
    fn busy_monitor_yields_without_fighting_or_speaking() {
        let response = ResponseToTheKeyboard::ante(true);
        assert_eq!(response, ResponseToTheKeyboard::Yield);
        assert!(!response.takes_the_keyboard());
        assert!(response.notifies_per_the_keyboard());
        assert!(!response.speaks_the_focus());
    }
}

/// what the reader knows about the keyboard while it runs: whether it has it and whether Orca is on
/// the bus.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct StateKeyboard {
    /// blindtext has the monitor and captures the keys.
    pub have: bool,
    /// the Orca service is on the session bus.
    pub orca: bool,
}

/// what the session bus announced (f08.002).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Occurrence {
    /// the keyboard monitor was left free.
    MonitorFree,
    /// the Orca service appeared.
    OrcaStarted,
    /// the Orca service left.
    OrcaWas,
}

/// what to do after an event.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reaction {
    /// nothing: the state did not change for the reader.
    Nothing,
    /// request the monitor and set up the captures.
    Reopen,
    /// release the monitor, announce, and stay silent.
    Yield,
}

impl StateKeyboard {
    /// Applies a bus event and says what to do. The reader does not fight: if Orca appears, it
    /// yields the monitor; if the monitor is left free and Orca is not there, it requests it again.
    #[must_use]
    pub const fn apply(self, incident: Occurrence) -> (Self, Reaction) {
        match incident {
            Occurrence::MonitorFree => {
                // The name was left free: it is taken if we do not have it and Orca is not present.
                // With Orca on the bus it is not claimed: when Orca leaves, its departure enables
                // the attempt.
                if self.have || self.orca {
                    (self, Reaction::Nothing)
                } else {
                    (self, Reaction::Reopen)
                }
            }
            Occurrence::OrcaStarted => (
                Self {
                    have: false,
                    orca: true,
                },
                // Without the keyboard the reader still speaks, so it also has to go quiet.
                if self.orca {
                    Reaction::Nothing
                } else {
                    Reaction::Yield
                },
            ),
            Occurrence::OrcaWas => (
                Self {
                    have: self.have,
                    orca: false,
                },
                if self.have {
                    Reaction::Nothing
                } else {
                    Reaction::Reopen
                },
            ),
        }
    }
}

#[cfg(test)]
mod tests_of_coexistence {
    use super::{Occurrence, Reaction, StateKeyboard};

    fn with_keyboard() -> StateKeyboard {
        StateKeyboard {
            have: true,
            orca: false,
        }
    }

    fn without_keyboard() -> StateKeyboard {
        StateKeyboard::default()
    }

    #[test]
    fn yields_keyboard_when_orca_appears() {
        let (current_status, reaction) = with_keyboard().apply(Occurrence::OrcaStarted);
        assert_eq!(reaction, Reaction::Yield);
        assert!(!current_status.have && current_status.orca);
    }

    #[test]
    fn goes_quiet_when_orca_appears_without_the_keyboard() {
        let (current_status, reaction) = without_keyboard().apply(Occurrence::OrcaStarted);
        assert_eq!(reaction, Reaction::Yield);
        let (_, repeated) = current_status.apply(Occurrence::OrcaStarted);
        assert_eq!(repeated, Reaction::Nothing);
    }

    #[test]
    fn keyboard_is_reacquired_when_orca_exits() {
        let (current_status, reaction) = StateKeyboard {
            have: false,
            orca: true,
        }
        .apply(Occurrence::OrcaWas);
        assert_eq!(reaction, Reaction::Reopen);
        assert!(!current_status.orca && !current_status.have);
        assert_eq!(
            with_keyboard().apply(Occurrence::OrcaWas).1,
            Reaction::Nothing
        );
    }
}
