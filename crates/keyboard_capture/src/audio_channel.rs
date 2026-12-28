//! Private transport: one non-blocking advance per call, with no internal waits.

use crate::protocol::{ErrorProtocol, LENGTH, WireFrame};
use ffi_linux::{Errno, receive_bytes, send_bytes};
use std::{
    error::Error,
    fmt,
    os::fd::{AsFd, BorrowedFd},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorChannel {
    ClosedItem,
    Busy,
    EndPartial,
    Transport(Errno),
    Protocol(ErrorProtocol),
}
impl fmt::Display for ErrorChannel {
    fn fmt(&self, destination: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(destination, "{self:?}")
    }
}
impl Error for ErrorChannel {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Transport(error) => Some(error),
            Self::Protocol(error) => Some(error),
            _ => None,
        }
    }
}

pub struct Channel<S: AsFd> {
    socket: Option<S>,
    data_transmission: [u8; LENGTH],
    delivered_message: Option<usize>,
    reception: [u8; LENGTH],
    delivered_value: usize,
}

impl<S: AsFd> Channel<S> {
    /// Requires a socket configured as non-blocking before taking ownership of it.
    pub const fn new_item(socket: S) -> Self {
        Self {
            socket: Some(socket),
            data_transmission: [0; LENGTH],
            delivered_message: None,
            reception: [0; LENGTH],
            delivered_value: 0,
        }
    }

    pub fn descriptor(&self) -> Option<BorrowedFd<'_>> {
        self.socket.as_ref().map(AsFd::as_fd)
    }

    pub fn enqueue(&mut self, plot: WireFrame) -> Result<(), ErrorChannel> {
        if self.socket.is_none() {
            return Err(ErrorChannel::ClosedItem);
        }
        if self.delivered_message.is_some() {
            return Err(ErrorChannel::Busy);
        }
        match plot.serialize() {
            Ok(bytes) => {
                self.data_transmission = bytes;
                self.delivered_message = Some(0);
                Ok(())
            }
            Err(error) => Err(self.complete(ErrorChannel::Protocol(error))),
        }
    }

    /// Returns true when no bytes remain pending transmission.
    pub fn transmit(&mut self) -> Result<bool, ErrorChannel> {
        self.transmit_with(|socket, bytes| send_bytes(socket, bytes))
    }

    // One advance with a given way of sending, which a test can cut short.
    fn transmit_with(
        &mut self,
        send: impl FnOnce(&S, &[u8]) -> Result<usize, Errno>,
    ) -> Result<bool, ErrorChannel> {
        let socket = self.socket.as_ref().ok_or(ErrorChannel::ClosedItem)?;
        let Some(cursor) = self.delivered_message else {
            return Ok(true);
        };
        match send(socket, &self.data_transmission[cursor..]) {
            Ok(0) => Err(self.complete(ErrorChannel::ClosedItem)),
            Ok(quantity) => {
                let following = cursor + quantity;
                self.delivered_message = if following == LENGTH {
                    None
                } else {
                    Some(following)
                };
                Ok(self.delivered_message.is_none())
            }
            Err(Errno::AGAIN | Errno::INTR) => Ok(false),
            Err(error) => Err(self.complete(ErrorChannel::Transport(error))),
        }
    }

    pub fn receive(&mut self) -> Result<Option<WireFrame>, ErrorChannel> {
        let socket = self.socket.as_ref().ok_or(ErrorChannel::ClosedItem)?;
        match receive_bytes(socket, &mut self.reception[self.delivered_value..]) {
            Ok(0) => {
                let error = if self.delivered_value == 0 {
                    ErrorChannel::ClosedItem
                } else {
                    ErrorChannel::EndPartial
                };
                Err(self.complete(error))
            }
            Ok(quantity) => {
                self.delivered_value += quantity;
                if self.delivered_value < LENGTH {
                    return Ok(None);
                }
                match WireFrame::decode_message(&self.reception) {
                    Ok(plot) => {
                        self.delivered_value = 0;
                        Ok(Some(plot))
                    }
                    Err(error) => Err(self.complete(ErrorChannel::Protocol(error))),
                }
            }
            Err(Errno::AGAIN | Errno::INTR) => Ok(None),
            Err(error) => Err(self.complete(ErrorChannel::Transport(error))),
        }
    }

    fn complete(&mut self, error: ErrorChannel) -> ErrorChannel {
        self.socket = None;
        self.delivered_message = None;
        self.delivered_value = 0;
        error
    }
}

