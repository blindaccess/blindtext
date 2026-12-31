//! Reads a `.zip` that is whole in memory: its list of files, and each one stored or deflated.

use std::io;

use miniz_oxide::inflate::decompress_to_vec_with_limit;

const LIST_ENTRY: &[u8] = b"PK\x01\x02";
const LIST_END: &[u8] = b"PK\x05\x06";
const FILE_ENTRY: &[u8] = b"PK\x03\x04";
/// The fixed part of each record.
const LIST_ENTRY_BYTES: usize = 46;
const LIST_END_BYTES: usize = 22;
const FILE_ENTRY_BYTES: usize = 30;
/// The comment at the end of the file, at its longest.
const LONGEST_COMMENT: usize = u16::MAX as usize;
const ENCRYPTED: u16 = 1;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;

/// Any `.zip` that cannot be used whole.
pub(super) fn damaged() -> io::Error {
    io::Error::from(io::ErrorKind::InvalidData)
}

/// Goes over the list of files that is at the end of the `.zip`.
pub(super) struct ZipReader<'zip> {
    zip: &'zip [u8],
    list: &'zip [u8],
    left: u16,
}

pub(super) struct Entry<'zip> {
    zip: &'zip [u8],
    name: &'zip [u8],
    flags: u16,
    method: u16,
    checksum: u32,
    packed: usize,
    size: usize,
    place: usize,
}

impl<'zip> ZipReader<'zip> {
    /// Finds the list from its end, which comes after everything else. Both say its size.
    pub(super) fn new(zip: &'zip [u8]) -> io::Result<Self> {
        let first = zip.len().saturating_sub(LIST_END_BYTES + LONGEST_COMMENT);
        let mut places = zip[first..].windows(LIST_END.len());
        // a comment may have the same letters, even a whole end, but not of the list before it
        loop {
            let place = places.rposition(|bytes| bytes == LIST_END);
            let (packed, end) = zip.split_at(first + place.ok_or_else(damaged)?);
            if let Some((list, left)) = list_of(packed, end) {
                return Ok(Self { zip, list, left });
            }
        }
    }

    // Read one record of the list and go to the next one.
    fn read(&mut self) -> io::Result<Entry<'zip>> {
        let (fixed, rest) = self
            .list
            .split_at_checked(LIST_ENTRY_BYTES)
            .ok_or_else(damaged)?;
        if !fixed.starts_with(LIST_ENTRY) {
            return Err(damaged());
        }
        let others = usize::from(short(fixed, 30)?) + usize::from(short(fixed, 32)?);
        let name_length = usize::from(short(fixed, 28)?);
        let (name, rest) = rest.split_at_checked(name_length).ok_or_else(damaged)?;
        self.list = rest.get(others..).ok_or_else(damaged)?;
        Entry::read(self.zip, name, fixed)
    }
}

impl<'zip> Iterator for ZipReader<'zip> {
    type Item = io::Result<Entry<'zip>>;

    fn next(&mut self) -> Option<Self::Item> {
        let Some(left) = self.left.checked_sub(1) else {
            // files that the count does not have would be missed
            let uncounted = !std::mem::take(&mut self.list).is_empty();
            return uncounted.then(|| Err(damaged()));
        };
        self.left = left;
        let entry = self.read();
        if entry.is_err() {
            (self.left, self.list) = (0, &[]);
        }
        Some(entry)
    }
}

impl<'zip> Entry<'zip> {
    fn read(zip: &'zip [u8], name: &'zip [u8], fixed: &[u8]) -> io::Result<Self> {
        Ok(Self {
            zip,
            name,
            flags: short(fixed, 8)?,
            method: short(fixed, 10)?,
            checksum: u32::from_le_bytes(array(fixed, 16)?),
            packed: long(fixed, 20)?,
            size: long(fixed, 24)?,
            place: long(fixed, 42)?,
        })
    }

    pub(super) fn name(&self) -> io::Result<&str> {
        std::str::from_utf8(self.name).map_err(|_| damaged())
    }

