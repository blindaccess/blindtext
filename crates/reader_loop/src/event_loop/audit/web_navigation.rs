//! Toggles the web cursor and focus with keyboard confirmation.

use crate::LoopError;
use std::time::{Duration, Instant};

use accessible_mirror::navigation_target::web_document;
use domain::{
    ClassAnnouncement, ObjectId, ReferenceObject, ReviewCursor, ReviewPoint, ReviewRows, Role,
    WebModeNotice,
};
use messages::command_notice::CommandNotice;
use messages::screen_reader::web_navigation_mode;

use super::super::desk::{Answer, Desk};
use super::{AuditOrigin, AuditResponse, ReaderLoop, Review};
use application_layer::{
    keyboard_port::KeyReader,
    queries::{ReviewFocusQueries, ReviewQueries},
    voice_port::Tone,
    web_mode::{WebFocus, WebMode, uses_native_keys},
};

const REVIEW_RETRY: Duration = Duration::from_millis(250);
const REVIEW_ATTEMPTS: u8 = 7;
const LINK_FOCUS_GRACE: Duration = Duration::from_secs(1);

// Tie browser focus changes to a link the user just activated.
#[derive(Clone, Copy)]
struct LinkActivation {
    origin: WebFocus,
    expires: Instant,
}

// Distinguishes the request from the compositor's confirmation.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Capture {
    #[default]
    Focus,
    Opening,
    Navigation,
    Closing,
}

// Coordinates the focus policy and the compositor's key table.
#[derive(Default)]
pub(in super::super) struct WebNavigation {
    capture: Capture,
    mode: WebMode,
    announce_manual: bool,
    /// How a change of mode is told when the user did not ask for it.
    pub(in super::super) notice: WebModeNotice,
    pub(in super::super) bypass: bool,
    /// The last key was taken for a page that is already left.
    pub(in super::super) is_late_key: bool,
    link_activation: Option<LinkActivation>,
    review_retry: Option<Instant>,
    review_attempts: u8,
}

impl WebNavigation {
    // Follow a new focus only when it belongs to the same document.
    fn take_fragment_target(&mut self, focus: Option<WebFocus>) -> Option<ObjectId> {
        let activation = self.link_activation?;
        if Instant::now() >= activation.expires {
            self.link_activation = None;
            return None;
        }
        let focus = focus?;
        if focus.object == activation.origin.object {
            return None;
        }
        self.link_activation = None;
        (focus.document == activation.origin.document).then_some(focus.object)
    }

    // Space the attempts to open a page that is still being built.
    pub(super) fn schedule_retry(&mut self) {
        if self.review_attempts < REVIEW_ATTEMPTS {
            self.review_retry = Some(Instant::now() + REVIEW_RETRY * (1 << self.review_attempts));
            self.review_attempts += 1;
        }
    }

    // Forget earlier attempts when the page opens or the focus changes.
    fn reset_retry(&mut self) {
        self.review_retry = None;
        self.review_attempts = 0;
    }

    // Take the other mode because the user asks for it. No earlier attempt may undo it.
    fn choose(&mut self, focus: WebFocus) -> bool {
        let navigation = !self.requested();
        self.mode.pin(focus, navigation);
        self.reset_retry();
        navigation
    }

    // Keeps the requested close until the arrows are released.
    pub(super) fn close(&mut self) {
        if self.requested() {
            self.capture = Capture::Closing;
        }
    }

    // States which table the reader now needs.
    pub(in super::super) fn requested(&self) -> bool {
        matches!(self.capture, Capture::Opening | Capture::Navigation)
    }

    // Changes mode only after observing the corresponding reply.
    fn acknowledge(&mut self, active: bool) -> Option<bool> {
        self.capture = match (self.capture, active) {
            (Capture::Opening, true) => Capture::Navigation,
            (Capture::Closing, false) => Capture::Focus,
            _ => return None,
        };
        Some(active)
    }
}

impl Review {
    // Remember native Enter on a link while reviewing its document.
    pub(in super::super) fn note_web_link_activation(
        &mut self,
        desk: &Desk,
        symbol: u32,
        handled: bool,
    ) {
        let navigation = &mut self.web;
        navigation.link_activation = None;
        if handled || !matches!(symbol, 0xFF0D | 0xFF8D) {
            return;
        }
        let Some(origin) = navigation.mode.current_focus() else {
            return;
        };
        let document = self
            .view
            .as_ref()
            .filter(|audit| audit.origin_state == AuditOrigin::WebDocument)
            .and_then(|audit| audit.web_document);
        let mirror = desk.live.service_ref().mirror();
        if document == Some(origin.document)
            && mirror
                .accessible_object(origin.object)
                .is_some_and(|view| view.role == Role::Link)
        {
            navigation.link_activation = Some(LinkActivation {
                origin,
                expires: Instant::now() + LINK_FOCUS_GRACE,
            });
        }
    }

