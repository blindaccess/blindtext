#![allow(clippy::unwrap_used)]

use super::*;
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Far more than a busy computer needs to refuse a pipe.
const OPENING_LIMIT: std::time::Duration = std::time::Duration::from_secs(20);

struct Temporary(PathBuf);

impl Temporary {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let sequence_chain = NEXT.fetch_add(1, Ordering::Relaxed);
        let object_name = format!(
            "blindtext-mapeo-ort-{}-{sequence_chain}",
            std::process::id()
        );
        let folder = std::env::temp_dir().join(object_name);
        fs::DirBuilder::new().mode(0o700).create(&folder).unwrap();
        Self(folder)
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn borrowed_data_survives_truncation_and_deletion_of_original() {
    let temporary = Temporary::new();
    let file_path = temporary.0.join("pesos.ort");
    let initial_items = b"pesos originales del modelo";
    fs::write(&file_path, initial_items).unwrap();
    let model = ModelOrtMapped::from_file(&file_path, PolicyMemoryOrt::Normal).unwrap();
    let first_element = model.bytes();
    let second_item = model.bytes();
    assert_eq!(first_element.as_ptr(), second_item.as_ptr());
    fs::write(&file_path, b"x").unwrap();
    fs::remove_file(&file_path).unwrap();
    assert_eq!(first_element, initial_items);
    assert_eq!(&second_item[6..16], b"originales");
}

#[test]
fn requires_regular_file_with_data() {
    let temporary = Temporary::new();
    let file_path = temporary.0.join("vacio.ort");
    fs::write(&file_path, []).unwrap();
    assert!(matches!(
        ModelOrtMapped::from_file(&file_path, PolicyMemoryOrt::Normal),
        Err(ErrorMappingOrt::LengthInvalidates)
    ));
    assert!(matches!(
        ModelOrtMapped::from_file(&temporary.0, PolicyMemoryOrt::Normal),
        Err(ErrorMappingOrt::FileNoRegular)
    ));
}

#[test]
fn rejects_fifo_without_writer() {
    let temporary = Temporary::new();
    let fifo = temporary.0.join("entrada");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    // an opening that waits for a writer would never come back, so it goes apart
    let (sender, opened) = std::sync::mpsc::channel();
    let path = fifo.clone();
    let opening = std::thread::spawn(move || {
        let outcome = ModelOrtMapped::from_file(&path, PolicyMemoryOrt::Normal);
        let _ = sender.send(matches!(outcome, Err(ErrorMappingOrt::FileNoRegular)));
    });
    // without an answer nobody waits for that thread, which ends with the tests
    assert_eq!(opened.recv_timeout(OPENING_LIMIT), Ok(true));
    opening.join().unwrap();
}

#[test]
fn length_fits_in_rust_slice() {
    let greatest = isize::MAX as usize;
    assert_eq!(length_validates(greatest as u64).unwrap(), greatest);
    assert!(matches!(
        length_validates(greatest as u64 + 1),
        Err(ErrorMappingOrt::LengthInvalidates)
    ));
}

#[test]
fn incomplete_read_propagates_eof() {
    let temporary = Temporary::new();
    let file_path = temporary.0.join("corto.ort");
    fs::write(&file_path, b"un byte menos").unwrap();
    let mut file_item = fs::File::open(file_path).unwrap();
    let mut region = Region::book(14).unwrap();
    assert!(
        matches!(region.read_from(&mut file_item), Err(ErrorMappingOrt::FileRecord(e)) if e.kind() == io::ErrorKind::UnexpectedEof)
    );
}

#[test]
#[cfg(not(target_os = "linux"))]
fn only_linux_accepts_special_policies() {
    let temporary = Temporary::new();
    let file_path = temporary.0.join("pesos.ort");
    fs::write(&file_path, b"modelo").unwrap();
    for policy in [
        PolicyMemoryOrt::Blocked,
        PolicyMemoryOrt::PagesLarge,
        PolicyMemoryOrt::PagesLargeBlocked,
    ] {
        assert!(matches!(
            ModelOrtMapped::from_file(&file_path, policy),
            Err(ErrorMappingOrt::PolicyNoAvailable)
        ));
    }
}

#[cfg(target_os = "linux")]
fn flags_of_mapping(project_data: &[u8]) -> String {
    let startup_state = project_data.as_ptr().addr();
    let end_point = startup_state.checked_add(project_data.len()).unwrap();
    let smaps = fs::read_to_string("/proc/self/smaps").unwrap();
    let mut selected = false;
    for text_line in smaps.lines() {
        let mut data_fields = text_line.split_ascii_whitespace();
        let first_element = data_fields.next().unwrap();
        if let Some((from, until)) = first_element.split_once('-') {
            let from = usize::from_str_radix(from, 16).unwrap();
            let until = usize::from_str_radix(until, 16).unwrap();
            selected = from <= startup_state && end_point <= until;
            if selected {
                assert_eq!(data_fields.next(), Some("r--p"));
            }
        } else if selected && first_element == "VmFlags:" {
            return text_line.to_owned();
        }
    }
    panic!("falta la VMA que abarca el modelo");
}

#[test]
#[cfg(target_os = "linux")]
fn kernel_reflects_requested_advice_and_lock() {
    use PolicyMemoryOrt::{Blocked, Normal, PagesLarge, PagesLargeBlocked};
    let temporary = Temporary::new();
    let file_path = temporary.0.join("pesos.ort");
    fs::write(&file_path, b"pesos de prueba").unwrap();
    let measured = [
        (Normal, false, false),
        (PagesLarge, true, false),
        (Blocked, false, true),
        (PagesLargeBlocked, true, true),
    ]
    .map(|(policy, vast, blocked)| {
        let from_file = ModelOrtMapped::from_file(&file_path, policy);
        let measured = check_policy_linux(from_file, policy, vast, blocked);
        // the first one is gone by now, because a user may lock very little memory at a time
        let in_memory = ModelOrtMapped::from_bytes(b"pesos de prueba", policy);
        // a model made in memory has the same policy as one of a file
        assert_eq!(
            check_policy_linux(in_memory, policy, vast, blocked),
            measured
        );
        measured
    });
    assert!(measured[0]);
    // the one that the reader offers has to be measured; a kernel may lack huge pages
    assert!(
        measured[2],
        "this system does not let a process lock its memory"
    );
}

// Compare the flags of the kernel, and tell whether it accepted the policy.
#[cfg(target_os = "linux")]
fn check_policy_linux(
    opened: Result<ModelOrtMapped, ErrorMappingOrt>,
    policy: PolicyMemoryOrt,
    vast: bool,
    blocked_item: bool,
) -> bool {
    let model = match opened {
        Ok(model) => model,
        // If the kernel lacks THP or the process cannot pin memory, the contract is to fail with
        // the corresponding cause and not return a degraded mapping.
        Err(ErrorMappingOrt::PagesLarge(error))
            if vast && error.raw_os_error() == Some(libc::EINVAL) =>
        {
            return false;
        }
        Err(ErrorMappingOrt::Lock(error))
            if blocked_item
                && matches!(
                    error.raw_os_error(),
                    Some(libc::EPERM | libc::ENOMEM | libc::EAGAIN)
                ) =>
        {
            return false;
        }
        Err(error) => panic!("error inesperado para {policy:?}: {error}"),
    };
    let flags = flags_of_mapping(model.bytes());
    assert_eq!(flags.split_ascii_whitespace().any(|s| s == "hg"), vast);
    assert_eq!(
        flags.split_ascii_whitespace().any(|s| s == "lo"),
        blocked_item
    );
    true
}

std::thread_local! {
    /// The regions that this thread has asked for.
    pub(super) static BOOKED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

#[test]
fn enforces_limit_before_reserving() {
    let temporary = Temporary::new();
    let file_path = temporary.0.join("audio");
    fs::write(&file_path, b"1234").unwrap();
    assert!(matches!(
        ModelOrtMapped::from_file_with_limit(&file_path, PolicyMemoryOrt::Normal, 3),
        Err(ErrorMappingOrt::LengthInvalidates)
    ));
    assert_eq!(BOOKED.get(), 0);
    assert_eq!(
        ModelOrtMapped::from_file_with_limit(&file_path, PolicyMemoryOrt::Normal, 4)
            .unwrap()
            .bytes(),
        b"1234"
    );
    assert_eq!(BOOKED.get(), 1);
}

#[test]
fn a_model_in_memory_keeps_its_bytes() {
    let model = ModelOrtMapped::from_bytes(b"pesos", PolicyMemoryOrt::Normal).unwrap();
    assert_eq!(model.bytes(), b"pesos");
    let empty = ModelOrtMapped::from_bytes(&[], PolicyMemoryOrt::Normal);
    assert!(matches!(empty, Err(ErrorMappingOrt::LengthInvalidates)));
    #[cfg(not(target_os = "linux"))]
    assert!(matches!(
        ModelOrtMapped::from_bytes(b"pesos", PolicyMemoryOrt::Blocked),
        Err(ErrorMappingOrt::PolicyNoAvailable)
    ));
}
