//! the notice of an activated window that carries no focus (f11.008).
//!
//! when a `window:activate` arrives, a short deadline is waited for the focus of the focusable
//! object in that window; that focus already states the window among its new ancestors (f11.009).
//! if none arrives —a window with nothing focusable— only «name, window» is said.
//!
//! the deadline does not poll: it is added to the loop's single wait point (decision 0050) and
//! checked on return. a focus from any window cancels the notice: if focus went elsewhere, the
//! activation did not take, and saying the old window after the other focus would be confusing.

use std::error::Error;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use domain::{
    AccessibleObject, ClassAnnouncement, ObjectId, State, TextFixed, forgets_announcement,
    object_current,
};
use infrastructure_speech::ErrorEngineSpeech;
use messages::speak_focus::write_focus;

use super::{CAPACITY_REFERENCE, MAXIMUM_ANCESTORS, ReaderLoop, WITHOUT_ANCESTOR};
use crate::screen_reader::stages::Stage;

/// how long a focus within the activated window is waited for before it is said alone.
pub(super) const TIMEOUT_WINDOW: Duration = Duration::from_millis(150);

/// how long the compositor's activation handover lasts: deactivating and reactivating the same
/// window, or activating the desktop frame and returning the activation, in one movement. measured
/// in the VM, the handover of an opening lasts fourteen milliseconds; a window change made by the
/// user takes much longer, because there is a key and the choice in between.
pub(super) const TIMEOUT_HANDOFF: Duration = Duration::from_millis(150);

/// the last focus announcement and the state of the windows that may leave it stale.
pub(super) struct AnnouncementMemory {
    /// the window and object of the last announcement that was not a window.
    pub(super) couple: Option<(ObjectId, ObjectId)>,
    /// The ancestors that were said by then, for the return from a frame of the compositor.
    pub(super) context: ([ObjectId; MAXIMUM_ANCESTORS], usize),
    /// when it was said: a window change within the compositor's handover does not invalidate it.
    pub(super) when: Instant,
    /// Another focus cut it before its end, or the user went through the window switcher.
    pub(super) stale: bool,
    /// the window of the announcement that was deactivated and when, if it is still deactivated.
    pub(super) unavailable: Option<(ObjectId, Instant)>,
    /// The controls before the focus, while nobody knows what has the focus.
    pub(super) displaced: super::displaced_focus::HiddenControls,
    /// When the last focus or the last key with an echo came: what they change goes after them.
    pub(super) answered_ns: u64,
    /// The window whose title was said from its activation, before the mirror knew where it is.
    pub(super) titled: Option<super::relations::Destination>,
    /// the states with which the last focus announcement was built, to say only what changed.
    pub(super) sayings: Option<super::states::StatesSayings>,
    pub(super) relations: super::relations::RelationsSpoken,
    pub(super) rescue_focus: super::rescue_focus::RescueFocus,
    pub(super) initial_focus: super::initial_focus::InitialFocus,
    pub(super) input_value: super::input_value::ChangeValue,
    pub(super) index_card: super::properties::ChangesToken,
    pub(super) table: super::property_table::ChangesTable,
    pub(super) descendant: super::descendant::DescendantActive,
    pub(super) hyperlink: super::hyperlink::SelectionOfLink,
    pub(super) selection: super::selection_text::SelectionText,
    pub(super) overview: super::overview::ViewGeneral,
    pub(super) progress: super::source_items::progress_bar::ProgressBars,
    pub(super) notifications: super::source_items::desktop_notification::Notifications,
    pub(super) live_regions: super::source_items::live_regions::LiveRegions,
    pub(super) unknown_sources: super::source_items::object_announcement::UnknownSources,
    pub(super) unsaid: super::source_items::unsaid::UnsaidAnnouncements,
    pub(super) switcher: super::source_items::app_switcher::AppSwitcher,
    pub(super) selection_change: super::source_items::selection_change::SelectionChange,
    pub(super) terminal: super::terminal::OutputPending,
    pub(super) confirmed_attributes: super::gecko::ConfirmedAttributes,
    /// The last answer, while the voice has no room for it.
    pub(super) refused: Option<super::refused_answer::RefusedAnswer>,
}

