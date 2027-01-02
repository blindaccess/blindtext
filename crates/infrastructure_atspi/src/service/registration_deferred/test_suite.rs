//! The deferred registration against a registry that the test scripts.

use super::{RecordDeferred, RecordInProgress, ResponseRecord, SessionBus, TaskRecord};
use crate::event_list::reader_events;
use crate::session::OptionsSession;
use crate::tests_common::fake_peer;
use infrastructure_dbus::{DirectoryPath, TypeUnique};
use std::os::unix::net::UnixListener;
use std::time::{Duration, Instant};

// A registry that refuses every subscription and lists one application. Gives what it was asked, in order.
fn refusing_registry(server: &UnixListener) -> Vec<[String; 2]> {
    let mut stream = fake_peer::accept(server);
    let mut asked = Vec::new();
    while let Some(call) = fake_peer::read_call(&mut stream) {
        let is_list = call.member == "GetChildren";
        asked.push([call.member, call.text]);
        if !is_list {
            fake_peer::answer(&mut stream, call.serial, None, |_| {});
            continue;
        }
        fake_peer::answer(&mut stream, call.serial, Some("a(so)"), |body| {
            let element = TypeUnique::new(b"(so)").unwrap();
            let listing = body.open_list(element).unwrap();
            body.open_structure().unwrap();
            body.write_string(":1.5").unwrap();
            let root = DirectoryPath::new(b"/org/a11y/atspi/accessible/root").unwrap();
            body.write_path(root).unwrap();
            body.close_structure();
            body.close_list(listing).unwrap();
        });
    }
    asked
}

#[test]
fn lists_applications_after_subscription_error() {
    let folder = tempfile::tempdir().unwrap();
    let socket_path = folder.path().join("registry.sock");
    let server = UnixListener::bind(&socket_path).unwrap();
    let registry = std::thread::spawn(move || refusing_registry(&server));
    let deadline = Duration::from_secs(2);
    let address = crate::tests_common::address::unix_path_address(&socket_path);
    let options = OptionsSession::straight();
    let mut session = SessionBus::open_with(&address, deadline, options, |_| {}).unwrap();
    let mut registration = RecordDeferred::new();
    registration.submit_request();
    registration.submit_request();

    let before = Instant::now();
    let upper_bound = before + deadline;
    let summary = loop {
        if let Some(summary) = registration.move_ahead(&mut session, deadline) {
            break summary;
        }
        assert!(session.wait_results(upper_bound).unwrap());
    };
    assert!(!summary.subscribed);
    let applications = summary.applications.unwrap();
    assert_eq!(applications.len(), 1);
    assert_eq!(applications[0].sender, ":1.5");
    assert!(registration.course.is_none());
    // the failed subscription is asked again, not before its time
    let due = registration.retry.due().unwrap();
    assert!(due >= before + Duration::from_secs(5));
    assert_eq!(
        registration
            .retry
            .take_due(due.checked_sub(Duration::from_millis(1)).unwrap()),
        None
    );
    assert_eq!(registration.retry.take_due(due), Some(0));
    session.shut().unwrap();
    let expected = [["RegisterEvent", reader_events()[0]], ["GetChildren", ""]];
    assert_eq!(registry.join().unwrap(), expected);
}

#[test]
fn removal_invalidates_pending_list_and_retries_once() {
    let deadline = Duration::from_secs(2);
    let mut registration = RecordDeferred::new();
    let mut course = RecordInProgress::new(TaskRecord::applications(false), deadline);
    course.delivered_message = true;
    registration.course = Some(course);
    for retry in [false, true] {
        registration.note_removal(":1.5");
        let task = registration.course.unwrap().task;
        let outcome =
            registration.finish_step(task, ResponseRecord::Applications(vec![]), deadline);
        if retry {
            assert!(outcome.unwrap().applications.is_none());
        } else {
            assert!(outcome.is_none());
            registration.course.as_mut().unwrap().delivered_message = true;
        }
    }
    assert!(registration.course.is_none());
}
