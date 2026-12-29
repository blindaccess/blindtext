//! The clipboard through the managers that keep it, `GPaste` and Klipper.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use application_layer::session_bus::{
    CLIPBOARD_TEXT, Clipboard, ClipboardAnswer, ClipboardEdit, ClipboardQuestion, ClipboardWriting,
};
use domain::TextFixed;
use infrastructure_dbus::{
    DataFields, DirectoryPath, EndRequest, ErrorCable, Flags, IdentifierRequest, MessageText,
    MethodSignature, OrderBytes, RequestFinished, StringValue, TypeMessage, WriterMessage,
};

use super::Watcher;

mod edit;
use edit::Writing;

const SERVICE: &str = "org.gnome.GPaste";
const FILE_PATH: &[u8] = b"/org/gnome/GPaste";
const INTERFACE: &str = "org.gnome.GPaste2";
const COPY_CONTEXT: u64 = 4;
const READ_CONTEXT: u64 = 5;
const TIMEOUT: Duration = Duration::from_millis(250);
pub(super) const RULE: &str = concat!(
    "type='signal',sender='org.gnome.GPaste',path='/org/gnome/GPaste',",
    "interface='org.gnome.GPaste2',member='Update'"
);

/// What a manager has said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reply {
    Text,
    /// Nobody has the name of this manager in the session.
    NoManager,
    Useless,
}

/// The questions that wait for their answer, one of each kind.
#[derive(Default)]
pub(super) struct Questions {
    last_copy: Option<Question>,
    contents: Option<Question>,
    writing: Option<Writing>,
}

impl Questions {
    fn place(&mut self, question: ClipboardQuestion) -> &mut Option<Question> {
        match question {
            ClipboardQuestion::LastCopy => &mut self.last_copy,
            ClipboardQuestion::Contents => &mut self.contents,
        }
    }
}

/// A question that a manager has.
struct Question {
    id: IdentifierRequest,
    provider: ClipboardProvider,
    /// The other manager, if this one is not running.
    fallback: Option<ClipboardProvider>,
}

/// Clipboard managers that expose text over the session bus.
#[derive(Clone, Copy)]
enum ClipboardProvider {
    GPaste,
    Klipper,
}

impl ClipboardProvider {
    // Plasma has Klipper. The other desktops start with GPaste.
    fn preferred() -> Self {
        let is_plasma = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktops| {
            desktops
                .split(':')
                .any(|name| name.eq_ignore_ascii_case("KDE"))
        });
        if is_plasma {
            Self::Klipper
        } else {
            Self::GPaste
        }
    }

    // The other manager, for when the preferred one is not running.
    const fn alternate(self) -> Self {
        match self {
            Self::GPaste => Self::Klipper,
            Self::Klipper => Self::GPaste,
        }
    }

    // Uses only the read methods of each service.
    fn call(self) -> Result<DataFields<'static>, ErrorCable> {
        let (service, path, interface, member, signature) = match self {
            Self::GPaste => (
                SERVICE,
                FILE_PATH,
                INTERFACE,
                "GetElementAtIndex",
                b"t".as_slice(),
            ),
            Self::Klipper => (
                "org.kde.klipper",
                b"/klipper".as_slice(),
                "org.kde.klipper.klipper",
                "getClipboardContents",
                b"".as_slice(),
            ),
        };
        Ok(DataFields::call_method(
            Some(service),
            DirectoryPath::new(path)?,
            interface,
            member,
            MethodSignature::new(signature)?,
        ))
    }
}

impl Clipboard for Watcher {
    fn last_copy(&self) -> Option<Instant> {
        self.copies.look()
    }

    fn ask(&mut self, question: ClipboardQuestion) -> bool {
        self.forget(question);
        let (provider, fallback) = match question {
            // Only GPaste tells when something is copied.
            ClipboardQuestion::LastCopy => (ClipboardProvider::GPaste, None),
            ClipboardQuestion::Contents => {
                let preferred = ClipboardProvider::preferred();
                (preferred, Some(preferred.alternate()))
            }
        };
        self.ask_manager(question, provider, fallback)
    }

    fn answer(
        &mut self,
        question: ClipboardQuestion,
        text: &mut TextFixed<CLIPBOARD_TEXT>,
    ) -> ClipboardAnswer {
        let Some(Question {
            id,
            provider,
            fallback,
        }) = *self.questions.place(question)
        else {
            return ClipboardAnswer::Unavailable;
        };
        let mut reply = None;
        let pickup = self.client.collect_if(
            |context| context == context_of(question),
            |outcome| {
                if outcome.identifier() == id {
                    reply = Some(read_reply(outcome, text, question, provider));
                }
            },
        );
        let answer = match (reply, fallback) {
            // A question that entered while the connection was closing has no answer.
            (None, _) if !pickup.closed_item => return ClipboardAnswer::Waiting,
            (Some(Reply::Text), _) => ClipboardAnswer::Ready,
            (Some(Reply::NoManager), Some(other)) if self.ask_manager(question, other, None) => {
                return ClipboardAnswer::Waiting;
            }
            _ => ClipboardAnswer::Unavailable,
        };
        *self.questions.place(question) = None;
        answer
    }