impl AnnouncementMemory {
    /// the empty memory of a loop that is starting.
    pub(super) fn new_instance() -> Self {
        Self {
            couple: None,
            context: ([WITHOUT_ANCESTOR; MAXIMUM_ANCESTORS], 0),
            when: Instant::now(),
            stale: false,
            unavailable: None,
            displaced: super::displaced_focus::HiddenControls::new_item(),
            answered_ns: 0,
            titled: None,
            sayings: None,
            relations: super::relations::RelationsSpoken::new_items(),
            rescue_focus: super::rescue_focus::RescueFocus::new_item(),
            initial_focus: super::initial_focus::InitialFocus::new_item(),
            input_value: super::input_value::ChangeValue::new_item(),
            index_card: super::properties::ChangesToken::new_entries(),
            table: super::property_table::ChangesTable::new_entries(),
            descendant: super::descendant::DescendantActive::default(),
            hyperlink: super::hyperlink::SelectionOfLink::new_instance(),
            selection: super::selection_text::SelectionText::new_instance(),
            overview: super::overview::ViewGeneral::default(),
            progress: super::source_items::progress_bar::ProgressBars::new_item(),
            notifications: super::source_items::desktop_notification::Notifications::default(),
            live_regions: super::source_items::live_regions::LiveRegions::default(),
            unknown_sources: super::source_items::object_announcement::UnknownSources::default(),
            unsaid: super::source_items::unsaid::UnsaidAnnouncements::default(),
            switcher: super::source_items::app_switcher::AppSwitcher::default(),
            selection_change: super::source_items::selection_change::SelectionChange::default(),
            terminal: super::terminal::OutputPending::default(),
            confirmed_attributes: super::gecko::ConfirmedAttributes::default(),
            refused: None,
        }
    }

    // Tell whether a window was deactivated and no other one has been activated since.
    pub(super) fn was_left(&self, window: ObjectId) -> bool {
        self.unavailable.is_some_and(|(left, _)| left == window)
    }
}

/// the activated window waiting on its deadline: where to take it from the mirror and when to
/// expire.
pub(super) struct PendingWindow {
    bus: TextFixed<CAPACITY_REFERENCE>,
    file_path: TextFixed<CAPACITY_REFERENCE>,
    title: TextFixed<CAPACITY_REFERENCE>,
    deadline: Instant,
}

impl PendingWindow {
    fn new_instance(bus: &str, file_path: &str, deadline: Instant) -> Option<Self> {
        if bus.is_empty() || file_path.is_empty() {
            return None;
        }
        let mut pane = Self {
            bus: TextFixed::new_item(),
            file_path: TextFixed::new_item(),
            title: TextFixed::new_item(),
            deadline,
        };
        // The fixed buffers never return an error.
        let _ = pane.bus.write_str(bus);
        let _ = pane.file_path.write_str(file_path);
        (!pane.bus.trimmed() && !pane.file_path.trimmed()).then_some(pane)
    }

    // The title that the activation brought.
    pub(super) fn title(&self) -> &str {
        self.title.as_str()
    }

    // The window itself, to know it among the ancestors of a later control.
    pub(super) fn reference(&self) -> Option<super::relations::Destination> {
        super::relations::Destination::desde(infrastructure_atspi::input_event::ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        })
    }
}

impl ReaderLoop {
    pub(super) fn window_of_focus_disabled(&self) -> bool {
        let Some((pane, _)) = self.announcement.couple else {
            return false;
        };
        self.announcement
            .unavailable
            .is_some_and(|(unavailable, _)| pane == unavailable)
            || self
                .live
                .service_ref()
                .mirror()
                .accessible_object(pane)
                .is_some_and(|view| view.states.includes(State::Minimized))
    }

