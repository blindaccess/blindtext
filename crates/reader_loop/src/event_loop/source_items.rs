//! the sources of each loop pass: the bus, the input, the batches, the activated window and the
//! pending text, in the order they are handled.

use crate::LoopError;
use std::time::Instant;

use application_layer::{
    minimized_window::MinimizedWindow,
    queries::{Applications, NoticeBus},
};

use super::{ReaderLoop, descendant::DescendantActive, document_load::DocumentLoad};

pub(super) mod app_switcher;
pub(super) mod desktop_notification;
pub(super) mod live_regions;
pub(super) mod object_announcement;
pub(super) mod progress_bar;
pub(super) mod selection_change;
pub(super) mod unsaid;

pub(super) use application_layer::waiting_speech::NoticeText;

impl ReaderLoop {
    /// checks whether the bus was lost and, if so, tries to reconnect.
    fn handle_bus(&mut self) {
        match self.desk.live.manage(Instant::now()) {
            Some(NoticeBus::Lost) => {
                self.counters.lost_bus += 1;
                // the session goes with the bus: the pending batch can no longer finish
                self.discard_batch();
                self.discard_value();
                self.discard_link();
                self.discard_rescue_of_focus();
                self.discard_initial_focus();
                self.discard_changes_token();
                self.discard_changes_table();
                self.discard_echo_pending();
                self.writing.edits.clear();
                // a phrase that the voice refused is of the session that ended
                self.retry.take();
                self.discard_selection_text();
                self.announcement.descendant = DescendantActive::default();
                self.announcement.last_focus.take_left_window();
                self.announcement.spoken = None;
                self.discard_page_summary();
                self.commands.loading = DocumentLoad::default();
                self.forget_announcement();
                self.cancel_previous();
                self.leave_say_all();
                self.forget_held_speech();
                self.commands.leave_connection(&mut self.desk);
                self.discard_notifications();
                self.discard_live_regions();
                self.discard_unknown_announcements();
                self.minimized_window = MinimizedWindow::default();
                self.discard_app_switcher();
                self.discard_selection_change();
                self.discard_progress_bars();
                self.announcement.terminal.restart(None);
                self.commands.sleeping_apps = super::application_sleep::SleepingApps::default();
                self.voice.sleep(false);
                self.desk.bus.clear();
                self.desk.path.clear();
            }
            Some(NoticeBus::Reconnected) => {
                self.counters.reconnected_bus += 1;
                self.restore_worker_slices();
            }
            None => {}
        }
    }

    fn manage_focus_changes(&mut self) -> Result<(), LoopError> {
        self.handle_events_measured()?;
        self.advance_initial_focus()?;
        self.advance_rescue_of_focus()?;
        let focus = self.focus_current();
        self.commands
            .review
            .close_departed_review(&mut self.desk, focus);
        self.say_minimized_window()?;
        self.say_announcements()?;
        self.handle_loads_of_document()
    }

    /// handles the pass's sources in order: the bus, the input, the batches, the activated window
    /// and the pending text. it is kept apart so the loop has a single wait decision per pass.
    pub(super) fn handle_sources(&mut self) -> Result<(), LoopError> {
        self.handle_bus();
        self.handle_coexistence()?;
        self.manage_focus_changes()?;
        self.start_prewarmed();
        self.handle_input_and_terminal()?;
        self.say_echo_confirmed()?;
        self.say_edition_confirmed()?;
        self.advance_batch()?;
        self.advance_prewarmed();
        self.advance_window(Instant::now())?;
        self.advance_pending_text()?;
        self.advance_changes_of_focus()?;
        self.advance_background_work()
    }

    // Finish terminal output before advancing low-priority document work.
    fn advance_background_work(&mut self) -> Result<(), LoopError> {
        self.advance_terminal_output()?;
        self.advance_review_background();
        Ok(())
    }

    /// Crosses terminal insertions with keys already received.
    fn handle_input_and_terminal(&mut self) -> Result<(), LoopError> {
        self.handle_input()?;
        self.check_lock_lights()?;
        self.advance_voice_choice()?;
        self.receive_terminal_output()
    }

    fn advance_pending_text(&mut self) -> Result<(), LoopError> {
        self.look_for_cursor();
        self.handle_movement_pending();
        self.offer_refused_answer()?;
        self.follow_resumed_speech()?;
        self.leave_text_of_left_window();
        self.advance_text_cursor()?;
        self.retry_text()?;
        self.advance_review()?;
        // Follow the final review state after focus and command processing.
        self.desk
            .live
            .service()
            .sync_review_subscription(self.commands.review.view.is_some());
        self.advance_structure()?;
        self.advance_load_announcement()
    }

    pub(super) fn close_source_items(&mut self) {
        self.release_prewarmed();
        self.discard_link();
        self.discard_rescue_of_focus();
        self.discard_initial_focus();
        self.commands
            .review
            .cancel_structural_background(&mut self.desk);
        self.commands.review.discard_audit(&mut self.desk);
        self.discard_page_summary();
        self.cancel_web_say_all();
        self.discard_notifications();
        self.discard_live_regions();
        self.discard_unknown_announcements();
        self.discard_app_switcher();
        self.discard_selection_change();
        self.discard_progress_bars();
    }

    fn advance_changes_of_focus(&mut self) -> Result<(), LoopError> {
        self.advance_echo_of_fragment()?;
        self.advance_selection()?;
        self.advance_copy()?;
        self.advance_attributes_character()?;
        self.advance_value()?;
        self.advance_link()?;
        self.advance_changes_token()?;
        self.advance_changes_table()?;
        self.advance_background_announcements()?;
        self.advance_window_commands()
    }
    /// Advances asynchronous notices after handling the keyboard.
    fn advance_background_announcements(&mut self) -> Result<(), LoopError> {
        // what the batch brings may be instead of what waits
        self.start_selection_change();
        self.advance_unsaid()?;
        self.start_notifications()?;
        self.start_app_switcher();
        self.collect_progress_event();
        self.collect_live_regions();
        self.advance_notifications()?;
        self.advance_app_switcher()?;
        self.advance_selection_change()?;
        self.advance_progress_bar()?;
        self.advance_live_regions()?;
        self.advance_unknown_announcements()
    }
}
