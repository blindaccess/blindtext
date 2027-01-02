//! Hand the reader name from one `BlindText` instance to another.

use std::time::{Duration, Instant};

use infrastructure_dbus::{
    DirectoryPath, MessageText, RequestBus, ResponseRequestName, StringValue, TypeMessage,
    decode_response_request_name,
};

use super::{ErrorWatcher, Watcher};

pub(super) const READER_NAME: &str = "ar.blindtext.Reader";
const ACTIVE_READER_NAME: &str = "ar.blindtext.Reader.Active";
const ALLOW_REPLACEMENT: u32 = 1;
const REPLACE_EXISTING: u32 = 2;
const DO_NOT_QUEUE: u32 = 4;
const HANDOFF_TIMEOUT: Duration = Duration::from_secs(3);

// Report a conflict without exposing arbitrary data from the session bus.
#[derive(Debug, thiserror::Error)]
pub enum ReaderOwnershipError {
    #[error(transparent)]
    Bus(#[from] ErrorWatcher),
    #[error("reader name is already owned")]
    AlreadyOwned,
    #[error("previous reader did not release its active name")]
    HandoffTimeout,
}

impl Watcher {
    /// Claim the reader name before opening audio and input. Nobody can take it until
    /// [`Self::allow_replacement`]: a reader that still loads its voice could not hand it over, and
    /// both would end.
    ///
    /// # Errors
    /// Returns an error when the name is busy or the previous reader fails to exit.
    pub fn claim_reader(&mut self, replace: bool) -> Result<(), ReaderOwnershipError> {
        let flags = DO_NOT_QUEUE | if replace { REPLACE_EXISTING } else { 0 };
        self.request_reader_name(READER_NAME, flags)?;
        self.wait_for_handoff()
    }

    /// Let another reader take the name, now that this one attends the request. If the bus does not
    /// answer, nobody else can take it either.
    pub(super) fn allow_replacement(&mut self) {
        let _ = self.request_reader_name(READER_NAME, ALLOW_REPLACEMENT | DO_NOT_QUEUE);
    }

    // Request ownership without leaving an instance queued on the bus.
    fn request_reader_name(&mut self, name: &str, flags: u32) -> Result<(), ReaderOwnershipError> {
        let reply = self.invoke(4, RequestBus::RequestName(name, flags), |response| {
            Ok(decode_response_request_name(response)?)
        })?;
        match reply {
            ResponseRequestName::OwnerPrimary | ResponseRequestName::AlreadyIsOwner => Ok(()),
            ResponseRequestName::InQueue | ResponseRequestName::Exists => {
                Err(ReaderOwnershipError::AlreadyOwned)
            }
        }
    }

    // Claim the exclusive active name after the previous reader's cleanup.
    fn wait_for_handoff(&mut self) -> Result<(), ReaderOwnershipError> {
        let deadline = Instant::now() + HANDOFF_TIMEOUT;
        while Instant::now() < deadline {
            match self.request_reader_name(ACTIVE_READER_NAME, DO_NOT_QUEUE) {
                Ok(()) => return Ok(()),
                Err(ReaderOwnershipError::AlreadyOwned) => {
                    std::thread::sleep(Duration::from_millis(15));
                }
                Err(error) => return Err(error),
            }
        }
        Err(ReaderOwnershipError::HandoffTimeout)
    }
}

// Accept only the bus's unicast ownership loss for BlindText's name.
pub(super) fn lost_reader_name(message: &MessageText<'_>) -> bool {
    let header = message.masthead();
    let fields = &header.data_fields;
    if header.fixed.value_type != TypeMessage::Signal
        || fields.path.map(DirectoryPath::bytes) != Some(b"/org/freedesktop/DBus")
        || fields.interface.map(StringValue::bytes) != Some(b"org.freedesktop.DBus")
        || fields.sender.map(StringValue::bytes) != Some(b"org.freedesktop.DBus")
        || fields.member.map(StringValue::bytes) != Some(b"NameLost")
        || fields.signature_body().bytes() != b"s"
    {
        return false;
    }
    let mut body = message.message_body();
    let name = body.read_string().and_then(StringValue::text);
    name.ok() == Some(READER_NAME) && body.remaining() == 0
}
