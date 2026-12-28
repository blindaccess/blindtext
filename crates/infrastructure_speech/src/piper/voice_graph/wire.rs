//! The little of the protobuf format that a voice file needs: its fields, read and written as bytes.

/// A field of a message, with the bytes that it takes in the file.
#[derive(Clone, Copy)]
pub(super) struct Field<'file> {
    pub number: u64,
    pub value: Value<'file>,
    /// The key and the value, to copy the field as it is.
    pub whole: &'file [u8],
}

/// The content of a field. The numbers of fixed width are not used here.
#[derive(Clone, Copy)]
pub(super) enum Value<'file> {
    Number(u64),
    Bytes(&'file [u8]),
    Fixed,
}

/// Goes over the fields of a message. A damaged message gives `None` once and ends.
pub(super) struct Fields<'file> {
    rest: &'file [u8],
}

impl<'file> Fields<'file> {
    pub(super) const fn new(message: &'file [u8]) -> Self {
        Self { rest: message }
    }

    // Read the next field and advance over it.
    fn read(&mut self) -> Option<Field<'file>> {
        let start = self.rest;
        let key = self.number()?;
        let value = self.value(key & 7)?;
        let whole = start.get(..start.len() - self.rest.len())?;
        Some(Field {
            number: key >> 3,
            value,
            whole,
        })
    }

    // Read the content of a field of this kind.
    fn value(&mut self, kind: u64) -> Option<Value<'file>> {
        match kind {
            0 => self.number().map(Value::Number),
            1 => self.take(8).map(|_| Value::Fixed),
            2 => {
                let length = usize::try_from(self.number()?).ok()?;
                self.take(length).map(Value::Bytes)
            }
            5 => self.take(4).map(|_| Value::Fixed),
            _ => None,
        }
    }

    // Read a number of variable width.
    fn number(&mut self) -> Option<u64> {
        let mut number = 0_u64;
        for shift in (0..64).step_by(7) {
            let byte = *self.take(1)?.first()?;
            // the last byte has room for one bit only
            if shift == 63 && byte > 1 {
                return None;
            }
            number |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Some(number);
            }
        }
        None
    }

    fn take(&mut self, length: usize) -> Option<&'file [u8]> {
        let (taken, rest) = self.rest.split_at_checked(length)?;
        self.rest = rest;
        Some(taken)
    }
}

impl<'file> Iterator for Fields<'file> {
    type Item = Option<Field<'file>>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.rest.is_empty() {
            return None;
        }
        let field = self.read();
        if field.is_none() {
            self.rest = &[];
        }
        Some(field)
    }
}

/// Writes a number of variable width.
fn put_number(output: &mut Vec<u8>, mut number: u64) {
    while number >= 0x80 {
        output.push(number.to_le_bytes()[0] | 0x80);
        number >>= 7;
    }
    output.push(number.to_le_bytes()[0]);
}

/// Writes a field that holds a number.
pub(super) fn put_integer(output: &mut Vec<u8>, field: u64, number: u64) {
    put_number(output, field << 3);
    put_number(output, number);
}

/// Writes a field that holds a text or another message.
pub(super) fn put_bytes(output: &mut Vec<u8>, field: u64, bytes: &[u8]) {
    put_length(output, field, bytes.len());
    output.extend_from_slice(bytes);
}

/// Writes the beginning of a field of this length, whose bytes come next.
pub(super) fn put_length(output: &mut Vec<u8>, field: u64, length: usize) {
    put_number(output, field << 3 | 2);
    put_number(output, length as u64);
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::{Fields, Value, put_bytes, put_integer};

    // What is written is read back, and each field knows its own bytes.
    #[test]
    fn fields_come_back_as_written() {
        let mut message = Vec::new();
        put_integer(&mut message, 1, 300);
        put_bytes(&mut message, 7, &[5; 200]);
        let fields: Vec<_> = Fields::new(&message).map(Option::unwrap).collect();
        assert!(matches!(fields[0].value, Value::Number(300)));
        assert!(matches!(fields[1].value, Value::Bytes(bytes) if bytes == [5; 200]));
        assert_eq!([fields[0].number, fields[1].number], [1, 7]);
        assert_eq!([fields[0].whole, fields[1].whole].concat(), message);
    }

    // The largest number is read, and one more is damage and not a small number.
    #[test]
    fn a_number_over_64_bits_is_damage() {
        let number = |last| {
            let mut bytes = vec![0xff; 9];
            bytes.push(last);
            bytes
        };
        let message = [vec![0x08], number(1)].concat();
        let first = Fields::new(&message).next().flatten().unwrap();
        assert!(matches!(first.value, Value::Number(u64::MAX)));
        let mut over = vec![0x80; 9];
        over.push(2);
        for key in [0x08, 0x0a] {
            let message = [vec![key], over.clone()].concat();
            let read: Vec<_> = Fields::new(&message).collect();
            assert!(read.len() == 1 && read[0].is_none(), "{key}");
        }
    }

    // A message cut anywhere inside a field ends in one failure, without a panic.
    #[test]
    fn a_damaged_message_fails_once() {
        let mut message = Vec::new();
        put_bytes(&mut message, 7, &[5; 200]);
        for length in 1..message.len() {
            let read: Vec<_> = Fields::new(&message[..length]).collect();
            assert!(read.len() == 1 && read[0].is_none(), "{length}");
        }
        for damaged in [[0xff; 11].as_slice(), &[0x0b], &[0x0a, 0xff, 0xff, 0x7f]] {
            assert!(Fields::new(damaged).any(|field| field.is_none()));
        }
    }
}
