//! Explicit writing of text to the session's manager.

use application_layer::session_bus::{ClipboardEdit, ClipboardWriting};
use infrastructure_dbus::{
    DataFields, DirectoryPath, EndRequest, ErrorCable, Flags, IdentifierRequest, MethodSignature,
    OrderBytes, RequestFinished, TypeMessage, WriterMessage,
};

use super::{
    ClipboardProvider, FILE_PATH, INTERFACE, SERVICE, TIMEOUT, Watcher, extract_text,
    unknown_service, write_request,
};

const EDIT_CONTEXT: u64 = 6;
const MAX_TEXT: usize = 8 * 1024;

#[derive(Clone, Copy)]
enum Step {
    Read,
    Verify,
    Store,
    Find,
    Select,
}

/// A text on its way to the clipboard.
pub(super) struct Writing {
    id: IdentifierRequest,
    provider: ClipboardProvider,
    fallback: Option<ClipboardProvider>,
    text: String,
    previous: Option<String>,
    step: Step,
    /// The manager that answered first. Another one that takes its place gets nothing of its text.
    owner: Option<String>,
}

enum Reply {
    Stored,
    Text(String),
    Identifier(String),
    MissingProvider,
    Rejected,
}

impl Watcher {
    // Requests an edit started by the user.
    pub(super) fn start_writing(
        &mut self,
        provider: ClipboardProvider,
        edit: ClipboardEdit,
        text: String,
    ) -> Option<Writing> {
        if text.is_empty() || text.len() > MAX_TEXT || text.contains('\0') {
            return None;
        }
        let step = match edit {
            ClipboardEdit::Copy => Step::Store,
            ClipboardEdit::Append => Step::Read,
        };
        let mut request = Writing {
            id: IdentifierRequest::from_serial(0),
            provider,
            fallback: Some(provider.alternate()),
            text,
            previous: None,
            step,
            owner: None,
        };
        request.id = self.send_step(&request, step, None)?;
        Some(request)
    }

    // Collects the confirmation or moves on to the next step.
    pub(super) fn advance_writing(&mut self, request: &mut Writing) -> ClipboardWriting {
        let mut reply = None;
        let mut sender = None;
        let pickup = self.client.collect_if(
            |context| context == EDIT_CONTEXT,
            |outcome| {
                if outcome.identifier() == request.id {
                    reply = Some(read_reply(request, outcome));
                    sender = sender_of(outcome);
                }
            },
        );
        let Some(reply) = reply else {
            // A question that entered while the connection was closing has no answer.
            return if pickup.closed_item {
                ClipboardWriting::Unavailable
            } else {
                ClipboardWriting::Pending
            };
        };
        let (step, selector) = match request.next_step(reply, sender) {
            Ok(next) => next,
            Err(end) => return end,
        };
        let Some(id) = self.send_step(request, step, selector.as_deref()) else {
            return ClipboardWriting::Unavailable;
        };
        request.id = id;
        request.step = step;
        ClipboardWriting::Pending
    }

    // Reserves an asynchronous call without activating the manager if it is not open.
    fn send_step(
        &mut self,
        request: &Writing,
        step: Step,
        selector: Option<&str>,
    ) -> Option<IdentifierRequest> {
        self.client
            .send_request(EDIT_CONTEXT, Some(TIMEOUT), |buffer, serial| {
                request.write_step(buffer, serial, (step, selector))
            })
            .ok()
    }
}

impl Writing {
    // Take an answer and who gave it. Gives the next step, with the entry to select if it needs one, or how
    // it all ended.
    fn next_step(
        &mut self,
        reply: Reply,
        sender: Option<String>,
    ) -> Result<(Step, Option<String>), ClipboardWriting> {
        if matches!(reply, Reply::MissingProvider) {
            let fallback = self.fallback.take();
            self.provider = fallback.ok_or(ClipboardWriting::Unavailable)?;
            return Ok((self.step, None));
        }
        // whoever answers first is the only one that gets the text
        self.owner = self.owner.take().or(sender);
        match (self.step, reply) {
            (Step::Store, Reply::Stored) => self.after_store(),
            (Step::Select, Reply::Stored) => Err(ClipboardWriting::Written),
            (Step::Read, Reply::Text(current)) => self.merge(current),
            (Step::Verify, Reply::Text(current)) if self.previous.as_ref() == Some(&current) => {
                Ok((Step::Store, None))
            }
            (Step::Find, Reply::Identifier(uuid)) => Ok((Step::Select, Some(uuid))),
            _ => Err(ClipboardWriting::Unavailable),
        }
    }

