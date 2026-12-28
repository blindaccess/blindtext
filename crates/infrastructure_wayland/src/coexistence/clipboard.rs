use std::fmt::Write as _;
use std::time::Duration;

use domain::TextFixed;
use infrastructure_dbus::{
    DataFields, DirectoryPath, EndRequest, ErrorCable, Flags, IdentifierRequest, MessageText,
    MethodSignature, OrderBytes, RequestFinished, StringValue, TypeMessage, WriterMessage,
};

use super::Watcher;

mod edit;
pub use edit::{ClipboardEdit, ClipboardEditState, RequestClipboardEdit};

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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StateClipboard {
    InProgress,
    ReadValue,
    Unsuccessful,
    ProviderUnavailable,
}

/// Clipboard managers that expose text over the session bus.
#[derive(Clone, Copy)]
pub enum ClipboardProvider {
    GPaste,
    Klipper,
}

impl ClipboardProvider {
    /// The other manager that can be queried if the preferred one is not active.
    #[must_use]
    pub const fn alternate(self) -> Self {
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
            DirectoryPath::new_instance(path)?,
            interface,
            member,
            MethodSignature::new_instance(signature)?,
        ))
    }
}

pub const CAPACITY_COPY: usize = 512;

pub struct RequestClipboard {
    id: IdentifierRequest,
    context: u64,
    provider: ClipboardProvider,
    current_status: StateClipboard,
    spoken_text: TextFixed<CAPACITY_COPY>,
}

impl RequestClipboard {
    #[must_use]
    pub fn spoken_text(&self) -> &str {
        self.spoken_text.as_str()
    }

    /// Indicates that only the prefix of the text was kept.
    #[must_use]
    pub const fn shortened(&self) -> bool {
        self.spoken_text.trimmed()
    }
}

impl Watcher {
    /// Queries the clipboard to validate the echo of a copy.
    pub fn request_clipboard(&mut self) -> Option<RequestClipboard> {
        self.request_clipboard_using(COPY_CONTEXT, ClipboardProvider::GPaste)
    }

    /// Queries the clipboard's last text on explicit request.
    pub fn request_read_clipboard(
        &mut self,
        provider: ClipboardProvider,
    ) -> Option<RequestClipboard> {
        self.request_clipboard_using(READ_CONTEXT, provider)
    }

    // Keeps the confirmation and read replies independent.
    fn request_clipboard_using(
        &mut self,
        context: u64,
        provider: ClipboardProvider,
    ) -> Option<RequestClipboard> {
        let client = &mut self.client;
        client.collect_if(|received| received == context, |_| {});
        let id = client
            .send_request(context, Some(TIMEOUT), |buffer, serial| {
                write_request(buffer, serial, provider, None)
            })
            .ok()?;
        Some(new_request(id, context, provider))
    }
}

impl Watcher {
    pub fn cancel_clipboard(&mut self, request: &RequestClipboard) {
        let _ = self.client.cancel(request.id);
    }
}

impl Watcher {
    pub fn advance_clipboard(&mut self, request: &mut RequestClipboard) -> StateClipboard {
        let target_context = request.context;
        let pickup = self.client.collect_if(
            |context| context == target_context,
            |outcome| request.read_from(outcome),
        );
        // A question that entered while the connection was closing has no answer.
        if pickup.closed_item && request.current_status == StateClipboard::InProgress {
            request.current_status = StateClipboard::Unsuccessful;
        }
        request.current_status
    }
}

impl RequestClipboard {
    fn read_from(&mut self, outcome: &RequestFinished<'_>) {
        if outcome.identifier() == self.id {
            self.current_status = read_result(
                outcome,
                &mut self.spoken_text,
                self.context == READ_CONTEXT,
                self.provider,
            );
        }
    }
}

fn new_request(
    id: IdentifierRequest,
    context: u64,
    provider: ClipboardProvider,
) -> RequestClipboard {
    RequestClipboard {
        id,
        context,
        provider,
        current_status: StateClipboard::InProgress,
        spoken_text: TextFixed::new_item(),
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
    let mut message = WriterMessage::new_item(
        buffer_data,
        OrderBytes::Small,
        TypeMessage::CallMethod,
        Flags::WITHOUT_STARTUP,
        serial,
        &fields,
    )?;
    if matches!(provider, ClipboardProvider::GPaste) {
        message.message_body().write_u64(0)?;
    }
    message.complete().map(<[u8]>::len)
}

// Distinguishes an absent service from an empty or invalid reply.
fn read_result(
    completed_record: &RequestFinished<'_>,
    spoken_text: &mut TextFixed<CAPACITY_COPY>,
    allow_prefix: bool,
    provider: ClipboardProvider,
) -> StateClipboard {
    let Ok(message) = completed_record.correspondence() else {
        return StateClipboard::Unsuccessful;
    };
    match completed_record.end_point() {
        EndRequest::ErrorRemote if unknown_service(&message) => {
            return StateClipboard::ProviderUnavailable;
        }
        EndRequest::Response => {}
        _ => return StateClipboard::Unsuccessful,
    }
    let Some(text) = extract_text(&message, provider) else {
        return StateClipboard::Unsuccessful;
    };
    if !allow_prefix && (text.is_empty() || text.len() > CAPACITY_COPY) {
        return StateClipboard::Unsuccessful;
    }
    let _ = spoken_text.write_str(text);
    StateClipboard::ReadValue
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
