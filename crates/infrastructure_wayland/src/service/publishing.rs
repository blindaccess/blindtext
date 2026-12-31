//! The way of a key: the cut, the frame and its notice.

use std::io;
use std::sync::atomic::Ordering;
use std::time::Instant;

use super::client::Shared;
use super::conditions::{DetailEndInput, ReasonEndInput};
use super::{Resources, navigation};
use crate::EventWithCutoff;
use crate::exit_notice::NoticeOutput;
use crate::input_cutoff::cut_per_event;
use crate::repetition::Repeater;
use application_layer::CutoffImmediate;
use concurrency::{ErrorSending, Producer};
use domain::{KeyEvent, OperatingMode, PolicyCutoffKeyboard};

pub(super) struct EndWork<V, A> {
    pub(super) reason_code: ReasonEndInput,
    pub(super) detail: Option<DetailEndInput>,
    pub(super) no_published: Option<EventWithCutoff<V, A>>,
}

impl<V, A> EndWork<V, A> {
    pub(super) fn new(reason_code: ReasonEndInput) -> Self {
        Self {
            reason_code,
            detail: None,
            no_published: None,
        }
    }
}

// Publish every key that has arrived.
pub(super) fn publish_received<V: CutoffImmediate, A: CutoffImmediate>(
    resources: &mut Resources<V, A>,
    shared_value: &Shared,
    policy: PolicyCutoffKeyboard,
) -> Result<(), EndWork<V::Error, A::Error>> {
    loop {
        if shared_value.stoppage.load(Ordering::Acquire) {
            return Err(EndWork::new(ReasonEndInput::Stop));
        }
        let received = resources.monitor.next_received();
        let Some(key) = received.map_err(|error| EndWork {
            reason_code: ReasonEndInput::Monitor,
            detail: Some(DetailEndInput::Monitor(error)),
            no_published: None,
        })?
        else {
            return Ok(());
        };
        resources.settle_table(key);
        publish_event_physical(key.event, resources, shared_value, policy)?;
    }
}

pub(super) fn publish_event_physical<V: CutoffImmediate, A: CutoffImmediate>(
    input_event: KeyEvent,
    resources: &mut Resources<V, A>,
    shared_value: &Shared,
    policy: PolicyCutoffKeyboard,
) -> Result<(), EndWork<V::Error, A::Error>> {
    // A held key must not cut the answer that its first press has started.
    let grabs = resources.navigation_grabs.as_mut();
    if grabs.is_some_and(|grabs| grabs.already_answered(input_event, &shared_value.capture)) {
        return resources.observe_hold(input_event);
    }
    let mode = resources.captured_mode();
    let cut = || EventWithCutoff {
        captured_mode: mode,
        ..cut_per_event(input_event, policy, &resources.voice, &resources.audio)
    };
    let repeater = &mut resources.repeater;
    let plot = cut_if_new((input_event, mode), repeater, Instant::now(), cut)?;
    shared_value
        .capture
        .observe(resources.passed_mode(), input_event);
    resources.observe_hold(input_event)?;
    match plot {
        Some(plot) => publish_frame(
            plot,
            &mut resources.output_result,
            &shared_value.exit_notice,
        ),
        None => Ok(()),
    }
}

// Give the release of a held key that never came, so that nobody goes on taking it as down.
pub(super) fn publish_overdue_release<V: CutoffImmediate, A: CutoffImmediate>(
    resources: &mut Resources<V, A>,
    shared_value: &Shared,
    policy: PolicyCutoffKeyboard,
) -> Result<(), EndWork<V::Error, A::Error>> {
    let grabs = resources.navigation_grabs.as_ref();
    match grabs.and_then(|grabs| grabs.held.overdue(Instant::now())) {
        Some(release) => publish_event_physical(release, resources, shared_value, policy),
        None => Ok(()),
    }
}

pub(super) fn publish_repetition<V: CutoffImmediate, A: CutoffImmediate>(
    resources: &mut Resources<V, A>,
    shared_value: &Shared,
    policy: PolicyCutoffKeyboard,
) -> Result<(), EndWork<V::Error, A::Error>> {
    let mode = resources.captured_mode();
    let Some(repeater) = &mut resources.repeater else {
        return Ok(());
    };
    match repeater.reiterate(Instant::now()) {
        Ok(Some(input_event)) if shared_value.goes_on(input_event, repeater) => {
            let mut event = cut_per_event(input_event, policy, &resources.voice, &resources.audio);
            event.captured_mode = mode;
            publish_frame(
                event,
                &mut resources.output_result,
                &shared_value.exit_notice,
            )
        }
        Ok(_) => Ok(()),
        Err(error) => Err(EndWork {
            reason_code: ReasonEndInput::Repetition,
            detail: Some(DetailEndInput::Repetition(error)),
            no_published: repeater.event_active().map(|input_event| {
                cut_per_event(input_event, policy, &resources.voice, &resources.audio)
            }),
        }),
    }
}

pub(super) fn failure_system<V, A>(reason_code: ReasonEndInput, error: io::Error) -> EndWork<V, A> {
    EndWork {
        reason_code,
        detail: Some(DetailEndInput::Platform(error)),
        no_published: None,
    }
}

// Cut with a key, unless it is another press of the one that the repeater gives by itself: that one
// would silence its answer, and leave its cause to the next key.
pub(super) fn cut_if_new<V, A>(
    (input_event, mode): (KeyEvent, OperatingMode),
    repeater: &mut Option<Repeater>,
    currently: Instant,
    cut: impl FnOnce() -> EventWithCutoff<V, A>,
) -> Result<Option<EventWithCutoff<V, A>>, EndWork<V, A>> {
    let Some(repeater) = repeater else {
        return Ok(Some(cut()));
    };
    let alone = mode == OperatingMode::Navigation
        && navigation::moves_web_cursor(input_event.symbol, input_event.current_status);
    repeater.press_alone(alone);
    match repeater.execute_processing(input_event, currently) {
        Ok(is_new) => Ok(is_new.then(cut)),
        Err(error) => Err(EndWork {
            reason_code: ReasonEndInput::Repetition,
            detail: Some(DetailEndInput::Repetition(error)),
            no_published: Some(cut()),
        }),
    }
}

pub(super) fn publish_frame<V, A>(
    plot: EventWithCutoff<V, A>,
    output_result: &mut Producer<EventWithCutoff<V, A>>,
    notice: &NoticeOutput,
) -> Result<(), EndWork<V, A>> {
    match output_result.transmit_message(plot) {
        Ok(()) => notice
            .wake()
            .map_err(|error| failure_system(ReasonEndInput::Notice, error)),
        Err(ErrorSending::Filled(plot)) => Err(EndWork {
            reason_code: ReasonEndInput::QueueFull,
            detail: None,
            no_published: Some(plot),
        }),
        Err(ErrorSending::ConsumerClosed(plot)) => Err(EndWork {
            reason_code: ReasonEndInput::ConsumerDisconnected,
            detail: None,
            no_published: Some(plot),
        }),
    }
}
