//! Announces the focus of applications that were already focused when they registered.

use crate::LoopError;
use std::collections::VecDeque;
use std::fmt::Write as _;

use crate::applications::RequestFocusSearch;
use application_layer::{
    queries::{Applications, FocusSearchQueries, Search},
    waiting_speech::Scope,
};
use domain::TextFixed;
use messages::command_notice::CommandNotice;

use super::{CAPACITY_REFERENCE, ReaderLoop};

/// Applications waiting for a search and the one being searched.
pub(super) struct InitialFocus {
    request: RequestFocusSearch,
    waiting: VecDeque<String>,
    searching: Option<TextFixed<CAPACITY_REFERENCE>>,
}

impl InitialFocus {
    pub(super) fn new() -> Self {
        Self {
            request: RequestFocusSearch::default(),
            waiting: VecDeque::new(),
            searching: None,
        }
    }
}

impl ReaderLoop {
    // Search every known application when no cached object has the focus.
    pub(super) fn search_startup_focus(&mut self) {
        let service = self.desk.live.service();
        let waiting = &mut self.announcement.initial_focus.waiting;
        waiting.clear();
        for (_, bus) in service.mirror().applications() {
            // one that is still coming in is searched when it arrives
            if !service.omitted_item(bus) && !service.is_incorporating(bus) {
                waiting.push_back(bus.to_owned());
            }
        }
    }

    // Advance one search without waiting for the application.
    pub(super) fn advance_initial_focus(&mut self) -> Result<(), LoopError> {
        if !self.follow_initial_focus() {
            return Ok(());
        }
        let notice = CommandNotice::UnknownFocus.text(self.desk.language);
        self.queue_notice(Scope::UnknownFocus, notice)
    }

    // Go on with the search. Tells whether the active window did not answer.
    fn follow_initial_focus(&mut self) -> bool {
        let service = self.desk.live.service();
        let initial = &mut self.announcement.initial_focus;
        while let Some(bus) = service.take_arrival() {
            initial.waiting.push_back(bus);
        }
        if self.announcement.rescue_focus.in_progress() {
            return false;
        }
        loop {
            if initial.searching.is_none() {
                let Some(bus) = initial.waiting.pop_front() else {
                    return false;
                };
                // A focus event from this application already said more.
                if bus == self.desk.bus.as_str()
                    || service
                        .start_focus_search(&mut initial.request, &bus)
                        .is_err()
                {
                    continue;
                }
                let mut name = TextFixed::new();
                let _ = name.write_str(&bus);
                initial.searching = Some(name);
            }
            let mut path = TextFixed::new();
            match service.advance_focus_search(&mut initial.request, &mut path) {
                Ok(Search::Pending) => return false,
                Ok(Search::Found) => {
                    let Some(bus) = initial.searching.take() else {
                        return false;
                    };
                    // the others wait until this one is confirmed
                    self.confirm_found_focus(bus.as_str(), path.as_str());
                    return false;
                }
                Ok(Search::Unavailable) => {
                    initial.searching = None;
                    return true;
                }
                Ok(Search::Nothing) | Err(_) => initial.searching = None,
            }
        }
    }

    // A real focus event replaces every search.
    pub(super) fn discard_initial_focus(&mut self) {
        let initial = &mut self.announcement.initial_focus;
        initial.waiting.clear();
        if initial.searching.take().is_some() {
            self.desk
                .live
                .service()
                .cancel_focus_search(&mut initial.request);
        }
    }
}
