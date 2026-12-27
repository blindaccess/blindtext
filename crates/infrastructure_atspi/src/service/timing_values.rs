//! Application budget of a signal in the mirror service (f18.060).

use std::time::{Duration, Instant};

use super::ServiceMirror;

/// Operation that handles a signal in the service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandlerService {
    Addition,
    Removal,
    Record,
    CacheList,
    Mirror,
    Filter,
    Incorporation,
    Reload,
    Recovery,
}

impl HandlerService {
    const ALL_MASCULINE: [Self; 9] = [
        Self::Addition,
        Self::Removal,
        Self::Record,
        Self::CacheList,
        Self::Mirror,
        Self::Filter,
        Self::Incorporation,
        Self::Reload,
        Self::Recovery,
    ];

    /// E1 budget, including the time the handler waits for a provider.
    #[must_use]
    pub const fn limit(self) -> Duration {
        Duration::from_micros(200)
    }
}

/// Durations observed when handling a signal type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimeHandler {
    pub attended: u64,
    pub excesses: u64,
    pub greatest: Duration,
}

/// Signal application counters, without dynamic memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimesHandlers([TimeHandler; HandlerService::ALL_MASCULINE.len()]);

impl TimesHandlers {
    pub(super) fn register_entry(&mut self, handler: HandlerService, duration: Duration) {
        let Some(time_elapsed) = self.0.get_mut(handler as usize) else {
            return;
        };
        time_elapsed.attended = time_elapsed.attended.saturating_add(1);
        time_elapsed.excesses = time_elapsed
            .excesses
            .saturating_add(u64::from(duration > handler.limit()));
        time_elapsed.greatest = time_elapsed.greatest.max(duration);
    }

    /// Each handler with its own independent counter, including those that have not yet handled
    /// signals.
    pub fn iter(&self) -> impl Iterator<Item = (HandlerService, TimeHandler)> + '_ {
        HandlerService::ALL_MASCULINE.into_iter().zip(self.0)
    }
}

impl ServiceMirror {
    pub(super) fn measure_maintenance(
        &mut self,
        handler: HandlerService,
        move_ahead: impl FnOnce(&mut Self),
    ) {
        let startup_state = Instant::now();
        move_ahead(self);
        self.summary_statistics
            .timing_values
            .register_entry(handler, startup_state.elapsed());
    }
}

#[cfg(test)]
mod test_suite {
    use super::{Duration, HandlerService, TimeHandler, TimesHandlers};

    #[test]
    fn overflow_is_counted_by_its_originating_handler() {
        let mut timing_values = TimesHandlers::default();
        let cache = HandlerService::CacheList;
        let surpassed = cache.limit() + Duration::from_nanos(1);
        timing_values.register_entry(cache, cache.limit());
        timing_values.register_entry(cache, surpassed);
        for (handler, time_elapsed) in timing_values.iter() {
            if handler == cache {
                assert_eq!(
                    time_elapsed,
                    TimeHandler {
                        attended: 2,
                        excesses: 1,
                        greatest: surpassed,
                    }
                );
            } else {
                assert_eq!(time_elapsed, TimeHandler::default());
            }
        }
    }
}
