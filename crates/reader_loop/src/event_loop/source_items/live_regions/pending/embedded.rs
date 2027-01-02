//! Expands the embedded objects of an atomic region's text.

use std::fmt::Write as _;

use crate::applications::AppQueries;
use crate::applications::BatchFocus;
use crate::applications::RequestLink;
use crate::applications::RequestText;
use accessible_mirror::Mirror;
use domain::{ObjectAddress, ObjectId, ReferenceObject};

use super::super::web_document;
use super::resolution::restart_batch;
use application_layer::waiting_speech::NoticeText as Phrase;
use application_layer::{
    live_regions::{
        Expansion, MAXIMUM_EMBEDDED,
        permissions::{known, permitted_source},
        sources::EMBEDDED,
    },
    queries::{
        Applications, AskedLink, CardQueries, IndexLink, LinkQueries, Reply, StateBatchFocus,
        TextQueries,
    },
};

// The utterance is held in a fixed buffer without reserving memory when delivered.
#[allow(clippy::large_enum_variant)]
pub(super) enum Progress {
    Pending,
    Ready(Phrase),
    Failed,
}

/// What is done now for a child. The ones that ask wait until the application has room.
enum Stage {
    AskLink(IndexLink),
    Link,
    AskMetadata,
    Metadata,
    AskText,
    Text,
}

/// Walks the embedded children in order and assembles the utterance without reserving memory.
pub(super) struct Embedded {
    parent: Phrase,
    cursor: usize,
    index: usize,
    output: Phrase,
    /// The objects whose words are in the output.
    objects: [Option<ObjectId>; MAXIMUM_EMBEDDED],
    stage: Stage,
    metadata: Option<BatchFocus>,
    link: RequestLink,
    text: RequestText,
}

impl Default for Embedded {
    // Reserves the queries only once.
    fn default() -> Self {
        Self {
            parent: Phrase::new(),
            cursor: 0,
            index: 0,
            output: Phrase::new(),
            objects: [None; MAXIMUM_EMBEDDED],
            stage: Stage::AskText,
            metadata: None,
            link: RequestLink::default(),
            text: RequestText::default(),
        }
    }
}

impl Embedded {
    // Starts with the parent's text, which carries one character per embedded child.
    pub(super) fn start(
        &mut self,
        service: &mut AppQueries,
        parent: &ObjectAddress,
        text: &Phrase,
    ) -> Progress {
        self.parent = *text;
        self.cursor = 0;
        self.index = 0;
        self.output.clear();
        self.forget_objects();
        self.next_child(service, parent)
    }

    // Leave the objects of an expansion that nobody took.
    pub(super) fn forget_objects(&mut self) {
        self.objects = [None; MAXIMUM_EMBEDDED];
    }

    // Give the objects that lent their words, and what the parent says without them.
    pub(super) fn take_expansion(&mut self) -> Option<Expansion> {
        let objects = std::mem::take(&mut self.objects);
        objects[0]?;
        let mut own = Phrase::new();
        for part in self.parent.as_str().split(EMBEDDED) {
            let _ = own.write_str(part);
        }
        if self.parent.trimmed() {
            own.note_missing();
        }
        Some(Expansion { objects, own })
    }

    // Copies the span up to the next child and requests it; with no more children, it ends.
    fn next_child(&mut self, service: &mut AppQueries, parent: &ObjectAddress) -> Progress {
        let rest = self.parent.as_str().get(self.cursor..).unwrap_or_default();
        let Some(position) = rest.find(EMBEDDED) else {
            return self.finish(rest.len(), self.parent.trimmed());
        };
        if self.output.write_str(&rest[..position]).is_err() || self.index >= MAXIMUM_EMBEDDED {
            return Progress::Failed;
        }
        self.cursor += position + EMBEDDED.len_utf8();
        // hypertext binds each character to its object: the children also count loose text
        let index = i32::try_from(self.index).ok();
        let Some(index) = index.and_then(IndexLink::new) else {
            return Progress::Failed;
        };
        self.ask_link(service, parent, index)
    }

    // Ask which object is in the place of a character.
    fn ask_link(
        &mut self,
        service: &mut AppQueries,
        parent: &ObjectAddress,
        index: IndexLink,
    ) -> Progress {
        if !service.has_room_for_notices(parent.as_reference().sender) {
            self.stage = Stage::AskLink(index);
            return Progress::Pending;
        }
        if service
            .start_link_object(&mut self.link, parent.as_reference(), index)
            .is_err()
        {
            return Progress::Failed;
        }
        self.stage = Stage::Link;
        Progress::Pending
    }

    // Adds the last span and delivers the complete utterance.
    fn finish(&mut self, length: usize, is_cut: bool) -> Progress {
        let end = self.cursor + length;
        let tail = self
            .parent
            .as_str()
            .get(self.cursor..end)
            .unwrap_or_default();
        if self.output.write_str(tail).is_err() {
            return Progress::Failed;
        }
        self.output.drop_cut_word();
        let mut phrase = Phrase::new();
        let _ = phrase.write_str(self.output.as_str().trim());
        if is_cut || self.output.trimmed() {
            phrase.note_missing();
        }
        if phrase.is_empty() {
            Progress::Failed
        } else {
            Progress::Ready(phrase)
        }
    }