    pub(super) fn is_folder(&self) -> bool {
        self.name.ends_with(b"/")
    }

    pub(super) const fn size(&self) -> u64 {
        self.size as u64
    }

    /// The file as it was before packing it, only if it is the same.
    pub(super) fn contents(&self) -> io::Result<Vec<u8>> {
        let packed = self.packed()?;
        let contents = match self.method {
            STORED => packed.to_vec(),
            DEFLATED => decompress_to_vec_with_limit(packed, self.size).map_err(|_| damaged())?,
            _ => return Err(damaged()),
        };
        if contents.len() != self.size || checksum(&contents) != self.checksum {
            return Err(damaged());
        }
        Ok(contents)
    }

    // The bytes of the file as the zip has them, after its own record.
    fn packed(&self) -> io::Result<&'zip [u8]> {
        let record = self.zip.get(self.place..).ok_or_else(damaged)?;
        if self.flags & ENCRYPTED != 0 || !record.starts_with(FILE_ENTRY) {
            return Err(damaged());
        }
        let skipped = usize::from(short(record, 26)?) + usize::from(short(record, 28)?);
        record
            .get(FILE_ENTRY_BYTES + skipped..)
            .and_then(|bytes| bytes.get(..self.packed))
            .ok_or_else(damaged)
    }
}

// The list that an end says, and how many files it has. Between both there could be files that neither
// of them counts.
fn list_of<'zip>(packed: &'zip [u8], end: &[u8]) -> Option<(&'zip [u8], u16)> {
    let (start, size) = (long(end, 16).ok()?, long(end, 12).ok()?);
    let left = short(end, 10).ok()?;
    let list = packed.get(start..).filter(|list| list.len() == size)?;
    let is_whole = ends_there(end) && short(end, 8).ok()? == left;
    is_whole.then_some((list, left))
}

// Whether the end of the list, with its comment, is the end of the file.
fn ends_there(end: &[u8]) -> bool {
    short(end, 20).is_ok_and(|comment| end.len() == LIST_END_BYTES + usize::from(comment))
}

fn array<const LENGTH: usize>(record: &[u8], place: usize) -> io::Result<[u8; LENGTH]> {
    record
        .get(place..)
        .and_then(|bytes| bytes.first_chunk())
        .copied()
        .ok_or_else(damaged)
}

fn short(record: &[u8], place: usize) -> io::Result<u16> {
    array(record, place).map(u16::from_le_bytes)
}

fn long(record: &[u8], place: usize) -> io::Result<usize> {
    let number = u32::from_le_bytes(array(record, place)?);
    usize::try_from(number).map_err(|_| damaged())
}

/// The remainder of each byte in the CRC-32 of the format.
const REMAINDERS: [u32; 256] = remainders();

const fn remainders() -> [u32; 256] {
    let mut table = [0; 256];
    let mut byte = 0_u8;
    loop {
        let mut remainder = u32::from_le_bytes([byte, 0, 0, 0]);
        let mut bit = 0;
        while bit < 8 {
            let odd = remainder & 1 != 0;
            remainder >>= 1;
            if odd {
                remainder ^= 0xedb8_8320;
            }
            bit += 1;
        }
        table[byte as usize] = remainder;
        if byte == u8::MAX {
            return table;
        }
        byte += 1;
    }
}

pub(in crate::voice_folder) fn checksum(bytes: &[u8]) -> u32 {
    let crc = bytes.iter().fold(u32::MAX, |crc, byte| {
        REMAINDERS[usize::from(crc.to_le_bytes()[0] ^ byte)] ^ (crc >> 8)
    });
    !crc
}

#[cfg(test)]
mod test_suite {
    use super::checksum;

    // The check value of the CRC-32 that everybody publishes.
    #[test]
    fn the_checksum_is_the_one_of_the_format() {
        assert_eq!(checksum(b"123456789"), 0xcbf4_3926);
        assert_eq!(checksum(b""), 0);
    }
}
