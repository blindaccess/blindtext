//! Reads the current visited state of a link without blocking.

use std::task::Poll;

use domain::{ObjectId, State};

use super::individual_query::{EndIndividual, RequestIndividual};
use crate::batch::Query;
use crate::service::ServiceMirror;
use crate::states::set_from_response;

/// Retains an in-flight link state query.
pub struct RequestVisitedLink(RequestIndividual);

impl Default for RequestVisitedLink {
    // Prepare reusable query storage.
    fn default() -> Self {
        Self(RequestIndividual::new_item())
    }
}

impl ServiceMirror {
    /// Refresh a Chromium link whose history state can lag in the mirror.
    #[must_use]
    pub fn start_visited_link(&mut self, request: &mut RequestVisitedLink, link: ObjectId) -> bool {
        let Some((sender, path)) = self.mirror().reference(link) else {
            return false;
        };
        if !self
            .label_of(sender)
            .and_then(|label| label.toolkit())
            .is_some_and(|toolkit| toolkit.eq_ignore_ascii_case("chromium"))
        {
            return false;
        }
        let (sender, path) = (sender.to_owned(), path.to_owned());
        self.start_individual(&mut request.0, &sender, &path, Query::States)
            .is_ok()
    }

    /// Return the visited bit or defer to the mirror if it is unavailable.
    pub fn advance_visited_link(&mut self, request: &mut RequestVisitedLink) -> Poll<Option<bool>> {
        match self.advance_individual(&mut request.0, set_from_response) {
            Ok(EndIndividual::InProgress) => Poll::Pending,
            Ok(EndIndividual::Response(states)) => {
                Poll::Ready(states.map(|states| states.includes(State::Visited)))
            }
            Ok(EndIndividual::Unsuccessful) | Err(_) => Poll::Ready(None),
        }
    }

    /// Drop the query when navigation leaves the link.
    pub fn cancel_visited_link(&mut self, request: &mut RequestVisitedLink) {
        self.cancel_individual(&mut request.0);
    }
}
