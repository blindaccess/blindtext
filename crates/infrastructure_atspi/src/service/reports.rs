//! What the service is given and what it tells: its options, its errors and its counters.

use std::time::Duration;

use accessible_mirror::ErrorMirror;
use thiserror::Error;

use super::timing_values::TimesHandlers;
use crate::access_path::DataApplication;
use crate::cache::{ErrorCache, FormatCache};
use crate::deadline_adaptive::LimitsTimeout;
use crate::session::ErrorSession;
use crate::straight::{ReasonWithoutDirect, direct_disabled};

/// Why a service operation failed.
#[derive(Debug, Error)]
pub enum ErrorAtspi {
    #[error(transparent)]
    Session(#[from] ErrorSession),
    #[error(transparent)]
    Mirror(#[from] ErrorMirror),
    #[error("la respuesta de GetItems no se pudo leer: {0}")]
    Cache(#[from] ErrorCache),
    #[error("la respuesta de GetItems no entra en el búfer de {0} bytes")]
    ItemsExceeded(usize),
    #[error("la aplicación no responde y se la saltea por ahora")]
    Omitted,
    #[error("no se pudo crear el canal de eventos: {0}")]
    Channel(String),
}

/// Service deadlines and options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtspiServiceConfig {
    /// Deadline for `GetItems` and for standalone requests.
    pub timeout_request: Duration,
    /// Longest deadline of a focus batch, and the one of an application without a history. The
    /// others have their own, down to the floor.
    pub timeout_batch: Duration,
    /// Floor of the adapted deadline of a focus batch.
    pub floor_timeout_batch: Duration,
    /// The deadline is the largest recent batch this many times.
    pub margin_timeout_batch: u32,
    /// A batch that takes longer than this marks the application as slow.
    pub threshold_slow: Duration,
    /// How long an application that timed out is left alone, so that it costs its deadline once.
    /// The pause doubles up to 16 times.
    pub pause_without_response: Duration,
    /// Value of `ATSPI_DISABLE_P2P`: turns off direct connections.
    pub direct_disabled: bool,
}

impl AtspiServiceConfig {
    /// Default deadlines and the `ATSPI_DISABLE_P2P` value it receives.
    #[must_use]
    pub fn with_environment(disable_p2p: Option<&str>) -> Self {
        Self {
            timeout_request: Duration::from_secs(5),
            timeout_batch: Duration::from_millis(250),
            floor_timeout_batch: Duration::from_millis(20),
            margin_timeout_batch: 2,
            threshold_slow: Duration::from_millis(100),
            pause_without_response: Duration::from_secs(2),
            direct_disabled: direct_disabled(disable_p2p),
        }
    }

    /// Floor, ceiling, and margin of the adapted deadline of a focus batch.
    #[must_use]
    pub const fn limits_timeout_batch(&self) -> LimitsTimeout {
        LimitsTimeout {
            floor: self.floor_timeout_batch,
            ceiling: self.timeout_batch,
            margin: self.margin_timeout_batch,
        }
    }
}

/// What happened with an application's direct connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StateDirect {
    /// Opened: requests to this application do not go through the bus.
    Open,
    /// Not opened, for this reason.
    Without(ReasonWithoutDirect),
    /// The application reported an address but it could not be opened.
    Failure(String),
    /// The application did not respond at the address.
    WithoutResponse(String),
}

/// What was measured when an application's cache was loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReportLoad {
    pub summary: crate::mirror_feed::SummaryLoad,
    /// Bytes of the `GetItems` reply, header included.
    pub bytes: usize,
    pub value_format: FormatCache,
    pub duration: Duration,
}

/// An application added to the mirror.
#[derive(Debug)]
pub struct SummaryApplication {
    pub bus: String,
    pub project_data: DataApplication,
    pub loading: Result<ReportLoad, String>,
    /// `GetItems` did not fit in the session buffer.
    pub over_threshold: bool,
    pub straight: StateDirect,
}

/// Service counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AtspiServiceStats {
    /// Budget and overruns when applying signals to the mirror.
    pub timing_values: TimesHandlers,
    pub load_counts: u32,
    /// Loads whose reply did not fit in the buffer.
    pub exceeded_limits: u32,
    /// The largest `GetItems` reply that fit, in bytes.
    pub items_maximum: usize,
    pub lots: u32,
    pub round_trips: u32,
    pub direct_open: u32,
    pub direct_closed: u32,
    pub applications_removed: u32,
    /// Events discarded by the header filter, without decoding the body: they are from applications
    /// the mirror does not know.
    pub events_filtered: u32,
    /// Arrivals that `children-changed` told on the desktop.
    pub additions_desktop: u32,
    /// `Socket.Available` notices from the registry (it is available, perhaps again).
    pub record_available: u32,
    /// Times that, after that notice, events were registered again and applications rediscovered
    /// without error.
    pub repeated_registrations: u32,
    /// Times that one of those two steps failed.
    pub registrations_failed: u32,
    /// Departures that `children-changed` told on the desktop.
    pub removals_desktop: u32,
    /// Departures announced by `NameOwnerChanged`, even if the application had already left.
    pub removals_owner: u32,
    /// Times an application stopped responding.
    pub marked_without_response: u32,
    /// Times a marked application showed signs of life again.
    pub restored_items: u32,
    /// Times the connection to the accessibility bus was lost (the bus restarted or died).
    pub lost_buses: u32,
    /// Times the accessibility bus was reconnected and the session replaced.
    pub reconnected_buses: u32,
    /// Reconnection attempts that failed and are repeated with growing delay.
    pub reconnections_failed: u32,
}