    // Advances the request for the child or its text without waiting.
    pub(super) fn advance(&mut self, service: &mut AppQueries, parent: &ObjectAddress) -> Progress {
        match self.stage {
            Stage::AskLink(index) => self.ask_link(service, parent, index),
            Stage::AskMetadata => self.ask_metadata(service, parent),
            Stage::AskText => self.request_child(service, parent),
            Stage::Link => self.advance_link(service, parent),
            Stage::Metadata => self.advance_metadata(service, parent),
            Stage::Text => self.advance_text(service, parent),
        }
    }

    // Add the text of the child, and go on with the next one.
    fn advance_text(&mut self, service: &mut AppQueries, parent: &ObjectAddress) -> Progress {
        if !self.child_allowed(service.mirror(), parent) {
            service.cancel_text(&mut self.text);
            return Progress::Failed;
        }
        let mut text = Phrase::new();
        match service.advance_text(&mut self.text, &mut text) {
            Ok(Reply::Pending) => return Progress::Pending,
            Ok(Reply::Ready(())) => text.drop_cut_word(),
            _ => return Progress::Failed,
        }
        // one level only: the child's embedded objects are skipped
        for part in text.as_str().split(EMBEDDED) {
            if self.output.write_str(part).is_err() {
                return Progress::Failed;
            }
        }
        // A full phrase is said with what fits.
        if self.output.trimmed() || text.trimmed() {
            return self.finish(0, true);
        }
        self.index += 1;
        self.next_child(service, parent)
    }

    // Resolve missing anchor metadata before requesting any text.
    fn advance_link(&mut self, service: &mut AppQueries, parent: &ObjectAddress) -> Progress {
        match service.advance_link(&mut self.link, &mut Phrase::new()) {
            Ok(Reply::Pending) => Progress::Pending,
            Ok(Reply::Ready(())) => self.ask_metadata(service, parent),
            _ => Progress::Failed,
        }
    }

    // Ask for the card of the anchor, or go on if it is known.
    fn ask_metadata(&mut self, service: &mut AppQueries, parent: &ObjectAddress) -> Progress {
        let child = Self::anchor(&self.link, parent);
        if known(service.mirror(), child) {
            return self.request_child(service, parent);
        }
        if !service.has_room_for_notices(child.sender) {
            self.stage = Stage::AskMetadata;
            return Progress::Pending;
        }
        let Some(address) = ObjectAddress::from_reference(child) else {
            return Progress::Failed;
        };
        if !restart_batch(&mut self.metadata, service, &address) {
            return Progress::Failed;
        }
        self.stage = Stage::Metadata;
        Progress::Pending
    }

    // Wait for the anchor role without blocking the reader.
    fn advance_metadata(&mut self, service: &mut AppQueries, parent: &ObjectAddress) -> Progress {
        let Some(batch) = self.metadata.as_mut() else {
            return Progress::Failed;
        };
        match service.advance_batch_focus(batch) {
            Ok(StateBatchFocus::InProgress) => Progress::Pending,
            Ok(StateBatchFocus::Completed(_)) => self.request_child(service, parent),
            Err(_) => Progress::Failed,
        }
    }

    // Keep the anchor on the parent's connection.
    fn anchor<'a>(link: &'a RequestLink, parent: &'a ObjectAddress) -> ReferenceObject<'a> {
        ReferenceObject {
            sender: parent.as_reference().sender,
            path: link.path_anchor(),
        }
    }

    // Check the child against the parent's current document.
    fn child_allowed(&self, mirror: &Mirror, parent: &ObjectAddress) -> bool {
        let reference = parent.as_reference();
        mirror
            .id_of(reference.sender, reference.path)
            .and_then(|id| web_document(mirror, id))
            .and_then(|document| {
                permitted_source(mirror, document, Self::anchor(&self.link, parent))
            })
            .is_some()
    }

    // Start a text request only for a validated anchor.
    fn request_child(&mut self, service: &mut AppQueries, parent: &ObjectAddress) -> Progress {
        if !self.child_allowed(service.mirror(), parent) {
            return Progress::Failed;
        }
        let child = Self::anchor(&self.link, parent);
        if !service.has_room_for_notices(child.sender) {
            self.stage = Stage::AskText;
            return Progress::Pending;
        }
        if service.start_whole_text(&mut self.text, child).is_err() {
            return Progress::Failed;
        }
        let mirror = service.mirror();
        let object = mirror.id_of(child.sender, child.path);
        if let Some(place) = self.objects.get_mut(self.index) {
            *place = object;
        }
        self.stage = Stage::Text;
        Progress::Pending
    }

    // Abandons the requests of the previous document.
    pub(super) fn cancel(&mut self, service: &mut AppQueries) {
        if let Some(batch) = self.metadata.as_mut() {
            service.cancel_batch_focus(batch);
        }
        self.forget_objects();
        service.cancel_link(&mut self.link);
        service.cancel_text(&mut self.text);
    }
}
