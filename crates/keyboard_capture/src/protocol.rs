//! Private channel format; the session correlates and does not authorize the capture.

use std::{error::Error, fmt};

pub const LENGTH: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireFrame {
    GreetingHello([u8; 16]),
    Ready([u8; 16]),
    Key {
        sequence_chain: u32,
        device: u32,
        source_code: u16,
        input_value: u8,
        mark_micros: u64,
    },
    Close(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorProtocol {
    Identifier,
    Version,
    Kind,
    Reserved,
    Series,
    Device,
    Code,
    Amount,
}

impl fmt::Display for ErrorProtocol {
    fn fmt(&self, destination: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(destination, "{self:?}")
    }
}
impl Error for ErrorProtocol {}

impl WireFrame {
    pub fn serialize(self) -> Result<[u8; LENGTH], ErrorProtocol> {
        let mut bytes = [0; LENGTH];
        bytes[..4].copy_from_slice(b"BTKC");
        bytes[4..6].copy_from_slice(&1_u16.to_le_bytes());
        let (value_type, sequence_chain) = match self {
            Self::GreetingHello(session) | Self::Ready(session) => {
                bytes[12..28].copy_from_slice(&session);
                (
                    if matches!(self, Self::GreetingHello(..)) {
                        1_u16
                    } else {
                        2
                    },
                    0,
                )
            }
            Self::Key {
                sequence_chain,
                device,
                source_code,
                input_value,
                mark_micros,
            } => {
                bytes[12..16].copy_from_slice(&device.to_le_bytes());
                bytes[16..18].copy_from_slice(&source_code.to_le_bytes());
                bytes[18] = input_value;
                bytes[20..28].copy_from_slice(&mark_micros.to_le_bytes());
                (3, sequence_chain)
            }
            Self::Close(sequence_chain) => (4, sequence_chain),
        };
        bytes[6..8].copy_from_slice(&value_type.to_le_bytes());
        bytes[8..12].copy_from_slice(&sequence_chain.to_le_bytes());
        // The same validation governs incoming and outgoing bytes.
        Self::decode_message(&bytes)?;
        Ok(bytes)
    }

    pub fn decode_message(bytes: &[u8; LENGTH]) -> Result<Self, ErrorProtocol> {
        use ErrorProtocol as E;
        if &bytes[..4] != b"BTKC" {
            return Err(E::Identifier);
        }
        if u16::from_le_bytes(extract(bytes, 4)) != 1 {
            return Err(E::Version);
        }
        if bytes[28..].iter().any(|byte| *byte != 0) {
            return Err(E::Reserved);
        }
        match u16::from_le_bytes(extract(bytes, 6)) {
            1 => Ok(Self::GreetingHello(decode_session(bytes)?)),
            2 => Ok(Self::Ready(decode_session(bytes)?)),
            3 => decode_key(bytes),
            4 => decode_close(bytes),
            _ => Err(E::Kind),
        }
    }
}

/// Reads the number that orders a key or a close; it is never zero.
fn decode_sequence(bytes: &[u8; LENGTH]) -> Result<u32, ErrorProtocol> {
    match u32::from_le_bytes(extract(bytes, 8)) {
        0 => Err(ErrorProtocol::Series),
        sequence_chain => Ok(sequence_chain),
    }
}

/// Reads the session of a greeting, which goes without a number.
fn decode_session(bytes: &[u8; LENGTH]) -> Result<[u8; 16], ErrorProtocol> {
    if decode_sequence(bytes).is_ok() {
        return Err(ErrorProtocol::Series);
    }
    Ok(extract(bytes, 12))
}

/// Reads a key and checks each one of its fields.
fn decode_key(bytes: &[u8; LENGTH]) -> Result<WireFrame, ErrorProtocol> {
    let sequence_chain = decode_sequence(bytes)?;
    if bytes[19] != 0 {
        return Err(ErrorProtocol::Reserved);
    }
    let device = u32::from_le_bytes(extract(bytes, 12));
    let source_code = u16::from_le_bytes(extract(bytes, 16));
    let input_value = bytes[18];
    if device == 0 {
        return Err(ErrorProtocol::Device);
    }
    if !(1..=767).contains(&source_code) {
        return Err(ErrorProtocol::Code);
    }
    if input_value > 2 {
        return Err(ErrorProtocol::Amount);
    }
    Ok(WireFrame::Key {
        sequence_chain,
        device,
        source_code,
        input_value,
        mark_micros: u64::from_le_bytes(extract(bytes, 20)),
    })
}

/// Reads a close, which has nothing after its number.
fn decode_close(bytes: &[u8; LENGTH]) -> Result<WireFrame, ErrorProtocol> {
    let sequence_chain = decode_sequence(bytes)?;
    if bytes[12..28].iter().any(|byte| *byte != 0) {
        return Err(ErrorProtocol::Reserved);
    }
    Ok(WireFrame::Close(sequence_chain))
}

fn extract<const N: usize>(bytes: &[u8; LENGTH], startup_state: usize) -> [u8; N] {
    let mut output_result = [0; N];
    output_result.copy_from_slice(&bytes[startup_state..startup_state + N]);
    output_result
}

#[cfg(test)]
mod test_suite {
    use super::{ErrorProtocol as E, WireFrame};
    #[test]
    fn key_vector_uses_explicit_little_endian() -> Result<(), E> {
        let plot = WireFrame::Key {
            sequence_chain: 0x0403_0201,
            device: 0x0807_0605,
            source_code: 0x0201,
            input_value: 2,
            mark_micros: 0x100f_0e0d_0c0b_0a09,
        };
        let bytes = [
            66, 84, 75, 67, 1, 0, 3, 0, 1, 2, 3, 4, 5, 6, 7, 8, 1, 2, 2, 0, 9, 10, 11, 12, 13, 14,
            15, 16, 0, 0, 0, 0,
        ];
        assert_eq!(plot.serialize()?, bytes);
        assert_eq!(WireFrame::decode_message(&bytes)?, plot);
        Ok(())
    }
    #[test]
    fn greetings_and_shutdown_have_vectors_and_limits() -> Result<(), E> {
        for (value_type, plot) in [
            (1, WireFrame::GreetingHello([0xa5; 16])),
            (2, WireFrame::Ready([0xa5; 16])),
            (4, WireFrame::Close(u32::MAX)),
        ] {
            let mut bytes = [0; 32];
            bytes[..8].copy_from_slice(&[66, 84, 75, 67, 1, 0, value_type, 0]);
            if value_type == 4 {
                bytes[8..12].fill(255);
            } else {
                bytes[12..28].fill(0xa5);
            }
            assert_eq!(plot.serialize()?, bytes);
            assert_eq!(WireFrame::decode_message(&bytes)?, plot);
        }
        Ok(())
    }
    #[test]
    fn rejects_invalid_external_fields() -> Result<(), E> {
        let base = WireFrame::Key {
            sequence_chain: 1,
            device: 1,
            source_code: 1,
            input_value: 0,
            mark_micros: 0,
        }
        .serialize()?;
        for (item_index, input_value, error) in [
            (0, 0, E::Identifier),
            (4, 2, E::Version),
            (5, 1, E::Version),
            (6, 5, E::Kind),
            (7, 1, E::Kind),
            (8, 0, E::Series),
            (12, 0, E::Device),
            (18, 3, E::Amount),
            (19, 1, E::Reserved),
            (28, 1, E::Reserved),
            (29, 1, E::Reserved),
            (30, 1, E::Reserved),
            (31, 1, E::Reserved),
        ] {
            let mut bytes = base;
            bytes[item_index] = input_value;
            assert_eq!(WireFrame::decode_message(&bytes), Err(error));
        }
        for source_code in [0_u16, 768, 1024, u16::MAX] {
            let mut bytes = base;
            bytes[16..18].copy_from_slice(&source_code.to_le_bytes());
            assert_eq!(WireFrame::decode_message(&bytes), Err(E::Code));
        }
        for value_type in [1, 2] {
            let mut bytes = base;
            bytes[6] = value_type;
            assert_eq!(WireFrame::decode_message(&bytes), Err(E::Series));
        }
        let mut close_out = WireFrame::Close(1).serialize()?;
        for item_index in 12..28 {
            close_out[item_index] = 1;
            assert_eq!(WireFrame::decode_message(&close_out), Err(E::Reserved));
            close_out[item_index] = 0;
        }
        close_out[8] = 0;
        assert_eq!(WireFrame::decode_message(&close_out), Err(E::Series));
        Ok(())
    }
    #[test]
    fn sender_validates_and_accepts_endpoints() -> Result<(), E> {
        let base = [
            66, 84, 75, 67, 1, 0, 3, 0, 255, 255, 255, 255, 255, 255, 255, 255, 1, 0, 0, 0, 255,
            255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 0,
        ];
        for source_code in [1_u16, 767] {
            for input_value in [0, 1, 2] {
                let mut bytes = base;
                bytes[16..18].copy_from_slice(&source_code.to_le_bytes());
                bytes[18] = input_value;
                assert_eq!(WireFrame::decode_message(&bytes)?.serialize()?, bytes);
            }
        }
        assert_eq!(WireFrame::Close(0).serialize(), Err(E::Series));
        let invalidates = WireFrame::Key {
            sequence_chain: 1,
            device: 1,
            source_code: 768,
            input_value: 0,
            mark_micros: 0,
        };
        assert_eq!(invalidates.serialize(), Err(E::Code));
        Ok(())
    }
}