    /// follows the activation and deactivation of windows in the batch to know when the last
    /// announcement stopped being valid: when the user went elsewhere and came back, the same
    /// phrase is said again; while they do not leave, the repeated focus keeps being discarded.
    ///
    /// an activated window is forgotten by itself in the compositor's handover (opening a window
    /// deactivates and reactivates it in one movement): those changes do not count.
    pub(super) fn note_change_of_window(&mut self) {
        let mut activation = None;
        let mut disabling = None;
        {
            let mirror = self.live.service_ref().mirror();
            for (input_event, _, delivered_value) in self.verification_batch.displayable_with_time()
            {
                let is_activation = match (input_event.class_kind, input_event.value_type) {
                    ("Window", "Activate") => true,
                    ("Window", "Deactivate" | "Minimize" | "Close" | "Destroy") => false,
                    _ => continue,
                };
                let Some(id) = mirror.id_de(
                    input_event.accessible_object.sender,
                    input_event.accessible_object.file_path,
                ) else {
                    // a window the mirror does not yet know cannot be compared
                    continue;
                };
                if is_activation {
                    activation = Some((id, delivered_value));
                } else {
                    disabling = Some((id, delivered_value));
                }
            }
        }
        if let Some((pane, delivered_value)) = activation {
            if let Some(previous) = disabling.take_if(|(_, when)| *when <= delivered_value) {
                self.announcement.unavailable = Some(previous);
            }
            if self.forgets_the_announcement(pane, delivered_value) {
                self.olvidar_announcement();
            }
            self.announcement.unavailable = None;
            // the title of a window that is not in front any more has nobody to hear it
            let unsaid = &mut self.announcement.unsaid;
            unsaid.leave_windows(|window| window == pane);
        }
        if let Some(unavailable) = disabling {
            self.announcement.unavailable = Some(unavailable);
        }
        self.cancel_notice_of_window_inactive();
        self.leave_title_of_window();
    }

    fn cancel_notice_of_window_inactive(&mut self) {
        if self.pane.as_ref().is_some_and(|pending| {
            self.verification_batch
                .displayable()
                .any(|(input_event, _)| {
                    input_event.class_kind == "Window"
                        && matches!(input_event.value_type, "Minimize" | "Close" | "Destroy")
                        && input_event.accessible_object.sender == pending.bus.as_str()
                        && input_event.accessible_object.file_path == pending.file_path.as_str()
                })
        }) {
            self.pane = None;
        }
    }

    /// says whether a window's activation makes the last announcement obsolete.
    fn forgets_the_announcement(&self, pane: ObjectId, delivered_value: Instant) -> bool {
        let Some((window_announcement, _)) = self.announcement.couple else {
            return false;
        };
        // does the activation resume the same window that had been deactivated?
        let (was_disabled, desde) = match self.announcement.unavailable {
            Some((unavailable, when)) if unavailable == pane => (true, when),
            _ => (false, self.announcement.when),
        };
        let handoff = delivered_value.saturating_duration_since(desde) <= TIMEOUT_HANDOFF;
        forgets_announcement(Some(window_announcement), pane, was_disabled, handoff)
    }

    /// discards the last announcement and the remembered ancestor chain: the next focus says the
    /// window and the context again, as the first time.
    pub(super) fn olvidar_announcement(&mut self) {
        self.announcement.couple = None;
        self.announcement.titled = None;
        self.ancestors_previous_long = 0;
        self.ancestors_current_long = 0;
    }

    /// leaves pending the notice of the window just activated, if the batch brought one.
    ///
    /// if the current focus is already inside that window, it is not armed: the window was already
    /// said as a new ancestor (or is said with that focus) and repeating it would be noise. this
    /// happens when the compositor sends the activation after the focus, as in a window that opens
    /// already focused.
    pub(super) fn note_window_activated(&mut self) {
        let Some(activation) = self.windows_for_preheat.activated.as_ref() else {
            return;
        };
        let already_said = self
            .live
            .service_ref()
            .mirror()
            .id_de(activation.bus(), activation.file_path())
            .is_some_and(|id| {
                // the current focus is already inside, or its last announcement was with this
                // window as ancestor: in both cases the window has already been said
                self.ancestors_current[..self.ancestors_current_long].contains(&id)
                    || self.announcement.couple.is_some_and(|(pane, _)| pane == id)
            });
        if already_said {
            // another window that was about to be said is not in front any more
            self.pane = None;
            return;
        }
        let deadline = Instant::now() + TIMEOUT_WINDOW;
        self.pane = PendingWindow::new_instance(activation.bus(), activation.file_path(), deadline);
        if let Some(pane) = self.pane.as_mut() {
            pane.title = self.windows_for_preheat.window_title;
        }
    }

    // Limit the fallback to the next focus from this application.
    pub(super) fn take_titled_window(&mut self) -> Option<PendingWindow> {
        self.pane.take().filter(|pane| {
            pane.bus.as_str() == self.bus.as_str()
                && !pane.title.is_empty()
                && !pane.title.trimmed()
                && Instant::now() <= pane.deadline
        })
    }

