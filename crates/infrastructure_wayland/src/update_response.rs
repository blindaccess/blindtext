//! Pure conversion of a D-Bus request's result into the grab update.

// Keeps the remote name copyable inline; a box would allocate on failure in the getter.
#![allow(clippy::result_large_err)]

use thiserror::Error;

use infrastructure_dbus::{
    EndRequest, ErrorCable, ErrorResponse, MessageText, TypeMessage, decode_response_empties,
    validate_name_error,
};

/// Remote error name, copied inline; the body text is not kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ErrorRemoteShortcuts {
    object_name: [u8; 255],
    length: usize,
}

impl ErrorRemoteShortcuts {
    fn from_message(correspondence: &MessageText<'_>) -> Result<Self, ErrorUpdateShortcuts> {
        let masthead = correspondence.masthead();
        if masthead.fixed.value_type != TypeMessage::Error {
            return Err(ErrorUpdateShortcuts::Response(ErrorResponse::NoIsResponse));
        }
        let string = masthead
            .data_fields
            .name_error
            .ok_or(ErrorUpdateShortcuts::Cable(ErrorCable::NameErrorInvalid))?;
        validate_name_error(string.bytes()).map_err(ErrorUpdateShortcuts::Cable)?;
        let object_name = string.text().map_err(ErrorUpdateShortcuts::Cable)?;
        let mut value_copy = [0_u8; 255];
        let length = object_name.len();
        let destination = value_copy
            .get_mut(..length)
            .ok_or(ErrorUpdateShortcuts::Cable(ErrorCable::NameErrorInvalid))?;
        destination.copy_from_slice(object_name.as_bytes());
        Ok(Self {
            object_name: value_copy,
            length,
        })
    }

    /// Valid D-Bus name of the remote error.
    #[must_use]
    pub fn object_name(&self) -> &str {
        // The constructor validates the error name, which accepts only ASCII.
        core::str::from_utf8(self.object_name.get(..self.length).unwrap_or_default())
            .unwrap_or_default()
    }
}

