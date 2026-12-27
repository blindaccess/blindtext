//! Announces the focus of applications that were already focused when they registered.

use std::collections::VecDeque;
use std::fmt::Write as _;

use domain::TextFixed;
use infrastructure_atspi::service::{FocusSearchReply, RequestFocusSearch};

use super::{CAPACITY_REFERENCE, ReaderLoop};

/// Applications waiting for a search and the one being searched.
pub(super) struct InitialFocus {
    request: RequestFocusSearch,
    waiting: VecDeque<String>,
    searching: Option<TextFixed<CAPACITY_REFERENCE>>,
}

impl InitialFocus {
    pub(super) fn new_item() -> Self {
        Self {
            request: RequestFocusSearch::new_item(),
            waiting: VecDeque::new(),
            searching: None,
        }
    }
}

impl ReaderLoop {
    // Search every known application when no cached object has the focus.
    pub(super) fn search_startup_focus(&mut self) {
        let service = self.live.service();
        let waiting = &mut self.announcement.initial_focus.waiting;
        waiting.clear();
        for (_, bus) in service.mirror().applications() {
            if !service.omitted_item(bus) {
                waiting.push_back(bus.to_owned());
            }
        }
    }

    // Advance one search without waiting for the application.
    pub(super) fn advance_initial_focus(&mut self) {
        let service = self.live.service();
        let initial = &mut self.announcement.initial_focus;
        while let Some(bus) = service.take_arrival() {
            initial.waiting.push_back(bus);
        }
        if self.announcement.rescue_focus.in_progress() {
            return;
        }
        loop {
            if initial.searching.is_none() {
                let Some(bus) = initial.waiting.pop_front() else {
                    return;
                };
                // A focus event from this application already said more.
                if bus == self.bus.as_str()
                    || service
                        .start_focus_search(&mut initial.request, &bus)
                        .is_err()
                {
                    continue;
                }
                let mut name = TextFixed::new_item();
                let _ = name.write_str(&bus);
                initial.searching = Some(name);
            }
            let mut path = TextFixed::new_item();
            match service.advance_focus_search(&mut initial.request, &mut path) {
                Ok(FocusSearchReply::Pending) => return,
                Ok(FocusSearchReply::Found) => {
                    let Some(bus) = initial.searching.take() else {
                        return;
                    };
                    initial.waiting.clear();
                    self.confirm_found_focus(bus.as_str(), path.as_str());
                    return;
                }
                Ok(FocusSearchReply::Exhausted) | Err(_) => initial.searching = None,
            }
        }
    }

    // A real focus event replaces every search.
    pub(super) fn discard_initial_focus(&mut self) {
        let initial = &mut self.announcement.initial_focus;
        initial.waiting.clear();
        if initial.searching.take().is_some() {
            self.live
                .service()
                .cancel_focus_search(&mut initial.request);
        }
    }
}
