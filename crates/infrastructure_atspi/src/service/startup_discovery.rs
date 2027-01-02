//! The applications that are already open when the reader starts.
//!
//! Each one that answers is taken whole. One that hangs would hold the reader for its deadline, so all
//! of them are asked at once, and the silent ones come in later, while the reader already works.

use std::time::{Duration, Instant};

use infrastructure_dbus::EndRequest;

use crate::access_path::{AccessibleObject, list_applications};
use crate::session::SessionBus;

use super::deferred_registration::StepAddition;
use super::{ErrorAtspi, ServiceMirror};

/// The time for all the applications that answered, in times the patience of the first question.
const TURNS_TO_TAKE: u32 = 3;

impl ServiceMirror {
    /// Takes the applications of the desktop. The ones that do not answer in this time are left for
    /// the following rounds.
    ///
    /// # Errors
    /// The applications could not be listed.
    pub fn discover_within(&mut self, patience: Duration) -> Result<(), ErrorAtspi> {
        let applications = list_applications(&mut self.bus)?;
        self.welcome(&applications, patience);
        Ok(())
    }

    /// Takes these applications, first the ones that answer.
    pub fn welcome(&mut self, applications: &[AccessibleObject], patience: Duration) {
        let answered = who_answers(&mut self.bus, applications, patience);
        let limit = Instant::now() + patience * TURNS_TO_TAKE;
        self.take_in(applications, &answered, limit);
    }

    // Take whole the applications that answered, until the time for all of them is over. One that answers and
    // then hangs, and the ones that come after the limit, are asked again while the reader already works.
    fn take_in(&mut self, applications: &[AccessibleObject], answered: &[bool], limit: Instant) {
        self.bus.set_limit(Some(limit));
        for (application, _) in applications.iter().zip(answered).filter(|(_, it)| **it) {
            let bus = application.sender.as_str();
            if Instant::now() < limit {
                self.incorporate(application);
            }
            if Instant::now() >= limit || self.omitted_item(bus) {
                self.withdraw_application(bus);
                self.detect_application(bus, false);
            }
        }
        self.bus.set_limit(None);
        for (application, _) in applications.iter().zip(answered).filter(|(_, it)| !**it) {
            self.detect_application(&application.sender, false);
        }
    }

    /// A signal from an application the mirror does not know, or its `Ready`: it is added, unless
    /// it has already failed before.
    pub(super) fn detect_application(&mut self, bus: &str, cache_list: bool) {
        if cache_list {
            // With the cache ready, it is tried again even if it failed before.
            self.without_cache.retain(|b| b != bus);
        }
        if self.without_cache.iter().any(|b| b == bus) {
            return;
        }
        if self.mirror.application_layer(bus).is_some() {
            if cache_list && !self.deferred_registration.incorporating(bus) {
                self.schedule_reload_cache(bus);
            }
        } else if self.mirror.register_application(bus).is_ok() {
            self.deferred_registration.schedule(bus);
        }
    }
}

// Ask every application the same at once. An error is an answer too.
fn who_answers(
    bus: &mut SessionBus,
    applications: &[AccessibleObject],
    patience: Duration,
) -> Vec<bool> {
    let questions: Vec<_> = applications
        .iter()
        .map(|application| StepAddition::Toolkit.request(&application.sender))
        .collect();
    let mut answered = vec![false; applications.len()];
    // without the connection nobody has answered, and the loop is who mends it
    let _ = bus.call_batch(&questions, patience, |index, end, _| {
        if let Some(answer) = answered.get_mut(index) {
            *answer = matches!(end, EndRequest::Response | EndRequest::ErrorRemote);
        }
    });
    answered
}

#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use accessible_mirror::LimitsMirror;

    use super::*;
    use crate::service::AtspiServiceConfig;
    use crate::session::OptionsSession;
    use crate::tests_common::private_bus::BusPrivate;
    use crate::tests_common::{address::unix_path_address, fake_peer};

    // The bus answers nobody until it has the four questions, so one after another would all be silent.
    #[test]
    fn every_application_is_asked_before_the_first_answer() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("bus.sock");
        let server = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let bus = std::thread::spawn(move || {
            let mut stream = fake_peer::accept(&server);
            let questions = [(); 4].map(|()| fake_peer::read_call(&mut stream).unwrap());
            for question in &questions {
                fake_peer::answer(&mut stream, question.serial, None, |_| {});
            }
            questions.map(|question| question.destination)
        });
        let address = unix_path_address(&path);
        let (patience, options) = (Duration::from_secs(4), OptionsSession::straight());
        let mut session = SessionBus::open_with(&address, patience, options, |_| {}).unwrap();
        let applications = [":1.1", ":1.2", ":1.3", ":1.4"].map(|sender| AccessibleObject {
            sender: sender.to_owned(),
            path: "/org/a11y/atspi/accessible/root".to_owned(),
        });
        let answered = who_answers(&mut session, &applications, patience);
        assert_eq!(answered, [true; 4]);
        session.shut().unwrap();
        let asked = applications.map(|application| application.sender);
        assert_eq!(bus.join().unwrap(), asked);
    }

    // Four applications that answered the first question and then hung cost what one of them does, and they are
    // taken in later. Each one alone would hold the reader for the whole deadline of a request.
    #[test]
    fn applications_that_hang_after_answering_do_not_hold_the_start() {
        const REQUEST: Duration = Duration::from_secs(5);
        const LIMIT: Duration = Duration::from_millis(300);
        let bus = BusPrivate::new();
        let open = || SessionBus::open_resource(&bus.direction_value, REQUEST, |_| {}).unwrap();
        let mut configuration = AtspiServiceConfig::with_environment(None);
        configuration.timeout_request = REQUEST;
        let (address, limits) = (bus.direction_value.clone(), LimitsMirror::default());
        let mut service = ServiceMirror::new(open(), address, limits, configuration).unwrap();
        let hung: Vec<_> = (0..4).map(|_| open()).collect();
        let applications: Vec<_> = hung
            .iter()
            .map(|session| AccessibleObject {
                sender: session.name_unique().to_owned(),
                path: "/org/a11y/atspi/accessible/root".to_owned(),
            })
            .collect();
        let start = Instant::now();
        service.take_in(&applications, &[true; 4], start + LIMIT);
        assert!(start.elapsed() < REQUEST / 2, "{:?}", start.elapsed());
        for application in &applications {
            let bus = application.sender.as_str();
            assert!(service.mirror().application_layer(bus).is_some());
            // nothing says that it does not answer, so it is asked again at once
            assert!(service.is_incorporating(bus) && !service.omitted_item(bus));
        }
        assert_eq!(service.without_cache(), [] as [String; 0]);
        // the later requests have their whole time again
        assert_eq!(service.bus.timeout(), REQUEST);
    }
}
