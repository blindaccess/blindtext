//! Application of signals and loss notices to the mirror.

use crate::application_latency::add_to;
use crate::mirror_feed::MirrorFeed;
use std::time::Instant;

use accessible_mirror::Effect;
use infrastructure_dbus::MessageText;

use crate::applications::{ChangeApplication, NoticeRecord, SourceChange, detect_notice};
use crate::batch_events::{BatchEvents, BatchReport, InputBatch};
use crate::event_filter::must_decode;

use super::{HandledSignal, ServiceMirror};

/// Applies the batch to the mirror before presenting its events. The observer receives the effect
/// of each valid message, in arrival order.
pub fn sort_batch(
    service: &mut ServiceMirror,
    verification_batch: &mut BatchEvents,
    mut observe: impl FnMut(Effect),
) -> BatchReport {
    verification_batch.sort_with_time(|input_entry, delivered_value| match input_entry {
        InputBatch::MessageText(correspondence) => {
            observe(service.execute_processing(correspondence));
            service.present_or_rescue(correspondence, delivered_value)
        }
        InputBatch::Rescue(correspondence) => {
            service.give_life_per_signal(correspondence);
            service.present_or_rescue(correspondence, delivered_value)
        }
        InputBatch::Loss(loss) => {
            if loss.registry_restarted() {
                service.renew_registration();
            }
            loss.judge(|teller| service.registration_deferred.registry.may_be(teller));
            service.mirror.invalidate_per_loss(loss.emitter());
            service.note_loss_during_cache(loss.emitter());
            false
        }
    })
}

impl ServiceMirror {
    /// processes a signal from the channel: application additions and removals are handled by the
    /// header; events from unknown applications are discarded without decoding; those from the
    /// cache and events go to the mirror, and an application with `Cache.Ready` is incorporated or
    /// reloaded.
    pub fn execute_processing(&mut self, correspondence: &MessageText<'_>) -> Effect {
        let startup_state = Instant::now();
        let (handler, effect) = self.handle_signal(correspondence);
        self.summary_statistics
            .timing_values
            .register_entry(handler, startup_state.elapsed());
        effect
    }

    // Ask for the events again: the registry has just started and knows nothing of this reader.
    fn renew_registration(&mut self) {
        add_to(&mut self.summary_statistics.record_available, 1);
        self.registration_deferred.record_available(&mut self.bus);
    }

    // Forget an application that has gone.
    fn handle_removal(&mut self, bus: &str, source: SourceChange) {
        match source {
            SourceChange::Owner => add_to(&mut self.summary_statistics.removals_owner, 1),
            SourceChange::Desktop => add_to(&mut self.summary_statistics.removals_desktop, 1),
        }
        if self.registration_deferred.note_removal(bus) {
            self.focus_reconnection.complete();
        }
        self.withdraw_application(bus);
    }

    // Take an application that came or left, if the notice is true.
    fn follow_desktop(
        &mut self,
        change: ChangeApplication<'_>,
        source: SourceChange,
        is_true: bool,
    ) -> HandledSignal {
        match change {
            ChangeApplication::New(bus) => {
                if is_true {
                    add_to(&mut self.summary_statistics.additions_desktop, 1);
                    self.detect_application(bus, false);
                }
                HandledSignal::Addition
            }
            ChangeApplication::Exited(bus) => {
                if is_true {
                    self.handle_removal(bus, source);
                }
                HandledSignal::Removal
            }
        }
    }

    fn handle_signal(&mut self, correspondence: &MessageText<'_>) -> (HandledSignal, Effect) {
        match detect_notice(correspondence) {
            Some(NoticeRecord::ApplicationInstance(change, source)) => {
                // Any program can send a notice from the desktop, so only the registry is believed.
                // Before its first answer a new application is let in, and nobody is taken away.
                let registry = &self.registration_deferred.registry;
                let is_true = source == SourceChange::Owner
                    || registry.sends(correspondence)
                    || (registry.is_unknown() && matches!(change, ChangeApplication::New(_)));
                return (
                    self.follow_desktop(change, source, is_true),
                    Effect::Ignored,
                );
            }
            Some(NoticeRecord::RecordAvailable) => {
                self.renew_registration();
                return (HandledSignal::Record, Effect::Ignored);
            }
            None => {}
        }
        self.give_life_per_signal(correspondence);
        if !must_decode(&self.mirror, correspondence) {
            add_to(&mut self.summary_statistics.events_filtered, 1);
            return (HandledSignal::Filter, Effect::Ignored);
        }
        let effect = self.mirror.apply_message(correspondence);
        self.note_change_during_cache(correspondence, effect);

        let handler = match effect {
            Effect::CacheList => HandledSignal::CacheList,
            Effect::ApplicationUnknown => HandledSignal::Addition,
            _ => return (HandledSignal::Mirror, effect),
        };
        if let Some(bus) = correspondence
            .masthead()
            .data_fields
            .sender
            .and_then(|r| r.text().ok())
        {
            self.detect_application(bus, effect == Effect::CacheList);
        }
        (handler, effect)
    }
}