    // Reuses the document's review or prepares one for navigation mode.
    fn set_web_navigation(
        &mut self,
        desk: &mut Desk,
        document: Option<ObjectId>,
        navigation: bool,
        manual: bool,
    ) -> Answer {
        if !navigation {
            if self.web.requested() {
                self.discard_audit(desk);
                self.web.announce_manual = manual;
            }
            return Answer::Nothing;
        }
        let mut answer = Answer::Nothing;
        // the review of a field of the page has only the text of that field
        let is_ready = self.view.as_ref().is_some_and(|audit| {
            audit.origin_state == AuditOrigin::WebDocument && audit.web_document == document
        });
        if !is_ready {
            let cause = desk.new_cause();
            let response = if manual {
                AuditResponse::Activate(cause)
            } else {
                AuditResponse::Prime(cause)
            };
            answer = self.open_audit_in_scope(desk, response, Some(AuditOrigin::WebDocument));
        }
        if !self.web.requested() && self.view.is_some() {
            self.web.capture = Capture::Opening;
            self.web.announce_manual = manual;
        }
        answer
    }

    // Open the review again once the page had time to answer.
    fn retry_web_review(&mut self, desk: &mut Desk, focus: Option<WebFocus>) -> Answer {
        let navigation = &mut self.web;
        if navigation.capture != Capture::Focus
            || navigation
                .review_retry
                .is_none_or(|time| Instant::now() < time)
        {
            return Answer::Nothing;
        }
        navigation.review_retry = None;
        match focus {
            Some(focus) => self.set_web_navigation(desk, Some(focus.document), true, false),
            None => Answer::Nothing,
        }
    }

    // Move review silently to the browser's fragment target.
    fn follow_fragment(&mut self, desk: &mut Desk, target: ObjectId) {
        self.discard_structure(desk);
        let Some(audit) = self.view.as_mut() else {
            return;
        };
        let point = ReviewPoint {
            object: target,
            offset: 0,
        };
        if !audit.stale_item
            && audit.response.is_none()
            && audit.focus_exchange.is_none()
            && audit.cursor.locate_source(&audit.rows, point)
        {
            audit.forget_destinations();
            return;
        }
        let reference = ReferenceObject {
            sender: desk.bus.as_str(),
            path: desk.path.as_str(),
        };
        let service = desk.live.service();
        let Some(request) = service.request_document_review(reference) else {
            return;
        };
        service.cancel_window_review(&mut audit.request);
        if let Some(mut exchange) = audit.focus_exchange.take() {
            service.cancel_review_focus(&mut exchange.request);
        }
        audit.request = request;
        audit.forget_destinations();
        audit.stale_item = false;
        audit.rows = ReviewRows::default();
        audit.cursor = ReviewCursor::default();
        let cause = desk.new_cause();
        audit.response = Some(AuditResponse::FollowFragment(cause));
    }
}

// Reads the role, states and web root of the current focus.
fn web_mode_focus(desk: &Desk, focus: Option<ObjectId>) -> Option<WebFocus> {
    let mirror = desk.live.service_ref().mirror();
    let object = focus?;
    let view = mirror.accessible_object(object)?;
    Some(WebFocus {
        document: web_document(mirror, object)?,
        object,
        native_keys: uses_native_keys(view.role, view.states),
    })
}

impl ReaderLoop {
    // Sets the other mode for the current document.
    pub(in super::super) fn toggle_web_navigation(&mut self) -> Result<(), LoopError> {
        let focus = self.focus_current();
        let review = &mut self.commands.review;
        let Some(focus) = web_mode_focus(&self.desk, focus) else {
            return self.say_command_notice(CommandNotice::NoPage);
        };
        let navigation = review.web.choose(focus);
        let answer =
            review.set_web_navigation(&mut self.desk, Some(focus.document), navigation, true);
        self.give(answer)
    }

    // Announce pass-through only after the compositor releases its grabs.
    pub(in super::super) fn sync_pass_through(
        &mut self,
        input: &dyn KeyReader,
    ) -> Result<(), LoopError> {
        if std::mem::take(&mut self.commands.review.web.bypass) {
            input.pass_next_key()?;
        }
        if input.take_pass_confirmation() {
            let cause = self.desk.new_cause();
            let notice = messages::pass_next_key(self.desk.language);
            let answer = self.desk.say(notice, cause);
            self.give(answer)?;
        }
        Ok(())
    }