/// Failures applying the reply to a grab update.
#[allow(clippy::large_enum_variant)] // remote name inline, without reserving in the reception.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum ErrorUpdateShortcuts {
    #[error("teclado.cable")]
    Cable(#[from] ErrorCable),
    #[error("teclado.respuesta")]
    Response(#[from] ErrorResponse),
    #[error("teclado.remoto")]
    Remote(ErrorRemoteShortcuts),
    #[error("teclado.plazo")]
    Deadline,
    #[error("teclado.cerrado")]
    ClosedState,
    #[error("teclado.pedido_terminado: {0:?}")]
    EndRequest(EndRequest),
    #[error("teclado.contexto_agotado")]
    ContextExhausted,
    #[error("teclado.envio")]
    Sending,
    #[error("teclado.remitente_inesperado")]
    SenderUnexpected,
    #[error("teclado.contexto_inesperado")]
    ContextUnexpected {
        anticipated: Option<u64>,
        delivered_value: u64,
    },
}

/// Validates an empty success reply or keeps the name of a remote error.
///
/// The caller must pass the already-decoded message when one exists. Local terminals do not require
/// a message. This function neither reserves memory nor retains remote text.
pub(crate) fn decode_message(
    end_point: EndRequest,
    correspondence: Option<&MessageText<'_>>,
) -> Result<(), ErrorUpdateShortcuts> {
    match end_point {
        EndRequest::Response => {
            let correspondence = correspondence
                .ok_or(ErrorUpdateShortcuts::Response(ErrorResponse::NoIsResponse))?;
            decode_response_empties(correspondence).map_err(ErrorUpdateShortcuts::Response)
        }
        EndRequest::ErrorRemote => {
            let correspondence =
                correspondence.ok_or(ErrorUpdateShortcuts::Response(ErrorResponse::ErrorRemote))?;
            Err(ErrorUpdateShortcuts::Remote(
                ErrorRemoteShortcuts::from_message(correspondence)?,
            ))
        }
        EndRequest::Deadline => Err(ErrorUpdateShortcuts::Deadline),
        EndRequest::ClosedState => Err(ErrorUpdateShortcuts::ClosedState),
        other_item => Err(ErrorUpdateShortcuts::EndRequest(other_item)),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::{ErrorUpdateShortcuts, decode_message};
    use infrastructure_dbus::{
        DataFields, EndRequest, ErrorCable, ErrorResponse, Flags, MessageText, MethodSignature,
        OrderBytes, StringValue, TypeMessage, Writer, WriterMessage,
    };

    fn write_message<'a>(
        buffer_data: &'a mut [u8],
        (order, value_type): (OrderBytes, TypeMessage),
        signature: MethodSignature<'_>,
        name_error: Option<StringValue<'_>>,
        write_body: impl FnOnce(&mut Writer<'_>),
    ) -> Result<&'a [u8], ErrorCable> {
        let data_fields = DataFields {
            serial_response: Some(4),
            signature: Some(signature),
            name_error,
            ..DataFields::default()
        };
        let mut output_writer = WriterMessage::new(
            buffer_data,
            order,
            (value_type, Flags::default()),
            5,
            &data_fields,
        )?;
        write_body(output_writer.message_body());
        output_writer.complete()
    }

    #[test]
    fn empty_reply_decodes_in_both_orders() {
        for order in [OrderBytes::Small, OrderBytes::Large] {
            let mut buffer_data = [0_u8; 256];
            let bytes = write_message(
                &mut buffer_data,
                (order, TypeMessage::ReturnMethod),
                MethodSignature::EMPTIES,
                None,
                |_| {},
            )
            .unwrap();
            let response = MessageText::decode_message(bytes).unwrap();
            assert_eq!(
                decode_message(EndRequest::Response, Some(&response)),
                Ok(())
            );
        }
    }

    #[test]
    fn reply_rejects_body_and_nonempty_signature() {
        let mut buffer_data = [0_u8; 256];
        let bytes = write_message(
            &mut buffer_data,
            (OrderBytes::Small, TypeMessage::ReturnMethod),
            MethodSignature::new(b"u").unwrap(),
            None,
            |message_body| message_body.write_u32(9).unwrap(),
        )
        .unwrap();
        let with_body = MessageText::decode_message(bytes).unwrap();
        assert!(matches!(
            decode_message(EndRequest::Response, Some(&with_body)),
            Err(ErrorUpdateShortcuts::Response(
                ErrorResponse::SignatureUnexpected { .. }
            ))
        ));
    }

    #[test]
    fn remote_error_keeps_inline_name_but_omits_body() {
        const DETAIL: &str = "secret detail";
        let read = |body: Option<&str>| {
            let mut buffer_data = [0_u8; 256];
            let signature = body.map_or(MethodSignature::EMPTIES, |_| {
                MethodSignature::new(b"s").unwrap()
            });
            let bytes = write_message(
                &mut buffer_data,
                (OrderBytes::Large, TypeMessage::Error),
                signature,
                Some(StringValue::of_text("org.example.Error")),
                |writer| {
                    if let Some(text) = body {
                        writer.write_string(text).unwrap();
                    }
                },
            )
            .unwrap();
            let remote = MessageText::decode_message(bytes).unwrap();
            decode_message(EndRequest::ErrorRemote, Some(&remote))
        };
        // most services explain their error, and that changes nothing of what is known of it
        assert_eq!(read(Some(DETAIL)), read(None));
        let Err(ErrorUpdateShortcuts::Remote(error)) = read(Some(DETAIL)) else {
            panic!("se esperaba el error remoto");
        };
        assert!(!error.object_name.windows(6).any(|bytes| bytes == b"secret"));
        assert_eq!(error.object_name(), "org.example.Error");
        assert_eq!(
            error.object_name.get(..error.length),
            Some(b"org.example.Error".as_slice())
        );
    }

    #[test]
    fn timeout_and_shutdown_need_no_message() {
        assert_eq!(
            decode_message(EndRequest::Deadline, None),
            Err(ErrorUpdateShortcuts::Deadline)
        );
        assert_eq!(
            decode_message(EndRequest::ClosedState, None),
            Err(ErrorUpdateShortcuts::ClosedState)
        );
    }
}
