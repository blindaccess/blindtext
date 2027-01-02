//! The local time offset read from `/etc/localtime`, in `TZif` format (f20.029).

use std::io;
use std::path::Path;

mod summer_rule;

/// Maximum accepted size of the zone file.
const MAXIMUM_ZONE: u64 = 1 << 16;
const HEADER: usize = 44;
/// The offsets that the format allows, in seconds: a bit more than a day to each side.
const OFFSETS: std::ops::RangeInclusive<i32> = -89_999..=93_599;

/// The counts from a `TZif` header.
struct Counts {
    utc_flags: usize,
    standard_flags: usize,
    leaps: usize,
    transitions: usize,
    types: usize,
    characters: usize,
}

impl Counts {
    /// Reads a header, which starts with the name of the format and one of its versions.
    fn read(header: &[u8]) -> Option<Self> {
        if header.get(..4)? != b"TZif" || !matches!(header.get(4)?, 0 | b'2'..=b'9') {
            return None;
        }
        let count = |index: usize| -> Option<usize> {
            let start = 20 + index * 4;
            let bytes: [u8; 4] = header.get(start..start + 4)?.try_into().ok()?;
            usize::try_from(u32::from_be_bytes(bytes)).ok()
        };
        Some(Self {
            utc_flags: count(0)?,
            standard_flags: count(1)?,
            leaps: count(2)?,
            transitions: count(3)?,
            types: count(4)?,
            characters: count(5)?,
        })
    }

    /// The length of the data block with instants of the given width.
    const fn block(&self, width: usize) -> usize {
        self.transitions * (width + 1)
            + self.types * 6
            + self.characters
            + self.leaps * (width + 4)
            + self.standard_flags
            + self.utc_flags
    }
}

/// Local offset in seconds for the given instant; without a zone file it is UTC.
/// # Errors
/// Propagates the read errors other than the file's absence.
pub fn local_offset(now: i64) -> io::Result<i32> {
    local_offset_in(Path::new("/etc/localtime"), now)
}

/// Variant with an injectable path for tests.
/// # Errors
/// Propagates read errors except absence, and rejects invalid files.
pub fn local_offset_in(file_path: &Path, now: i64) -> io::Result<i32> {
    let bytes = match ffi_linux::read_regular(file_path, MAXIMUM_ZONE) {
        Ok(bytes) => bytes,
        // a link that leads nowhere is a zone that cannot be read, and not a missing one
        Err(error)
            if error.kind() == io::ErrorKind::NotFound
                && std::fs::symlink_metadata(file_path).is_err() =>
        {
            return Ok(0);
        }
        Err(error) => return Err(error),
    };
    offset_of(&bytes, now)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "zona.invalida"))
}

/// Looks for the offset in the 64-bit block if there is one, or in the 32-bit one.
fn offset_of(bytes: &[u8], now: i64) -> Option<i32> {
    let first = Counts::read(bytes.get(..HEADER)?)?;
    if *bytes.get(4)? == 0 {
        return offset_in_block(bytes.get(HEADER..)?, &first, 4, now);
    }
    let (data, second, footer) = wide_block(bytes, &first)?;
    let offset = offset_in_block(data, &second, 8, now)?;
    let beyond = last_transition(data, &second, 8).is_none_or(|last| now >= last);
    Some(
        beyond
            .then(|| footer_offset(footer, now))
            .flatten()
            .filter(|offset| OFFSETS.contains(offset))
            .unwrap_or(offset),
    )
}

/// The 64-bit block from version 2 onward, with its counts and the footer.
fn wide_block<'a>(bytes: &'a [u8], first: &Counts) -> Option<(&'a [u8], Counts, &'a [u8])> {
    let second_start = HEADER + first.block(4);
    let header = bytes.get(second_start..second_start + HEADER)?;
    // both headers are of one version
    let second = Counts::read(header).filter(|_| header.get(4) == bytes.get(4))?;
    let data = bytes.get(second_start + HEADER..)?;
    let footer = data.get(second.block(8)..).unwrap_or_default();
    Some((data, second, footer))
}

/// The instant of the block's last transition.
fn last_transition(data: &[u8], counts: &Counts, width: usize) -> Option<i64> {
    let index = counts.transitions.checked_sub(1)?;
    instant_at(data, index, width)
}

fn instant_at(data: &[u8], index: usize, width: usize) -> Option<i64> {
    let bytes = data.get(index * width..(index + 1) * width)?;
    match width {
        4 => Some(i64::from(i32::from_be_bytes(bytes.try_into().ok()?))),
        _ => Some(i64::from_be_bytes(bytes.try_into().ok()?)),
    }
}

/// The offset of the current type at the instant: that of the last earlier transition.
fn offset_in_block(data: &[u8], counts: &Counts, width: usize, now: i64) -> Option<i32> {
    let passed = (0..counts.transitions)
        .take_while(|&index| instant_at(data, index, width).is_some_and(|when| when <= now))
        .count();
    let type_index = match passed.checked_sub(1) {
        Some(last) => usize::from(*data.get(counts.transitions * width + last)?),
        None => 0,
    };
    // Outside the table of types, or in a block that is not whole, any bytes look like an offset.
    if type_index >= counts.types || data.len() < counts.block(width) {
        return None;
    }
    let start = counts.transitions * (width + 1) + type_index * 6;
    let bytes: [u8; 4] = data.get(start..start + 4)?.try_into().ok()?;
    Some(i32::from_be_bytes(bytes)).filter(|offset| OFFSETS.contains(offset))
}

/// The offset of the POSIX footer, which is fixed, such as `<-03>3`, or has a rule for summer.
fn footer_offset(footer: &[u8], now: i64) -> Option<i32> {
    let rule = std::str::from_utf8(footer).ok()?.trim();
    if rule.contains(',') {
        return summer_rule::offset_at(rule, now);
    }
    // In POSIX the sign goes the other way: `3` is three hours west.
    posix_seconds(after_name(rule)?).map(|seconds| -seconds)
}

/// What comes after the name of a time, which has three characters at least. A damaged rule without a
/// name could be taken for another offset.
fn after_name(rule: &str) -> Option<&str> {
    let (name, rest) = if let Some(quoted) = rule.strip_prefix('<') {
        quoted.split_once('>')?
    } else {
        let end = rule.find(|character: char| !character.is_ascii_alphabetic());
        rule.split_at(end.unwrap_or(rule.len()))
    };
    (name.len() >= 3).then_some(rest)
}

/// Seconds of an offset `[+-]hh[:mm[:ss]]`.
fn posix_seconds(offset: &str) -> Option<i32> {
    let (sign, digits) = match offset.as_bytes().first()? {
        b'-' => (-1, &offset[1..]),
        b'+' => (1, &offset[1..]),
        _ => (1, offset),
    };
    let mut parts = digits.split(':');
    let mut total = 0_i32;
    // The longest valid offset is 167 hours, and minutes and seconds end at 59.
    for (unit, most) in [(3600, 167), (60, 59), (1, 59)] {
        let Some(part) = parts.next() else { break };
        if !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let value = part.parse::<u8>().ok().filter(|value| *value <= most)?;
        total += i32::from(value) * unit;
    }
    parts.next().is_none().then_some(sign * total)
}

#[cfg(test)]
#[path = "local_zone/test_suite.rs"]
mod test_suite;
