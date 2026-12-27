//! What the caller chooses about the keyboard monitor.

/// Room for unread keys and who serves the interface.
#[derive(Debug, Clone, Copy)]
pub struct ConfigurationMonitor {
    pub capacity_events: usize,
    /// This process serves the interface, because the compositor lacks it.
    pub own_service: bool,
}

impl ConfigurationMonitor {
    /// A monitor of the compositor's interface with this many unread keys.
    #[must_use]
    pub const fn with_capacity(capacity_events: usize) -> Self {
        Self {
            capacity_events,
            own_service: false,
        }
    }
}

impl Default for ConfigurationMonitor {
    fn default() -> Self {
        Self::with_capacity(256)
    }
}
