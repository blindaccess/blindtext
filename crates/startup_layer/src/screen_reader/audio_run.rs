//! Own playback, the check of the output that it uses and its rest.

use std::error::Error;
use std::sync::Arc;
use std::time::Instant;

use domain::PolicyOutputAwake;
use ffi_pipewire::{ErrorStream, StateOutput};
use infrastructure_audio::{ControlAudio, OutputRoute, RouteProbe};

use super::audio_counters::CountersAudio;
use super::output_rest::{OutputRest, PowerReading};
use super::playback::Playback;

// Own the playback stream, its counters and the optional route check.
pub(super) struct AudioRun {
    pub(super) audio_stream: Playback,
    pub(super) control: ControlAudio,
    pub(super) counters: Arc<CountersAudio>,
    pub(super) requested_entry: (u32, u32),
    connected: bool,
    route: RouteWatch,
    rest: OutputRest,
    power: PowerReading,
}

// Carry the connection state and a new Bluetooth output to the reader loop.
pub(super) struct AudioStatus {
    pub connected: bool,
    pub bluetooth: bool,
}

impl AudioRun {
    // Assemble playback and the state needed by the shutdown hook.
    pub(super) fn new_item(
        audio_stream: Playback,
        control: ControlAudio,
        counters: Arc<CountersAudio>,
        requested_entry: (u32, u32),
    ) -> Self {
        Self {
            audio_stream,
            control,
            counters,
            requested_entry,
            connected: false,
            route: RouteWatch::default(),
            rest: OutputRest::new(PolicyOutputAwake::Always),
            power: PowerReading::default(),
        }
    }

    // Enable the optional route probe for a real graph playback session.
    pub(super) fn with_route_probe(mut self, enabled: bool) -> Self {
        self.route.enabled = enabled;
        self
    }

    // Choose when the silent output rests.
    pub(super) const fn with_awake(mut self, policy: PolicyOutputAwake) -> Self {
        self.rest = OutputRest::new(policy);
        self
    }

    // Wake the output for a sound, or let it rest after a long silence.
    pub(super) fn follow(&mut self, sound: bool) -> Result<(), ErrorStream> {
        if sound {
            self.power.forget();
        }
        let power = &mut self.power;
        match self.rest.change(sound, Instant::now(), || power.poll()) {
            Some(active) => {
                self.control.note_rest();
                self.audio_stream.set_active(active)
            }
            None => Ok(()),
        }
    }

    // Cancel the probe before shutting down playback.
    pub(super) fn cancel_route_probe(&mut self) {
        self.route.probe = None;
    }

    // Check for audio failure and report whether the stream has connected.
    pub(super) fn check_state(&mut self) -> Result<AudioStatus, Box<dyn Error>> {
        match self.audio_stream.status()? {
            StateOutput::Paused | StateOutput::Playing => self.connected = true,
            // A stream starts as connecting, so a closed one has lost its server.
            StateOutput::ClosedItem | StateOutput::Error => {
                return Err(ErrorStream::NoAvailable.into());
            }
            StateOutput::Connecting => {}
        }
        Ok(AudioStatus {
            connected: self.connected,
            bluetooth: self.route.new_bluetooth(self.audio_stream.starts()),
        })
    }
}

// Follow the output of the stream, which starts again after each change and each rest.
#[derive(Default)]
struct RouteWatch {
    enabled: bool,
    checked: u32,
    probe: Option<RouteProbe>,
    bluetooth: bool,
}

impl RouteWatch {
    // Launch one probe for each new start, and collect its result without waiting.
    fn new_bluetooth(&mut self, starts: u32) -> bool {
        if self.enabled && self.probe.is_none() && starts != self.checked {
            self.checked = starts;
            self.probe = RouteProbe::start().ok();
        }
        let Some(route) = self.probe.as_mut().and_then(RouteProbe::poll) else {
            return false;
        };
        self.probe = None;
        self.settle(route, starts)
    }

    // An answer about a start that is over says nothing of the output of now.
    fn settle(&mut self, route: OutputRoute, starts: u32) -> bool {
        starts == self.checked && self.changed_to_bluetooth(route)
    }

    // Tell each change to Bluetooth once, and keep the last output when it is not known.
    fn changed_to_bluetooth(&mut self, route: OutputRoute) -> bool {
        let before = self.bluetooth;
        if route != OutputRoute::Unknown {
            self.bluetooth = route == OutputRoute::Bluetooth;
        }
        self.bluetooth && !before
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // The headphones went away while the reader was asking about them.
    #[test]
    fn an_old_answer_tells_nothing() {
        let mut watch = RouteWatch {
            checked: 1,
            ..RouteWatch::default()
        };
        assert!(!watch.settle(OutputRoute::Bluetooth, 2));
        watch.checked = 2;
        assert!(!watch.settle(OutputRoute::Other, 2));
        watch.checked = 3;
        assert!(watch.settle(OutputRoute::Bluetooth, 3));
    }

    // Connecting the headphones again deserves another notice, but a failed probe does not.
    #[test]
    fn tells_each_change_to_bluetooth_once() {
        use OutputRoute::{Bluetooth, Other, Unknown};
        let mut watch = RouteWatch::default();
        let told = [
            Other, Bluetooth, Bluetooth, Unknown, Bluetooth, Other, Bluetooth,
        ]
        .map(|route| watch.changed_to_bluetooth(route));
        assert_eq!(told, [false, true, false, false, false, false, true]);
    }
}