    // GPaste adds the text to its history, where it still has to be selected.
    fn after_store(&mut self) -> Result<(Step, Option<String>), ClipboardWriting> {
        if !matches!(self.provider, ClipboardProvider::GPaste) {
            return Err(ClipboardWriting::Written);
        }
        self.fallback = None;
        Ok((Step::Find, None))
    }

    // Put the text after the one that there was, which is read again before it is written.
    fn merge(&mut self, current: String) -> Result<(Step, Option<String>), ClipboardWriting> {
        let merged = append_text(&current, &self.text);
        self.text = merged.ok_or(ClipboardWriting::Unavailable)?;
        self.previous = Some(current);
        self.fallback = None;
        Ok((Step::Verify, None))
    }

    // Write the call of a step for the manager that answered first, or for the name of the service.
    fn write_step(
        &self,
        buffer: &mut [u8],
        serial: u32,
        (step, selector): (Step, Option<&str>),
    ) -> Result<usize, ErrorCable> {
        let to = (self.provider, self.owner.as_deref());
        match step {
            Step::Read | Step::Verify | Step::Find => write_request(buffer, serial, to.0, to.1),
            Step::Store | Step::Select => {
                let text = selector.unwrap_or(&self.text);
                write_edit(buffer, serial, to, (step, text))
            }
        }
    }
}

// The name in the bus of who answered.
fn sender_of(outcome: &RequestFinished<'_>) -> Option<String> {
    let message = outcome.correspondence().ok()?;
    let sender = message.masthead().data_fields.sender?;
    sender.spoken_text().ok().map(str::to_owned)
}

// Preserves the full previous text or rejects the edit before writing.
fn append_text(previous: &str, reviewed: &str) -> Option<String> {
    let separator = if previous.is_empty() || previous.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let length = previous
        .len()
        .checked_add(separator.len())?
        .checked_add(reviewed.len())?;
    if length > MAX_TEXT {
        return None;
    }
    Some([previous, separator, reviewed].concat())
}

// Sends a text argument to the write or select method.
fn write_edit(
    buffer: &mut [u8],
    serial: u32,
    (provider, owner): (ClipboardProvider, Option<&str>),
    (step, text): (Step, &str),
) -> Result<usize, ErrorCable> {
    let (service, path, interface, member) = match (provider, step) {
        (ClipboardProvider::GPaste, Step::Select) => (SERVICE, FILE_PATH, INTERFACE, "Select"),
        (ClipboardProvider::GPaste, _) => (SERVICE, FILE_PATH, INTERFACE, "Add"),
        (ClipboardProvider::Klipper, _) => (
            "org.kde.klipper",
            b"/klipper".as_slice(),
            "org.kde.klipper.klipper",
            "setClipboardContents",
        ),
    };
    let fields = DataFields::call_method(
        Some(owner.unwrap_or(service)),
        DirectoryPath::new(path)?,
        interface,
        member,
        MethodSignature::new(b"s")?,
    );
    let mut message = WriterMessage::new(
        buffer,
        OrderBytes::Small,
        (TypeMessage::CallMethod, Flags::WITHOUT_STARTUP),
        serial,
        &fields,
    )?;
    message.message_body().write_string(text)?;
    message.complete().map(<[u8]>::len)
}

// Confirms each step's protocol without accepting a reply from another operation.
fn read_reply(request: &Writing, outcome: &RequestFinished<'_>) -> Reply {
    let Ok(message) = outcome.correspondence() else {
        return Reply::Rejected;
    };
    match outcome.end_point() {
        EndRequest::ErrorRemote if unknown_service(&message) => return Reply::MissingProvider,
        EndRequest::Response => {}
        _ => return Reply::Rejected,
    }
    match request.step {
        Step::Read | Step::Verify => extract_text(&message, request.provider)
            .filter(|text| text.len() <= MAX_TEXT)
            .map_or(Reply::Rejected, |text| Reply::Text(text.to_owned())),
        Step::Find => {
            find_added(&message, &request.text).map_or(Reply::Rejected, Reply::Identifier)
        }
        Step::Store | Step::Select
            if message
                .masthead()
                .data_fields
                .signature_body()
                .bytes()
                .is_empty() =>
        {
            Reply::Stored
        }
        _ => Reply::Rejected,
    }
}

