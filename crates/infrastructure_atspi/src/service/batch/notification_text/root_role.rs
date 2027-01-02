//! The role of the notice itself, which decides whether there is one.

use std::time::Instant;

use accessible_mirror::option_flags;
use application_layer::queries::QueryRefusal;
use domain::object_current;

use super::super::individual_query::EndIndividual;
use super::answers::can_read;
use super::{RequestNotification, Step};
use crate::service::ServiceMirror;

/// Answers about the role of a notice that cannot be read before leaving it.
const MAXIMUM_UNREAD_ROLES: u8 = 3;

impl ServiceMirror {
    // Take the role of a part, and count the answers about the notice itself that say no role.
    pub(super) fn collect_role(
        &mut self,
        pending: &mut RequestNotification,
    ) -> Result<EndIndividual<bool>, QueryRefusal> {
        let root = (pending.next == 0).then(|| pending.notice.role());
        let role =
            self.advance_individual(&mut pending.request, |message| can_read(message, root))?;
        let is_unread = matches!(role, EndIndividual::Response(None));
        pending.unread_roles += u8::from(is_unread && pending.next == 0);
        Ok(role.readable())
    }

    // Ask the role of the notice once more if its answer could not be read. Tells whether it did.
    pub(super) fn asks_role_again(
        &mut self,
        pending: &mut RequestNotification,
        now: Instant,
    ) -> Result<bool, QueryRefusal> {
        let is_unread = (1..MAXIMUM_UNREAD_ROLES).contains(&pending.unread_roles);
        if !is_unread || pending.is_confirmed() || pending.has_run_out(now) {
            return Ok(false);
        }
        self.send_notification_step(pending, Step::Role)?;
        Ok(true)
    }

    // Tell whether nobody could read the role of the notice, and the mirror has it as one without any
    // doubt. It is told then, although its words are not.
    pub(super) fn knows_as_notice(&self, pending: &RequestNotification) -> bool {
        let mirror = self.mirror();
        let doubtful = option_flags::OBSOLETE_ROLE | option_flags::OBSOLETE_STATES;
        pending.unread_roles > 0
            && mirror
                .id_of(pending.sender.as_str(), pending.paths[0].as_str())
                .and_then(|id| mirror.accessible_object(id))
                .is_some_and(|view| {
                    view.role == pending.notice.role()
                        && !view.defunct()
                        && !view.obsolete(doubtful)
                        && object_current(view.states)
                })
    }
}

#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use std::os::unix::net::UnixStream;

    use accessible_mirror::interfaces::Interfaces;
    use application_layer::queries::{AccessibleNotice, AskedNotice, NoticeQueries};
    use domain::{ReferenceObject, Role, StateSet, TextFixed};
    use infrastructure_dbus::TypeUnique;

    use super::*;
    use crate::service::scripted::{APPLICATION, TIMEOUT, reader_with};
    use crate::tests_common::fake_peer::{Call, answer};

    // A notice that answers these many times with something else than its role.
    fn notice_with(mut unread: u8) -> impl FnMut(&Call, &mut UnixStream) + Send + 'static {
        move |call, stream| match call.member.as_str() {
            "GetRole" if unread > 0 => {
                unread -= 1;
                answer(stream, call.serial, Some("s"), |body| {
                    body.write_string("notice").unwrap();
                });
            }
            "GetRole" => answer(stream, call.serial, Some("u"), |body| {
                body.write_u32(Role::Notification.number()).unwrap();
            }),
            "Get" => answer(stream, call.serial, Some("v"), |body| {
                body.open_variant(TypeUnique::new(b"s").unwrap()).unwrap();
                body.write_string("Battery low").unwrap();
                body.close_variant();
            }),
            _ => answer(stream, call.serial, Some("a(so)"), |body| {
                let list = body.open_list(TypeUnique::new(b"(so)").unwrap()).unwrap();
                body.close_list(list).unwrap();
            }),
        }
    }

    // Read it to its end. The mirror may already know what it is.
    fn read_notice(unread: u8, is_known: bool) -> (String, bool) {
        let (_bus, mut service) = reader_with(notice_with(unread));
        let source = ReferenceObject {
            sender: APPLICATION,
            path: "/notice",
        };
        if is_known {
            know_notice(&mut service);
        }
        let (mut pending, mut text) = (RequestNotification::new(), TextFixed::<64>::new());
        let kind = AccessibleNotice::DesktopNotification;
        service
            .start_notification(&mut pending, source, kind)
            .unwrap();
        let limit = Instant::now() + TIMEOUT;
        while !service
            .advance_notification(&mut pending, &mut text)
            .unwrap()
        {
            assert!(Instant::now() < limit, "the notice does not end");
        }
        (text.as_str().to_owned(), pending.is_cut())
    }

    // The first answer cannot be read, and the second one never comes. Only a notice that is one for sure is
    // told when its time is over.
    #[test]
    fn a_role_that_is_late_does_not_silence_the_notice() {
        for is_known in [true, false] {
            let mut is_first = true;
            let (_bus, mut service) = reader_with(move |call, stream| {
                if std::mem::take(&mut is_first) {
                    answer(stream, call.serial, Some("s"), |body| {
                        body.write_string("notice").unwrap();
                    });
                }
            });
            if is_known {
                know_notice(&mut service);
            }
            let (mut pending, mut text) = (RequestNotification::new(), TextFixed::<64>::new());
            let source = ReferenceObject {
                sender: APPLICATION,
                path: "/notice",
            };
            let kind = AccessibleNotice::DesktopNotification;
            service
                .start_notification(&mut pending, source, kind)
                .unwrap();
            let limit = Instant::now() + TIMEOUT;
            while pending.unread_roles == 0 {
                assert!(Instant::now() < limit, "the first answer does not come");
                let is_over = service.advance_notification(&mut pending, &mut text);
                assert!(!is_over.unwrap());
            }
            pending.deadline = Instant::now();
            let is_over = service.advance_notification(&mut pending, &mut text);
            assert!(is_over.unwrap() && text.is_empty());
            assert_eq!(pending.is_cut(), is_known);
        }
    }

    // Leave the notice in the mirror, as one that is shown now.
    fn know_notice(service: &mut ServiceMirror) {
        let mut root = service.mirror.edit(APPLICATION, "/notice").unwrap();
        root.index_card("Notice", "", 0, Some((APPLICATION, "/desktop")));
        root.interfaces(Interfaces::default());
        root.role(Role::Notification.number());
        root.states(StateSet::default());
    }

    // An answer that is not a role is asked again. In the end only a notice that is one for sure is told.
    #[test]
    fn a_role_that_cannot_be_read_does_not_silence_the_notice() {
        assert_eq!(read_notice(1, true), ("Battery low".to_owned(), false));
        assert_eq!(read_notice(9, true), (String::new(), true));
        assert_eq!(read_notice(9, false), (String::new(), false));
    }
}