    fn forget(&mut self, question: ClipboardQuestion) {
        if let Some(asked) = self.questions.place(question).take() {
            let _ = self.client.cancel(asked.id);
        }
    }

    fn write(&mut self, edit: ClipboardEdit, text: String) -> bool {
        self.questions.writing = self.start_writing(ClipboardProvider::preferred(), edit, text);
        self.questions.writing.is_some()
    }

    fn writing(&mut self) -> ClipboardWriting {
        let Some(mut writing) = self.questions.writing.take() else {
            return ClipboardWriting::Unavailable;
        };
        let state = self.advance_writing(&mut writing);
        if state == ClipboardWriting::Pending {
            self.questions.writing = Some(writing);
        }
        state
    }
}

impl Watcher {
    // Sends a question to one manager, and leaves out the late answers of its kind.
    fn ask_manager(
        &mut self,
        question: ClipboardQuestion,
        provider: ClipboardProvider,
        fallback: Option<ClipboardProvider>,
    ) -> bool {
        let context = context_of(question);
        self.client
            .collect_if(|received| received == context, |_| {});
        let sent = self
            .client
            .send_request(context, Some(TIMEOUT), |buffer, serial| {
                write_request(buffer, serial, provider, None)
            });
        let asked = sent.ok().map(|id| Question {
            id,
            provider,
            fallback,
        });
        let place = self.questions.place(question);
        *place = asked;
        place.is_some()
    }
}

// The mark that the answers of a question carry.
const fn context_of(question: ClipboardQuestion) -> u64 {
    match question {
        ClipboardQuestion::LastCopy => COPY_CONTEXT,
        ClipboardQuestion::Contents => READ_CONTEXT,
    }
}

pub(super) fn notifies_change(correspondence: &MessageText<'_>) -> bool {
    let data_fields = correspondence.masthead().data_fields;
    let interface = data_fields.interface.map(StringValue::bytes);
    let member = data_fields.member.map(StringValue::bytes);
    data_fields.destination.is_none()
        && data_fields
            .file_path
            .is_some_and(|file_path| file_path.bytes() == FILE_PATH)
        && interface == Some(INTERFACE.as_bytes())
        && member == Some(b"Update")
        && data_fields.signature_body().bytes() == b"sst"
}

// Emits a request without activating a manager that is not running. `owner` is the name of the one
// that has already answered.
fn write_request(
    buffer_data: &mut [u8],
    serial: u32,
    provider: ClipboardProvider,
    owner: Option<&str>,
) -> Result<usize, ErrorCable> {
    let mut fields = provider.call()?;
    if let Some(owner) = owner {
        fields.destination = Some(StringValue::of_text(owner));
    }
    let mut message = WriterMessage::new(
        buffer_data,
        OrderBytes::Small,
        (TypeMessage::CallMethod, Flags::WITHOUT_STARTUP),
        serial,
        &fields,
    )?;
    if matches!(provider, ClipboardProvider::GPaste) {
        message.message_body().write_u64(0)?;
    }
    message.complete().map(<[u8]>::len)
}

// Distinguishes an absent service from an empty or invalid reply.
fn read_reply(
    completed_record: &RequestFinished<'_>,
    spoken_text: &mut TextFixed<CLIPBOARD_TEXT>,
    question: ClipboardQuestion,
    provider: ClipboardProvider,
) -> Reply {
    let Ok(message) = completed_record.correspondence() else {
        return Reply::Useless;
    };
    match completed_record.end_point() {
        EndRequest::ErrorRemote if unknown_service(&message) => return Reply::NoManager,
        EndRequest::Response => {}
        _ => return Reply::Useless,
    }
    let Some(text) = extract_text(&message, provider) else {
        return Reply::Useless;
    };
    let is_whole = !text.is_empty() && text.len() <= CLIPBOARD_TEXT;
    if question == ClipboardQuestion::LastCopy && !is_whole {
        return Reply::Useless;
    }
    spoken_text.clear();
    let _ = spoken_text.write_str(text);
    Reply::Text
}

// Only these errors allow trying another manager without reading someone else's history.
fn unknown_service(message: &MessageText<'_>) -> bool {
    matches!(
        message
            .masthead()
            .data_fields
            .name_error
            .map(StringValue::bytes),
        Some(
            b"org.freedesktop.DBus.Error.ServiceUnknown"
                | b"org.freedesktop.DBus.Error.NameHasNoOwner"
        )
    )
}

// Reads the exact signature of each provider and omits GPaste's identifier.
fn extract_text<'a>(message: &MessageText<'a>, provider: ClipboardProvider) -> Option<&'a str> {
    let expected: &[u8] = match provider {
        ClipboardProvider::GPaste => b"ss",
        ClipboardProvider::Klipper => b"s",
    };
    if message.masthead().data_fields.signature_body().bytes() != expected {
        return None;
    }
    let mut body = message.message_body();
    if matches!(provider, ClipboardProvider::GPaste) {
        body.read_string().ok()?;
    }
    body.read_string().ok()?.spoken_text().ok()
}