#[cfg(test)]
mod test_suite {
    use super::{Channel, ErrorChannel};
    use crate::protocol::{ErrorProtocol, WireFrame};
    use std::{
        io::{self, Read, Write},
        os::unix::net::UnixStream,
    };
    fn couple() -> io::Result<(Channel<UnixStream>, UnixStream)> {
        let (local, remote) = UnixStream::pair()?;
        local.set_nonblocking(true)?;
        remote.set_nonblocking(true)?;
        Ok((Channel::new_item(local), remote))
    }
    fn hello() -> WireFrame {
        WireFrame::GreetingHello([0x7a; 16])
    }
    #[test]
    fn fragments_and_pending_data_preserve_cursor() -> Result<(), Box<dyn std::error::Error>> {
        let (mut audio_channel, mut remote) = couple()?;
        let bytes = hello().serialize()?;
        assert_eq!(audio_channel.receive()?, None);
        assert_eq!(remote.write(&bytes[..8])?, 8);
        assert_eq!(audio_channel.receive()?, None);
        assert_eq!(audio_channel.receive()?, None);
        assert_eq!(audio_channel.delivered_value, 8);
        assert_eq!(remote.write(&bytes[8..])?, 24);
        assert_eq!(audio_channel.receive()?, Some(hello()));
        Ok(())
    }
    #[test]
    fn coalesced_frames_are_delivered_one_per_call() -> Result<(), Box<dyn std::error::Error>> {
        let (mut audio_channel, mut remote) = couple()?;
        let ready_state = WireFrame::Ready([0x7a; 16]);
        let mut bytes = [0; 64];
        bytes[..32].copy_from_slice(&hello().serialize()?);
        bytes[32..].copy_from_slice(&ready_state.serialize()?);
        assert_eq!(remote.write(&bytes)?, 64);
        assert_eq!(audio_channel.receive()?, Some(hello()));
        assert_eq!(audio_channel.receive()?, Some(ready_state));
        assert_eq!(audio_channel.receive()?, None);
        Ok(())
    }
    fn closed_item(audio_channel: &mut Channel<UnixStream>) {
        assert!(audio_channel.descriptor().is_none());
        assert_eq!(audio_channel.receive(), Err(ErrorChannel::ClosedItem));
        assert_eq!(audio_channel.transmit(), Err(ErrorChannel::ClosedItem));
        assert_eq!(
            audio_channel.enqueue(hello()),
            Err(ErrorChannel::ClosedItem)
        );
    }
    #[test]
    fn partial_and_clean_eof_are_terminal() -> Result<(), Box<dyn std::error::Error>> {
        for quantity in [0, 8] {
            let (mut audio_channel, mut remote) = couple()?;
            if quantity > 0 {
                assert_eq!(remote.write(&hello().serialize()?[..quantity])?, quantity);
                assert_eq!(audio_channel.receive()?, None);
            }
            drop(remote);
            assert_eq!(
                audio_channel.receive(),
                Err(if quantity == 0 {
                    ErrorChannel::ClosedItem
                } else {
                    ErrorChannel::EndPartial
                })
            );
            closed_item(&mut audio_channel);
        }
        Ok(())
    }
    #[test]
    fn invalid_frame_closes_and_releases_descriptor() -> Result<(), Box<dyn std::error::Error>> {
        let (mut audio_channel, mut remote) = couple()?;
        let mut bytes = hello().serialize()?;
        bytes[31] = 1;
        assert_eq!(remote.write(&bytes)?, 32);
        assert_eq!(
            audio_channel.receive(),
            Err(ErrorChannel::Protocol(ErrorProtocol::Reserved))
        );
        closed_item(&mut audio_channel);
        let mut byte = [0];
        assert_eq!(remote.read(&mut byte)?, 0);
        Ok(())
    }
    #[test]
    fn closed_peer_does_not_raise_sigpipe() -> Result<(), Box<dyn std::error::Error>> {
        let (mut audio_channel, remote) = couple()?;
        audio_channel.enqueue(hello())?;
        drop(remote);
        assert!(matches!(
            audio_channel.transmit(),
            Err(ErrorChannel::Transport(_))
        ));
        closed_item(&mut audio_channel);
        Ok(())
    }
    #[test]
    fn busy_send_preserves_frame_and_sends_only_remainder() -> Result<(), Box<dyn std::error::Error>>
    {
        let (mut audio_channel, mut remote) = couple()?;
        audio_channel.enqueue(hello())?;
        // A short write and then a full queue, as the socket reports them.
        let short = |socket: &UnixStream, bytes: &[u8]| ffi_linux::send_bytes(socket, &bytes[..8]);
        assert!(!audio_channel.transmit_with(short)?);
        assert!(!audio_channel.transmit_with(|_, _| Err(ffi_linux::Errno::AGAIN))?);
        assert_eq!(
            audio_channel.enqueue(WireFrame::Close(1)),
            Err(ErrorChannel::Busy)
        );
        assert!(audio_channel.transmit()?);
        let mut bytes = [0; 32];
        assert_eq!(remote.read(&mut bytes)?, 32);
        assert_eq!(bytes, hello().serialize()?);
        assert!(audio_channel.transmit()?);
        audio_channel.enqueue(WireFrame::Close(1))?;
        Ok(())
    }
}