    /// a focus arrived: the activated window's notice is no longer needed.
    pub(super) fn cancel_window_per_focus(&mut self) {
        self.pane = None;
    }

    /// when the pending notice expires, so that the loop's wait respects it.
    pub(super) fn timeout_window(&self) -> Option<Instant> {
        self.pane.as_ref().map(|pane| pane.deadline)
    }

    /// if the activated window's deadline expired, says «name, window» with what the mirror knows.
    pub(super) fn advance_window(&mut self, currently: Instant) -> Result<(), Box<dyn Error>> {
        let expired_deadline = self
            .pane
            .as_ref()
            .is_some_and(|pane| currently >= pane.deadline);
        if !expired_deadline {
            return Ok(());
        }
        let Some(pane) = self.pane.take() else {
            return Ok(());
        };
        self.say_window(&pane)
    }

    // Tell whether an activated window is still the one of the user, who may already be somewhere
    // else although nothing there has told it yet.
    fn is_in_front(&self, bus: &str, window: &AccessibleObject<'_>) -> bool {
        let mirror = self.live.service_ref().mirror();
        !self.announcement.was_left(window.id)
            && !window.states.includes(State::Minimized)
            && object_current(window.states)
            && !super::overview::is_object_internal_of_shell(mirror, bus, window)
    }

    /// arms and says the window's phrase, without a second part: the window alone adds no data.
    fn say_window(&mut self, pane: &PendingWindow) -> Result<(), Box<dyn Error>> {
        let mirror = self.live.service_ref().mirror();
        let Some(view) = mirror
            .id_de(pane.bus.as_str(), pane.file_path.as_str())
            .and_then(|id| mirror.accessible_object(id))
        else {
            // the window is not yet in the mirror: the next focus will say it as an ancestor
            return Ok(());
        };
        let accessible_object = view.as_domain();
        if !self.is_in_front(pane.bus.as_str(), &accessible_object) {
            return Ok(());
        }
        self.phrase.clear();
        let (name, role) = (accessible_object.object_name, accessible_object.role);
        let window = accessible_object.id;
        if write_focus(&mut self.phrase, name, role, self.voice.language()).is_err() {
            return Ok(());
        }
        let cause = self.origin_state.new_instance();
        self.voice.assign_cause(cause);
        match super::super::speech_output::announce(
            &mut self.voice,
            self.phrase.as_str(),
            ClassAnnouncement::WindowWithoutFocus,
        ) {
            Ok(()) => {
                self.indicator.stamp(Stage::OrderTOSpeech, cause);
                self.journal.note(cause, self.phrase.as_str());
                self.waiting_pcm = Some(cause);
                self.last_order = Instant::now();
            }
            Err(ErrorEngineSpeech::QueueFull) => {
                let scope = super::source_items::unsaid::Scope::Window(window);
                self.keep_unsaid(scope, self.phrase.clone().as_str());
            }
            Err(ErrorEngineSpeech::TextLong | ErrorEngineSpeech::TextWithNul) => {
                self.counters.declined_items += 1;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }
}

#[cfg(test)]
mod test_suite {
    use super::{AnnouncementMemory, TIMEOUT_HANDOFF};

    #[test]
    fn handoff_is_shorter_than_a_user_window_change() {
        // the handover measured in the VM when opening a window was fourteen milliseconds
        assert_eq!(TIMEOUT_HANDOFF.as_millis(), 150);
        assert!(TIMEOUT_HANDOFF.as_millis() < 300);
    }

    #[test]
    fn memory_starts_empty() {
        let memory = AnnouncementMemory::new_instance();
        assert!(memory.couple.is_none());
        assert!(memory.unavailable.is_none());
    }

    // A window that was left before its title was said is not announced.
    #[test]
    fn only_the_window_that_was_left_stays_quiet() {
        let window = |id| domain::ObjectId::new_item(id).unwrap();
        let mut memory = AnnouncementMemory::new_instance();
        assert!(!memory.was_left(window(1)));
        memory.unavailable = Some((window(1), std::time::Instant::now()));
        assert!(memory.was_left(window(1)) && !memory.was_left(window(2)));
    }
}