// Selects only the entry that matches the newly added text.
fn find_added(message: &infrastructure_dbus::MessageText<'_>, text: &str) -> Option<String> {
    if message.masthead().data_fields.signature_body().bytes() != b"ss" {
        return None;
    }
    let mut body = message.message_body();
    let uuid = body.read_string().ok()?.spoken_text().ok()?;
    let added = body.read_string().ok()?.spoken_text().ok()?;
    (added == text && !uuid.is_empty() && uuid.len() <= 128 && body.remaining() == 0)
        .then(|| uuid.to_owned())
}

#[cfg(test)]
mod tests {
    use infrastructure_dbus::MessageText;

    use super::{
        ClipboardProvider, ClipboardWriting, IdentifierRequest, MAX_TEXT, Reply, Step, Writing,
        append_text,
    };

    // Who gets the call of a step, and whether the call has this text.
    fn sent(request: &Writing, next: (Step, Option<&str>), text: &str) -> (String, bool) {
        let mut buffer = [0_u8; 512];
        let length = request.write_step(&mut buffer, 1, next).unwrap();
        let bytes = &buffer[..length];
        let message = MessageText::decode_message(bytes).unwrap();
        let to = message.masthead().data_fields.destination.unwrap();
        let has_text = bytes
            .windows(text.len())
            .any(|part| part == text.as_bytes());
        (to.spoken_text().unwrap().to_owned(), has_text)
    }

    // A text on its way to be put after another one.
    fn appending(provider: ClipboardProvider) -> Writing {
        Writing {
            id: IdentifierRequest::from_serial(1),
            provider,
            fallback: Some(provider.alternate()),
            text: "dos".to_owned(),
            previous: None,
            step: Step::Read,
            owner: None,
        }
    }

    // The first manager answers by its own name, and then another one takes the name of the service. Every
    // step after the first one goes to the first manager, which is the only one that gets the text.
    #[test]
    fn each_step_goes_to_the_manager_that_answered() {
        let text = |text: &str| Reply::Text(text.to_owned());
        let after_store = Reply::Identifier("uuid".to_owned());
        for (provider, service, answers) in [
            (
                ClipboardProvider::GPaste,
                "org.gnome.GPaste",
                vec![
                    text("uno"),
                    text("uno"),
                    Reply::Stored,
                    after_store,
                    Reply::Stored,
                ],
            ),
            (
                ClipboardProvider::Klipper,
                "org.kde.klipper",
                vec![text("uno"), text("uno"), Reply::Stored],
            ),
        ] {
            let mut request = appending(provider);
            assert_eq!(
                sent(&request, (Step::Read, None), "dos"),
                (service.to_owned(), false)
            );
            let mut stored = 0;
            let count = answers.len();
            for (place, reply) in answers.into_iter().enumerate() {
                let sender = if place == 0 { ":1.42" } else { ":1.99" };
                let next = request.next_step(reply, Some(sender.to_owned()));
                if place + 1 == count {
                    assert!(matches!(next, Err(ClipboardWriting::Written)));
                    break;
                }
                let Ok((step, selector)) = next else {
                    panic!("the step {place} ended it");
                };
                let (to, has_text) = sent(&request, (step, selector.as_deref()), "uno\ndos");
                assert_eq!(to, ":1.42", "{place}");
                stored += usize::from(has_text);
                request.step = step;
            }
            assert_eq!(stored, 1);
        }
    }

    // Rejects the excess instead of truncating the original.
    #[test]
    fn appends_without_losing_existing_text() {
        assert_eq!(append_text("uno", "dos").as_deref(), Some("uno\ndos"));
        assert_eq!(append_text("uno\n", "dos").as_deref(), Some("uno\ndos"));
        assert_eq!(append_text("", "dos").as_deref(), Some("dos"));
        assert_eq!(append_text(&"ñ".repeat(MAX_TEXT / 2), "dos"), None);
    }
}