    // Updates snapshots when the view is ready or focus has left the document.
    pub(in super::super) fn sync_web_navigation(
        &mut self,
        input: &dyn KeyReader,
    ) -> Result<(), LoopError> {
        input.follow_table(self.commands.navigation.goes_through_table());
        if self.voice.is_asleep() {
            input.request_web_navigation(false)?;
            return Ok(());
        }
        self.sync_awake_navigation(input)
    }

    // Restore the correct document capture on wake.
    fn sync_awake_navigation(&mut self, input: &dyn KeyReader) -> Result<(), LoopError> {
        self.observe_web_focus()?;
        if self.commands.review.web.capture == Capture::Focus {
            return Ok(());
        }
        let can_capture = match self.commands.review.web.capture {
            Capture::Opening => self
                .commands
                .review
                .view
                .as_ref()
                .is_some_and(|audit| audit.response.is_none()),
            Capture::Navigation => true,
            Capture::Focus | Capture::Closing => false,
        };
        input.request_web_navigation(can_capture)?;
        let confirmed = input.web_navigation_active();
        if confirmed != can_capture {
            return Ok(());
        }
        if let Some(active) = self.commands.review.web.acknowledge(confirmed) {
            self.announce_web_mode(active)?;
        }
        Ok(())
    }

    // Apply focus changes before synchronizing the keyboard capture.
    fn observe_web_focus(&mut self) -> Result<(), LoopError> {
        if self.focus_is_being_confirmed() {
            return Ok(());
        }
        let focus = self.focus_current();
        let focus = web_mode_focus(&self.desk, focus);
        if let Some(navigation) = self.commands.review.web.mode.observe(focus) {
            self.commands.review.web.reset_retry();
            let document = focus.map(|focus| focus.document);
            let review = &mut self.commands.review;
            let answer = review.set_web_navigation(&mut self.desk, document, navigation, false);
            self.give(answer)?;
        }
        let answer = self.commands.review.retry_web_review(&mut self.desk, focus);
        self.give(answer)?;
        if let Some(target) = self.commands.review.web.take_fragment_target(focus) {
            self.commands.review.follow_fragment(&mut self.desk, target);
        }
        Ok(())
    }

    // Distinguishes the modes with tones and keeps the spoken announcement of the shortcut.
    fn announce_web_mode(&mut self, navigation: bool) -> Result<(), LoopError> {
        if std::mem::take(&mut self.commands.review.web.announce_manual) {
            let cause = self.desk.new_cause();
            let mode = web_navigation_mode(self.desk.language, navigation);
            let answer = self.desk.say(mode, cause);
            self.give(answer)?;
            if self.commands.review.web.notice == WebModeNotice::Word {
                return Ok(());
            }
        }
        match self.commands.review.web.notice {
            WebModeNotice::Nothing => Ok(()),
            WebModeNotice::Tone => {
                self.voice.play(Tone::WebMode {
                    is_navigation: navigation,
                });
                Ok(())
            }
            WebModeNotice::Word => {
                let mode = web_navigation_mode(self.desk.language, navigation);
                self.speak_announcement(mode, ClassAnnouncement::ContinuationFocus)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The wait grows with each failure and ends after the last attempt.
    #[test]
    fn page_retries_are_spaced_and_bounded() {
        let mut navigation = WebNavigation::default();
        let mut previous = Instant::now();
        for _ in 0..REVIEW_ATTEMPTS {
            navigation.schedule_retry();
            let next = navigation.review_retry.take().unwrap();
            assert!(next > previous);
            previous = next;
        }
        navigation.schedule_retry();
        assert!(navigation.review_retry.is_none());
        navigation.reset_retry();
        navigation.schedule_retry();
        assert!(navigation.review_retry.is_some());
    }

    // Who goes back to type does not lose the keys to an earlier attempt to open the page.
    #[test]
    fn a_choice_ends_the_attempts_from_before() {
        let object = ObjectId::new(7).unwrap();
        let focus = WebFocus {
            document: object,
            object,
            native_keys: false,
        };
        let mut navigation = WebNavigation::default();
        for expected in [true, false] {
            navigation.schedule_retry();
            assert_eq!(navigation.choose(focus), expected);
            assert!(navigation.review_retry.is_none() && navigation.review_attempts == 0);
            navigation.capture = Capture::Navigation;
        }
    }
}
