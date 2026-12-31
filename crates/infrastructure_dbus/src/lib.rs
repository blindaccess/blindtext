//! Own D-Bus wire. Zero-copy reading, writing over a foreign buffer, authentication and a unix
//! socket connection, with descriptor passing. Sockets are opened and read through `ffi_linux`,
//! without tokio, and the read path does not allocate memory. The loop runs on its own thread,
//! `hilo_bus`, and is handled from another thread through single-producer, single-consumer rings,
//! without locks. Reference: `docs/referencia/16-dbus-cable.md`.

#![forbid(unsafe_code)]
// Everything that arrives is untrusted: production code does not index, does not overflow and does
// not panic.
#![cfg_attr(
    not(test),
    deny(
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        clippy::panic,
        clippy::unreachable,
        clippy::all,
        clippy::unimplemented
    )
)]

mod alignment;
mod authentication;
mod direction_value;
mod faults;
mod input_value;
mod jump;
mod masthead;
mod names;
mod order;
mod outgoing_message;
mod output_writer;
mod reception;
mod screen_reader;
mod signature;
mod string;
mod validation;

pub use alignment::Alignment;
pub use authentication::{
    ClientAuthentication, LONG_MAXIMUM_GUID, LONG_MAXIMUM_LINE, LONG_OUTPUT_AUTHENTICATION,
    Progress, ReasonFails, StateAuthentication,
};
pub use direction_value::{
    AddressesUnix, DirectionUnix, ErrorDirection, TransportUnix, parse_addresses, parse_direction,
};
pub use faults::ErrorCable;
pub use input_value::{Alternative, Amount, Dictionary, List, Values};
pub use masthead::{
    DataFields, Flags, Header, HeaderFixed, LONG_HEADER_FIXED, LONG_MAXIMUM_MESSAGE, MessageText,
    TypeMessage, VERSION_PROTOCOL,
};
pub use names::{
    LONG_MAXIMUM_NAME, validate_interface, validate_member, validate_name_bus, validate_name_error,
};
pub use order::OrderBytes;
pub use outgoing_message::WriterMessage;
pub use output_writer::{MarkList, Writer};
pub use screen_reader::{LONG_MAXIMUM_LIST, Reader};
pub use signature::{
    DEPTH_MAXIMUM_LISTS, DEPTH_MAXIMUM_STRUCTURES, DEPTH_MAXIMUM_TOTAL, LONG_MAXIMUM_SIGNATURE,
    MethodSignature, TypeUnique, Types,
};
pub use string::{DirectoryPath, StringValue};

pub use reception::{ErrorReception, Reception, StateReception};

#[cfg(target_os = "linux")]
mod connection;

#[cfg(target_os = "linux")]
pub use connection::{ConnectionUnix, ErrorConnection};

mod bus_requests;
pub use bus_requests::RequestBus;

mod request_table;
pub use request_table::{
    EmitterSerials, EndRequest, ErrorRequests, IdentifierRequest, Rejection, TableRequests,
    classify_response,
};

mod diagnostics;
pub use diagnostics::{
    ObjectDiagnostic, decode_response_introspect, decode_response_machine_id, decode_response_ping,
};

mod asset_owner;
pub use asset_owner::{ChangeOwner, ErrorOwner, decode_change_owner};

mod properties;
pub use properties::{
    DestinationProperties, TypedProperty, decode_response_get, decode_response_get_all,
};

mod responses;
pub use responses::{
    ErrorResponse, ResponseReleaseName, ResponseRequestName, decode_response_credential_unix,
    decode_response_empties, decode_response_get_name_owner, decode_response_hello,
    decode_response_name_has_owner, decode_response_release_name, decode_response_request_name,
};

#[cfg(target_os = "linux")]
mod connection_input;
#[cfg(target_os = "linux")]
mod unreadable_header;
#[cfg(target_os = "linux")]
pub use connection_input::{ErrorInput, InputConnection, Reading};

#[cfg(target_os = "linux")]
mod connection_authentication;
#[cfg(target_os = "linux")]
pub use connection_authentication::{ErrorAuthenticationConnection, authenticate_connection};

#[cfg(target_os = "linux")]
mod event_loop;
#[cfg(target_os = "linux")]
mod loop_channels;
#[cfg(target_os = "linux")]
mod loop_client;
#[cfg(target_os = "linux")]
pub use event_loop::{
    ConfigurationLoop, ErrorLoop, LoopDbus, MethodResponder, ReasonEnd, ThreadLoop,
};
#[cfg(target_os = "linux")]
pub use loop_channels::AnswerCount;
#[cfg(target_os = "linux")]
pub use loop_client::{ClientLoop, Pickup, RequestFinished};
