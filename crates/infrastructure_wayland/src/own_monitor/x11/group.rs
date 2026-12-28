//! Follows the group of the layout, which other programs change without changing the layout.
//!
//! The few requests of the XKEYBOARD extension that it needs, with its messages of 32 bytes.

use std::io::{self, Read, Write};

use super::{MESSAGE, push_length, push_padded, read_reply};

const EXTENSION: &[u8] = b"XKEYBOARD";
/// The keyboard that all the applications share.
const CORE_KEYBOARD: [u8; 2] = 0x100_u16.to_le_bytes();
/// The number of the state notice, and its bit when it is asked for.
const STATE_NOTIFY: u8 = 2;
const STATE_BIT: u8 = 1 << STATE_NOTIFY;
/// Of the state, only the group: each modifier would bring a message otherwise.
const GROUP_DETAIL: u8 = 1 << 4;

/// How the server tells each change, and the group that it had at the beginning.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct GroupEvents {
    event: u8,
    pub(super) first: u32,
}

impl GroupEvents {
    /// The group that a message tells, if it is about the state of the keyboard.
    pub(super) fn read(&self, message: &[u8; MESSAGE]) -> Option<u32> {
        let is_state = message[0] & 0x7F == self.event && message[1] == STATE_NOTIFY;
        is_state.then(|| u32::from(message[13]))
    }
}

/// Asks for the group and its changes; a server without the extension has only one.
pub(super) fn subscribe(stream: &mut (impl Read + Write)) -> io::Result<Option<GroupEvents>> {
    // QueryExtension
    let mut question = vec![98, 0, 5, 0];
    push_length(&mut question, EXTENSION.len());
    question.extend_from_slice(&[0, 0]);
    push_padded(&mut question, EXTENSION);
    stream.write_all(&question)?;
    let Some(extension) = read_reply(stream)?.filter(|reply| reply[8] == 1) else {
        return Ok(None);
    };
    let (major, event) = (extension[9], extension[10]);
    // UseExtension, with the version 1.0
    stream.write_all(&[major, 0, 2, 0, 1, 0, 0, 0])?;
    if read_reply(stream)?.is_none_or(|reply| reply[1] == 0) {
        return Ok(None);
    }
    // SelectEvents, with one detail of the state, and then GetState
    let [low, high] = CORE_KEYBOARD;
    let mut select = vec![major, 1, 5, 0, low, high, STATE_BIT, 0];
    select.resize(16, 0);
    select.extend_from_slice(&[GROUP_DETAIL, 0, GROUP_DETAIL, 0]);
    stream.write_all(&select)?;
    stream.write_all(&[major, 4, 2, 0, low, high, 0, 0])?;
    let state = read_reply(stream)?;
    Ok(state.map(|state| GroupEvents {
        event,
        first: u32::from(state[12]),
    }))
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixStream;
    use std::thread;

    use super::*;

    // The server is in its second group at the beginning, and then somebody chooses the first one.
    #[test]
    fn the_group_is_known_from_the_beginning() {
        let (mut client, mut server) = UnixStream::pair().unwrap();
        let answers = thread::spawn(move || {
            let mut questions = [0; 20 + 8 + 20 + 8];
            server.read_exact(&mut questions[..20]).unwrap();
            let mut extension = [0; MESSAGE];
            (extension[0], extension[8], extension[9], extension[10]) = (1, 1, 135, 85);
            server.write_all(&extension).unwrap();
            server.read_exact(&mut questions[20..28]).unwrap();
            let mut supported = [0; MESSAGE];
            (supported[0], supported[1]) = (1, 1);
            server.write_all(&supported).unwrap();
            server.read_exact(&mut questions[28..]).unwrap();
            let mut state = [0; MESSAGE];
            (state[0], state[12]) = (1, 1);
            server.write_all(&state).unwrap();
            questions
        });
        let groups = subscribe(&mut client).unwrap().unwrap();
        assert_eq!(groups.first, 1);
        let questions = answers.join().unwrap();
        // each request tells its own length in words
        for (start, words) in [(0, 5), (20, 2), (28, 5), (48, 2)] {
            assert_eq!(questions[start + 2], words);
        }
        let mut notice = [0; MESSAGE];
        (notice[0], notice[1], notice[13]) = (85, STATE_NOTIFY, 0);
        assert_eq!(groups.read(&notice), Some(0));
        notice[1] = 1;
        assert_eq!(groups.read(&notice), None);
    }
}
