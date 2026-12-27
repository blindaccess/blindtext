#![cfg(test)]

use super::*;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct DirectoryTemporary {
    root: PathBuf,
    input_entry: PathBuf,
}

impl DirectoryTemporary {
    fn new_item() -> Self {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("blindtext-inotify-{}-{number}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let input_entry = root.join("input");
        fs::create_dir(&input_entry).unwrap();
        Self { root, input_entry }
    }
}

impl Drop for DirectoryTemporary {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn creation_removal_and_moves_invalidate_inventory_without_waiting() {
    let temporary = DirectoryTemporary::new_item();
    let mut observer = ObserverChangesInput::open_in(&temporary.input_entry).unwrap();
    assert_eq!(observer.read_from(), Ok(StateChangesInput::WithoutChanges));
    assert!(observer.check_validity_directory().unwrap());
    let node = temporary.input_entry.join("event10");
    fs::write(&node, b"sonda").unwrap();
    assert_eq!(observer.read_from(), Ok(StateChangesInput::Changes));
    let moved = temporary.input_entry.join("event11");
    fs::rename(&node, &moved).unwrap();
    assert_eq!(observer.read_from(), Ok(StateChangesInput::Changes));
    fs::remove_file(moved).unwrap();
    assert_eq!(observer.read_from(), Ok(StateChangesInput::Changes));
    assert_eq!(observer.read_from(), Ok(StateChangesInput::WithoutChanges));
}

#[test]
fn directory_replacement_is_detected_before_read_and_closed() {
    let temporary = DirectoryTemporary::new_item();
    let mut observer = ObserverChangesInput::open_in(&temporary.input_entry).unwrap();
    fs::rename(&temporary.input_entry, temporary.root.join("anterior")).unwrap();
    fs::create_dir(&temporary.input_entry).unwrap();
    assert!(!observer.check_validity_directory().unwrap());
    assert_eq!(observer.read_from(), Ok(StateChangesInput::Invalidated));
    assert!(observer.descriptor().is_none());
    assert!(observer.resources.is_none());
    assert!(!observer.check_validity_directory().unwrap());
    assert_eq!(observer.read_from(), Ok(StateChangesInput::Invalidated));
}

#[test]
fn watch_removal_invalidates_and_explicit_shutdown_is_idempotent() {
    let temporary = DirectoryTemporary::new_item();
    let mut observer = ObserverChangesInput::open_in(&temporary.input_entry).unwrap();
    let resources = observer.resources.as_ref().unwrap();
    inotify::remove_watch(&resources.notices, resources.monitoring).unwrap();
    assert_eq!(observer.read_from(), Ok(StateChangesInput::Invalidated));
    assert!(observer.descriptor().is_none());
    let mut other_item = ObserverChangesInput::open_in(&temporary.input_entry).unwrap();
    assert!(other_item.descriptor().is_some());
    other_item.shut();
    other_item.shut();
    assert!(other_item.resources.is_none());
    assert_eq!(other_item.read_from(), Ok(StateChangesInput::Invalidated));
}

#[test]
fn missing_directory_and_symlink_do_not_become_current() {
    let temporary = DirectoryTemporary::new_item();
    let observer = ObserverChangesInput::open_in(&temporary.input_entry).unwrap();
    fs::rename(&temporary.input_entry, temporary.root.join("anterior")).unwrap();
    assert_eq!(observer.check_validity_directory(), Err(Errno::NOENT));
    std::os::unix::fs::symlink("anterior", &temporary.input_entry).unwrap();
    assert!(observer.check_validity_directory().is_err());
    assert!(ObserverChangesInput::open_in(&temporary.input_entry).is_err());
}

fn registration(descriptor: i32, mask: u32, object_name: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&descriptor.to_ne_bytes());
    bytes.extend_from_slice(&mask.to_ne_bytes());
    bytes.extend_from_slice(&0_u32.to_ne_bytes());
    bytes.extend_from_slice(&u32::try_from(object_name.len()).unwrap().to_ne_bytes());
    bytes.extend_from_slice(object_name);
    bytes
}

#[test]
fn complete_batch_prioritizes_invalidity_and_overflow_over_changes() {
    let change_event = registration(3, inotify::ReadFlags::CREATE.bits(), b"a\0\0\0");
    let overflow_event = registration(-1, OVERFLOW, &[]);
    let invalid_value = registration(3, inotify::ReadFlags::UNMOUNT.bits(), &[]);
    for batch in [
        [change_event.clone(), overflow_event.clone()].concat(),
        [overflow_event.clone(), change_event.clone()].concat(),
    ] {
        assert_eq!(analyze(&batch, 3), Ok(StateChangesInput::Overflowed));
    }
    for batch in [
        [
            invalid_value.clone(),
            overflow_event.clone(),
            change_event.clone(),
        ]
        .concat(),
        [change_event, overflow_event, invalid_value].concat(),
    ] {
        assert_eq!(analyze(&batch, 3), Ok(StateChangesInput::Invalidated));
    }
}

#[test]
fn truncated_records_and_malformed_names_reject_entire_batch() {
    let complete_item = registration(3, inotify::ReadFlags::CREATE.bits(), b"a\0\0\0");
    for cutoff in 0..complete_item.len() {
        assert_eq!(
            analyze(&complete_item[..cutoff], 3),
            Err(ErrorChangesInput::Protocol)
        );
    }
    for object_name in [b"abcd".as_slice(), b"\0\0\0\0", b"a\0x\0", b"a\0"] {
        let bytes = registration(3, inotify::ReadFlags::CREATE.bits(), object_name);
        assert_eq!(analyze(&bytes, 3), Err(ErrorChangesInput::Protocol));
    }
    let mut batch = registration(-1, OVERFLOW, &[]);
    batch.extend_from_slice(&complete_item[..7]);
    assert_eq!(analyze(&batch, 3), Err(ErrorChangesInput::Protocol));
}

#[test]
fn inconsistent_ids_and_overflows_do_not_hide_losses() {
    for bytes in [
        registration(4, inotify::ReadFlags::DELETE.bits(), &[]),
        registration(3, 0, &[]),
        registration(3, OVERFLOW, &[]),
        registration(-1, OVERFLOW | inotify::ReadFlags::CREATE.bits(), &[]),
        registration(-1, OVERFLOW, b"a\0\0\0"),
    ] {
        assert_eq!(analyze(&bytes, 3), Err(ErrorChangesInput::Protocol));
    }
    let mut impossible = registration(3, inotify::ReadFlags::CREATE.bits(), &[]);
    impossible[12..16].copy_from_slice(&u32::MAX.to_ne_bytes());
    assert_eq!(analyze(&impossible, 3), Err(ErrorChangesInput::Protocol));
}
