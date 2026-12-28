//! Explicit writing of text to the session's manager.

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
pub enum ClipboardEdit {
    Copy,
    Append,
}

pub enum ClipboardEditState {
    Pending,
    Written,
    Unavailable,
}

#[derive(Clone, Copy)]
enum Step {
    Read,
    Verify,
    Store,
    Find,
    Select,
}

pub struct RequestClipboardEdit {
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
    /// Requests an edit started by the user.
    pub fn request_clipboard_edit(
        &mut self,
        provider: ClipboardProvider,
        edit: ClipboardEdit,
        text: String,
    ) -> Option<RequestClipboardEdit> {
        if text.is_empty() || text.len() > MAX_TEXT || text.contains('\0') {
            return None;
        }
        let step = match edit {
            ClipboardEdit::Copy => Step::Store,
            ClipboardEdit::Append => Step::Read,
        };
        let request_id = self.send_clipboard_edit(provider, step, &text, None)?;
        Some(RequestClipboardEdit {
            id: request_id,
            provider,
            fallback: Some(provider.alternate()),
            text,
            previous: None,
            step,
            owner: None,
        })
    }

    /// Collects the confirmation or moves on to the next step.
    pub fn advance_clipboard_edit(
        &mut self,
        request: &mut RequestClipboardEdit,
    ) -> ClipboardEditState {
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
                ClipboardEditState::Unavailable
            } else {
                ClipboardEditState::Pending
            };
        };
        if !matches!(reply, Reply::MissingProvider) && request.owner.is_none() {
            request.owner = sender;
        }
        self.continue_clipboard_edit(request, reply)
    }

    // Checks whether the manager accepted the write or needs the history to be selected.
    fn continue_clipboard_edit(
        &mut self,
        request: &mut RequestClipboardEdit,
        reply: Reply,
    ) -> ClipboardEditState {
        let (step, selector) = match (request.step, reply) {
            (Step::Store, Reply::Stored)
                if matches!(request.provider, ClipboardProvider::GPaste) =>
            {
                request.fallback = None;
                (Step::Find, None)
            }
            (Step::Store | Step::Select, Reply::Stored) => return ClipboardEditState::Written,
            (Step::Read, Reply::Text(current)) => {
                let Some(merged) = append_text(&current, &request.text) else {
                    return ClipboardEditState::Unavailable;
                };
                request.text = merged;
                request.previous = Some(current);
                request.fallback = None;
                (Step::Verify, None)
            }
            (Step::Verify, Reply::Text(current))
                if request.previous.take().as_deref() == Some(current.as_str()) =>
            {
                (Step::Store, None)
            }
            (Step::Find, Reply::Identifier(uuid)) => (Step::Select, Some(uuid)),
            (step, Reply::MissingProvider) => {
                let Some(fallback) = request.fallback.take() else {
                    return ClipboardEditState::Unavailable;
                };
                request.provider = fallback;
                (step, None)
            }
            _ => return ClipboardEditState::Unavailable,
        };
        let payload = selector.as_deref().unwrap_or(&request.text);
        let owner = request.owner.as_deref();
        let Some(id) = self.send_clipboard_edit(request.provider, step, payload, owner) else {
            return ClipboardEditState::Unavailable;
        };
        request.id = id;
        request.step = step;
        ClipboardEditState::Pending
    }

    // Reserves an asynchronous call without activating the manager if it is not open.
    fn send_clipboard_edit(
        &mut self,
        provider: ClipboardProvider,
        step: Step,
        text: &str,
        owner: Option<&str>,
    ) -> Option<IdentifierRequest> {
        self.client
            .send_request(EDIT_CONTEXT, Some(TIMEOUT), |buffer, serial| match step {
                Step::Read | Step::Verify | Step::Find => {
                    write_request(buffer, serial, provider, owner)
                }
                Step::Store | Step::Select => {
                    write_edit(buffer, serial, (provider, owner), (step, text))
                }
            })
            .ok()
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
        DirectoryPath::new_instance(path)?,
        interface,
        member,
        MethodSignature::new_instance(b"s")?,
    );
    let mut message = WriterMessage::new_item(
        buffer,
        OrderBytes::Small,
        TypeMessage::CallMethod,
        Flags::WITHOUT_STARTUP,
        serial,
        &fields,
    )?;
    message.message_body().write_string(text)?;
    message.complete().map(<[u8]>::len)
}

// Confirms each step's protocol without accepting a reply from another operation.
fn read_reply(request: &RequestClipboardEdit, outcome: &RequestFinished<'_>) -> Reply {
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

    use super::super::write_request;
    use super::{ClipboardProvider, MAX_TEXT, Step, append_text, write_edit};

    // After the first answer every step goes to the manager that gave it, by its own name.
    #[test]
    fn each_step_goes_to_the_manager_that_answered() {
        for provider in [ClipboardProvider::GPaste, ClipboardProvider::Klipper] {
            for owner in [None, Some(":1.42")] {
                let mut buffer = [0_u8; 512];
                let check = |length: usize, buffer: &[u8]| {
                    let message = MessageText::decode_message(&buffer[..length]).unwrap();
                    let to = message.masthead().data_fields.destination.unwrap();
                    assert_eq!(to.spoken_text().unwrap() == ":1.42", owner.is_some());
                };
                let length = write_request(&mut buffer, 1, provider, owner).unwrap();
                check(length, &buffer);
                let edit = (Step::Store, "text");
                let length = write_edit(&mut buffer, 2, (provider, owner), edit).unwrap();
                check(length, &buffer);
            }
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
