//! Requests that control waits for, one at a time.

use std::time::Instant;

use super::MonitorKeyboard;
use super::failures::{ErrorMonitorKeyboard, ErrorRemoteMonitor};
use super::owner_names::NameUniqueInline;
use infrastructure_dbus::{
    EndRequest, ErrorCable, ErrorResponse, MessageText, OrderBytes, RequestBus, RequestFinished,
};

// Seven for opening, five for identity and one for initial shortcuts.
pub(super) const MAXIMUM_RPC: u64 = 13;

#[derive(Clone, Copy)]
pub(super) enum SourceRpc {
    Bus,
    Manager,
}

impl MonitorKeyboard {
    pub(super) fn administration<R>(
        &mut self,
        submission: RequestBus<'_>,
        upper_bound: Instant,
        read_from: impl FnOnce(&MessageText<'_>) -> Result<R, ErrorMonitorKeyboard>,
    ) -> Result<R, ErrorMonitorKeyboard> {
        self.rpc(
            upper_bound,
            SourceRpc::Bus,
            |buffer_data, serial| {
                submission
                    .author(buffer_data, OrderBytes::Small, serial)
                    .map(<[u8]>::len)
            },
            read_from,
        )
    }

    pub(super) fn rpc<R>(
        &mut self,
        upper_bound: Instant,
        origin_state: SourceRpc,
        author: impl FnOnce(&mut [u8], u32) -> Result<usize, ErrorCable>,
        read_from: impl FnOnce(&MessageText<'_>) -> Result<R, ErrorMonitorKeyboard>,
    ) -> Result<R, ErrorMonitorKeyboard> {
        self.check_reception()?;
        // Inline copy of the destination before sending; the reply's sender is not adopted.
        let asset_owner = self.owner_asked(origin_state)?;
        let destination = asset_owner
            .as_ref()
            .map_or("org.freedesktop.DBus", |owner| owner.spoken_text());
        let context = self.send(upper_bound, author)?;
        let mut read_from = Some(read_from);
        loop {
            self.check_reception()?;
            let mut response = None;
            let pickup = self.client.gather(|completed_record| {
                if completed_record.context() == context
                    && let Some(read_from) = read_from.take()
                {
                    response = Some(read_answer(completed_record, destination, read_from));
                }
            });
            if let Some(response) = response {
                return response;
            }
            if pickup.closed_item {
                return Err(ErrorMonitorKeyboard::ClosedState);
            }
            if !self.client.wait_results(upper_bound)? {
                return Err(ErrorMonitorKeyboard::Deadline);
            }
        }
    }

    fn owner_asked(
        &self,
        origin_state: SourceRpc,
    ) -> Result<Option<NameUniqueInline>, ErrorMonitorKeyboard> {
        match origin_state {
            SourceRpc::Bus => Ok(None),
            SourceRpc::Manager => self.owner().map(Some),
        }
    }

    /// Sends a request with the next number; the opening makes only a few.
    fn send(
        &mut self,
        upper_bound: Instant,
        author: impl FnOnce(&mut [u8], u32) -> Result<usize, ErrorCable>,
    ) -> Result<u64, ErrorMonitorKeyboard> {
        let context = self
            .context
            .checked_add(1)
            .filter(|input_value| *input_value <= MAXIMUM_RPC)
            .ok_or(ErrorMonitorKeyboard::Configuration)?;
        self.context = context;
        self.client
            .send_request(context, Some(remaining(upper_bound)?), author)?;
        Ok(context)
    }

    /// The unique name of the manager, once it is known.
    pub(super) fn owner(&self) -> Result<NameUniqueInline, ErrorMonitorKeyboard> {
        self.current_status
            .asset_owner
            .get()
            .copied()
            .ok_or(ErrorMonitorKeyboard::Configuration)
    }
}

/// Reads the answer of a finished request, if it comes from who was asked.
pub(super) fn read_answer<R>(
    completed_record: &RequestFinished<'_>,
    destination: &str,
    read_from: impl FnOnce(&MessageText<'_>) -> Result<R, ErrorMonitorKeyboard>,
) -> Result<R, ErrorMonitorKeyboard> {
    match completed_record.end_point() {
        EndRequest::Response | EndRequest::ErrorRemote => {}
        EndRequest::Deadline => return Err(ErrorMonitorKeyboard::Deadline),
        EndRequest::ClosedState => return Err(ErrorMonitorKeyboard::ClosedState),
        other_item => return Err(ErrorMonitorKeyboard::EndRequest(other_item)),
    }
    let correspondence = completed_record.correspondence()?;
    if !response_of_destination(&correspondence, Some(destination.as_bytes())) {
        return Err(ErrorMonitorKeyboard::SenderResponseUnexpected);
    }
    if completed_record.end_point() == EndRequest::ErrorRemote {
        return Err(error_remote(&correspondence)?);
    }
    read_from(&correspondence)
}

pub(super) fn remaining(upper_bound: Instant) -> Result<std::time::Duration, ErrorMonitorKeyboard> {
    upper_bound
        .checked_duration_since(Instant::now())
        .filter(|deadline| !deadline.is_zero())
        .ok_or(ErrorMonitorKeyboard::Deadline)
}

// The bus may reject a call directed to the manager, but must never confirm its success.
pub(super) fn response_of_destination(
    correspondence: &MessageText<'_>,
    destination: Option<&[u8]>,
) -> bool {
    let Some(destination) = destination else {
        return false;
    };
    let masthead = correspondence.masthead();
    let sender = masthead
        .data_fields
        .sender
        .map(infrastructure_dbus::StringValue::bytes);
    let return_or_error = matches!(
        masthead.fixed.value_type,
        infrastructure_dbus::TypeMessage::ReturnMethod | infrastructure_dbus::TypeMessage::Error
    );
    return_or_error
        && (sender == Some(destination)
            || (masthead.fixed.value_type == infrastructure_dbus::TypeMessage::Error
                && sender == Some(b"org.freedesktop.DBus".as_slice())))
}

pub(super) fn error_remote(
    correspondence: &MessageText<'_>,
) -> Result<ErrorMonitorKeyboard, ErrorMonitorKeyboard> {
    let object_name = correspondence
        .masthead()
        .data_fields
        .name_error
        .ok_or(ErrorMonitorKeyboard::Response(ErrorResponse::ErrorRemote))?
        .spoken_text()?
        .to_owned();
    let spoken_text = if correspondence
        .masthead()
        .data_fields
        .signature_body()
        .bytes()
        == b"s"
    {
        let mut message_body = correspondence.message_body();
        let spoken_text = message_body.read_string()?.spoken_text()?.to_owned();
        if message_body.remaining() != 0 {
            return Err(ErrorCable::DataLeftovers {
                remaining_excess: message_body.remaining(),
            }
            .into());
        }
        Some(spoken_text)
    } else {
        None
    };
    let absent = object_name == "org.freedesktop.DBus.Error.NameHasNoOwner";
    let remote = ErrorRemoteMonitor {
        object_name,
        spoken_text,
    };
    Ok(if absent {
        ErrorMonitorKeyboard::ManagerAbsent(remote)
    } else {
        ErrorMonitorKeyboard::Remote(remote)
    })
}
