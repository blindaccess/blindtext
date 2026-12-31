//! What every order of the user needs, apart from its own state, and what it answers.
//!
//! An order asks the applications, writes its answer here and gives an [`Answer`]. Only the loop has the
//! voice, so no order can speak by itself nor reach what belongs to another part.

use std::fmt::Write as _;

use application_layer::{ReaderHost, marks::Marker};
use domain::{ObjectAddress, ReferenceObject, TextFixed};
use messages::{command_notice::CommandNotice, language::SessionLanguage};

use super::audit::AuditResponse;
use super::{CAPACITY_REFERENCE, CAPACITY_TEXT};
use crate::{Live, origin_state::Origin};

/// The applications, the place of the focus and the phrase that is being written.
pub(super) struct Desk {
    pub live: Live,
    /// what is asked of the computer.
    pub host: &'static dyn ReaderHost,
    /// The language of what the reader says by itself.
    pub language: SessionLanguage,
    pub marker: Marker,
    /// where the causes come from: the shared generator and the keys that originate them.
    pub causes: Origin,
    pub phrase: TextFixed<CAPACITY_TEXT>,
    /// The application and the object that have the focus.
    pub bus: TextFixed<CAPACITY_REFERENCE>,
    pub path: TextFixed<CAPACITY_REFERENCE>,
}

/// What an order has to say, once it is written in the phrase.
#[must_use]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Answer {
    Nothing,
    /// The phrase answers this cause, and takes the place of what sounds.
    Phrase(u32),
    /// The phrase goes after the answer of a newer key.
    Late,
    /// The review has to be read, after this text.
    Review(AuditResponse, Option<&'static str>),
}

impl Desk {
    pub fn new(
        (live, host): (Live, &'static dyn ReaderHost),
        language: SessionLanguage,
        marker: Marker,
    ) -> Self {
        Self {
            live,
            host,
            language,
            marker,
            causes: Origin::new(),
            phrase: TextFixed::new(),
            bus: TextFixed::new(),
            path: TextFixed::new(),
        }
    }

    /// The cause of an order that comes now.
    pub fn new_cause(&mut self) -> u32 {
        self.causes.of_source(self.marker.now_ns())
    }

    /// The object that has the focus, by its address.
    pub fn focus(&self) -> ReferenceObject<'_> {
        ReferenceObject {
            sender: self.bus.as_str(),
            path: self.path.as_str(),
        }
    }

    /// The same, to compare it later.
    pub fn focus_address(&self) -> Option<ObjectAddress> {
        ObjectAddress::from_reference(self.focus())
    }

    /// Answers with a fixed text.
    pub fn say(&mut self, text: &str, cause: u32) -> Answer {
        self.phrase.clear();
        let _ = self.phrase.write_str(text);
        Answer::Phrase(cause)
    }

    /// Answers a key that has nothing to read.
    pub fn notice(&mut self, notice: CommandNotice) -> Answer {
        let cause = self.new_cause();
        self.say(notice.text(self.language), cause)
    }
}
