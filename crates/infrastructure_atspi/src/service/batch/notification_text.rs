//! Reads the content of a notification with non-blocking AT-SPI requests.

use std::fmt::Write as _;
use std::ops::Range;
use std::time::{Duration, Instant};

use domain::{Role, TextFixed};
use thiserror::Error;

use crate::batch::Query;
use crate::input_event::ReferenceObject;
use crate::mirror::Question;
use crate::service::{ErrorService, ServiceMirror};

use super::CAPACITY_REFERENCE;
use super::individual_query::{EndIndividual, RequestIndividual};
use super::object_child::{children_method, copy_children, names_object};

mod answers;
mod steps;
pub(super) use answers::append_name;
#[cfg(test)]
use answers::keep_names;
use answers::{can_read, has_popup_target};
use steps::next_step;

// GNOME Shell places the notice body under several layers of panels.
const MAXIMUM_CHILDREN: usize = 128;
const MAXIMUM_NODES: usize = 2 * MAXIMUM_CHILDREN;
const MAXIMUM_DURATION: Duration = Duration::from_millis(500);
/// How long a notice without a name yet may go without an answer.
const LONGEST_WITHOUT_NAME: Duration = Duration::from_secs(3);
/// The whole time of a notice, also in a desktop that answers slowly to each question.
const LONGEST_NOTICE: Duration = Duration::from_secs(12);

type Path = TextFixed<CAPACITY_REFERENCE>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Role,
    Relations,
    Name,
    Children,
}

/// Identifies the root role of an accessible notice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccessibleNotice {
    #[default]
    DesktopNotification,
    InformationBar,
    Alert,
    Popup,
    LegacyNotification,
}

impl AccessibleNotice {
    /// Keep role validation tied to the requested notice.
    const fn role(self) -> Role {
        match self {
            Self::DesktopNotification => Role::Notification,
            Self::InformationBar => Role::BarOfInformation,
            Self::Alert | Self::LegacyNotification => Role::Alert,
            Self::Popup => Role::Panel,
        }
    }
}

/// Distinguishes an invalid reference from a failure of the accessibility channel.
#[derive(Debug, Error)]
pub enum NotificationStartError {
    #[error("la referencia de la notificación no es válida")]
    InvalidReference,
    #[error(transparent)]
    Service(#[from] ErrorService),
}

/// What is known of a part of the notice.
#[derive(Clone, Default)]
struct Part {
    /// The question about its role.
    role: Question,
    /// Where its name is in the text.
    name: Range<usize>,
    /// The part that has this one inside; the root has itself.
    parent: usize,
}

/// Keeps the bounded walk of a notification while the bus responds.
pub struct RequestNotification {
    request: RequestIndividual,
    sender: TextFixed<CAPACITY_REFERENCE>,
    paths: Box<[Path]>,
    parts: Box<[Part]>,
    next: usize,
    length: usize,
    step: Step,
    /// The step had no room, because what the user does goes before.
    is_postponed: bool,
    /// Some parts were left without being asked.
    is_cut: bool,
    notice: AccessibleNotice,
    deadline: Instant,
    limit: Instant,
}

impl Default for RequestNotification {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestNotification {
    /// Reserves the storage of a request.
    #[must_use]
    pub fn new() -> Self {
        Self {
            request: RequestIndividual::new(),
            sender: TextFixed::new(),
            paths: vec![Path::new(); MAXIMUM_NODES].into_boxed_slice(),
            parts: vec![Part::default(); MAXIMUM_NODES].into_boxed_slice(),
            next: 0,
            length: 0,
            step: Step::Role,
            is_postponed: false,
            is_cut: false,
            notice: AccessibleNotice::DesktopNotification,
            deadline: Instant::now(),
            limit: Instant::now(),
        }
    }

    /// Indicates whether the request is waiting for a reply, or for its place.
    #[must_use]
    pub const fn active_state(&self) -> bool {
        self.is_postponed || self.request.active_state()
    }

    /// Recognizes the source of a request in flight.
    #[must_use]
    pub fn matches(&self, source: ReferenceObject<'_>) -> bool {
        self.active_state()
            && self.sender.as_str() == source.sender
            && self.paths[0].as_str() == source.file_path
    }

    /// Whether a notice comes from this application.
    #[must_use]
    pub fn is_from(&self, sender: &str) -> bool {
        self.sender.as_str() == sender
    }

    /// Whether the notice may have words that were not read.
    #[must_use]
    pub const fn is_cut(&self) -> bool {
        self.is_cut
    }

    // Tell whether the time is over. A notice that is one for sure then has words that were not read.
    fn has_run_out(&mut self, now: Instant) -> bool {
        let is_over = now >= self.deadline;
        self.is_cut |= is_over && self.is_confirmed();
        is_over
    }

    // Tell whether the root has already answered that it is a notice.
    fn is_confirmed(&self) -> bool {
        self.next > 0 || self.step != Step::Role
    }

    /// Keeps one complete reference per object.
    fn add_path(&mut self, file_path: &str, parent: usize) {
        if self.length == MAXIMUM_NODES {
            self.is_cut = true;
            return;
        }
        if file_path.len() > CAPACITY_REFERENCE
            || !names_object(file_path)
            || self.paths[..self.length]
                .iter()
                .any(|path| path.as_str() == file_path)
        {
            return;
        }
        self.paths[self.length].clear();
        let _ = self.paths[self.length].write_str(file_path);
        self.parts[self.length] = Part {
            parent,
            ..Part::default()
        };
        self.length += 1;
    }

    // Whether a part, or another one that has it inside, is one of these.
    fn is_under(&self, mut part: usize, is_one: impl Fn(usize) -> bool) -> bool {
        // each part comes after its parent
        while !is_one(part) {
            if part == 0 {
                return false;
            }
            part = self.parts[part].parent;
        }
        true
    }
}

impl ServiceMirror {
    /// Validate the notice role before reading its text.
    ///
    /// # Errors
    /// The reference does not fit or the bus rejected the request.
    pub fn start_notification(
        &mut self,
        pending: &mut RequestNotification,
        source: ReferenceObject<'_>,
        notice: AccessibleNotice,
    ) -> Result<(), NotificationStartError> {
        self.cancel_notification(pending);
        pending.sender.clear();
        let _ = pending.sender.write_str(source.sender);
        pending.next = 0;
        pending.length = 0;
        pending.notice = notice;
        pending.is_cut = false;
        pending.add_path(source.file_path, 0);
        if pending.sender.trimmed() || pending.length == 0 {
            return Err(NotificationStartError::InvalidReference);
        }
        let now = Instant::now();
        pending.limit = now + LONGEST_NOTICE;
        pending.deadline = now + LONGEST_WITHOUT_NAME;
        self.send_notification_step(pending, Step::Role)?;
        Ok(())
    }

    /// Collects a reply and opens the next request, until the text is complete.
    ///
    /// # Errors
    /// The bus closed or rejected the next request.
    pub fn advance_notification<const N: usize>(
        &mut self,
        pending: &mut RequestNotification,
        text: &mut TextFixed<N>,
    ) -> Result<bool, ErrorService> {
        let outcome = if pending.is_postponed {
            self.follow_postponed(pending)
        } else {
            self.follow_notification(pending, text)
        };
        // Whatever ended it, nothing private stays in the text.
        if !matches!(outcome, Ok(false)) {
            self.cancel_notification(pending);
            self.leave_private_parts(pending, text);
        }
        outcome
    }

    // Ask what had no room before. Tells whether the time is over.
    fn follow_postponed(
        &mut self,
        pending: &mut RequestNotification,
    ) -> Result<bool, ErrorService> {
        self.send_notification_step(pending, pending.step)?;
        Ok(pending.is_postponed && pending.has_run_out(Instant::now()))
    }

    // Take the answer of a step and send the next one. Tells whether the text is complete.
    fn follow_notification<const N: usize>(
        &mut self,
        pending: &mut RequestNotification,
        text: &mut TextFixed<N>,
    ) -> Result<bool, ErrorService> {
        let step = pending.step;
        let reply = self.collect_notification_step(pending, text, step)?;
        let now = Instant::now();
        let valid = match reply {
            EndIndividual::InProgress => return Ok(pending.has_run_out(now)),
            EndIndividual::Response(valid) => valid,
            EndIndividual::Unsuccessful => {
                pending.is_cut |= pending.is_confirmed();
                false
            }
        };
        // each answer gives time for the next one, and less once there is something to say
        let patience = if text.is_empty() {
            LONGEST_WITHOUT_NAME
        } else {
            MAXIMUM_DURATION
        };
        pending.deadline = pending.limit.min(now + patience);
        if pending.has_run_out(now) {
            return Ok(true);
        }
        if let Some(next) = next_step(pending, step, valid) {
            self.send_notification_step(pending, next)?;
        }
        Ok(!pending.active_state())
    }

    /// Cancels the request when the bus is lost.
    pub fn cancel_notification(&mut self, pending: &mut RequestNotification) {
        self.cancel_individual(&mut pending.request);
        pending.is_postponed = false;
    }

    /// Sends one query per turn and keeps the original address, or waits for a place.
    fn send_notification_step(
        &mut self,
        pending: &mut RequestNotification,
        step: Step,
    ) -> Result<(), ErrorService> {
        let bus = pending.sender.as_str();
        let file_path = pending.paths[pending.next].as_str();
        let source = ReferenceObject {
            sender: bus,
            file_path,
        };
        pending.step = step;
        pending.is_postponed = !self.has_room_for_notices(bus);
        if pending.is_postponed {
            return Ok(());
        }
        // the time is the one of the whole notice, and not of each question
        match step {
            Step::Role => {
                self.start_patient_individual(&mut pending.request, source, Query::Role)?;
                pending.parts[pending.next].role = pending.request.question;
                Ok(())
            }
            Step::Relations => {
                self.start_patient_individual(&mut pending.request, source, Query::Relations)
            }
            Step::Name => {
                self.start_patient_individual(&mut pending.request, source, Query::TokenName)
            }
            Step::Children => self.send_individual_with_timeout(
                &mut pending.request,
                source,
                children_method(),
                super::PATIENT_TIMEOUT,
            ),
        }
    }

    /// Validates the reply corresponding to the step in flight.
    fn collect_notification_step<const N: usize>(
        &mut self,
        pending: &mut RequestNotification,
        text: &mut TextFixed<N>,
        step: Step,
    ) -> Result<EndIndividual<bool>, ErrorService> {
        match step {
            Step::Role => {
                let root = (pending.next == 0).then(|| pending.notice.role());
                let role = self
                    .advance_individual(&mut pending.request, |message| can_read(message, root))?;
                Ok(role.readable())
            }
            Step::Relations => {
                let sender = pending.sender.as_str();
                let path = pending.paths[0].as_str();
                self.advance_individual(&mut pending.request, |message| {
                    has_popup_target(message, sender, path)
                })
            }
            Step::Name => {
                let start = text.len();
                let mut is_unread = false;
                let reply = self.advance_individual(&mut pending.request, |message| {
                    is_unread = !append_name(message, text);
                    true
                });
                pending.is_cut |= is_unread;
                pending.parts[pending.next].name = start..text.len();
                reply
            }
            Step::Children => {
                let mut paths = vec![Path::new(); MAXIMUM_CHILDREN];
                let sender = pending.sender.as_str();
                let mut is_cut = false;
                let result = self.advance_individual(&mut pending.request, |message| {
                    let copied = copy_children(message, sender, &mut paths);
                    is_cut = copied.is_none_or(|copied| !copied.is_whole());
                    copied.is_some()
                })?;
                pending.is_cut |= is_cut;
                if matches!(result, EndIndividual::Response(true)) {
                    for path in paths.iter().take_while(|path| !path.is_empty()) {
                        pending.add_path(path.as_str(), pending.next);
                    }
                }
                Ok(result)
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::super::individual_query::test_suite::{answer, response_relations};
    use super::super::related_name::test_suite::response_name;
    use domain::Relation;
    use infrastructure_dbus::MessageText;

    use super::*;

    // The name of each part is asked after its role, and nothing below a password is.
    #[test]
    fn a_part_that_cannot_be_read_is_left_out_with_its_children() {
        let mut pending = RequestNotification::new();
        pending.notice = AccessibleNotice::LegacyNotification;
        for path in ["/alert", "/password", "/label"] {
            pending.add_path(path, 0);
        }
        let mut step = Step::Role;
        let mut asked = Vec::new();
        loop {
            asked.push((pending.next, step));
            let is_readable = step != Step::Role || pending.next != 1;
            let Some(next) = next_step(&mut pending, step, is_readable) else {
                break;
            };
            step = next;
        }
        let expected = [
            (0, Step::Role),
            (0, Step::Children),
            (1, Step::Role),
            (2, Step::Role),
            (2, Step::Name),
            (2, Step::Children),
        ];
        assert_eq!(asked, expected);
        // a root with another role ends the notice
        pending.next = 0;
        assert!(next_step(&mut pending, Step::Role, false).is_none());
    }

    // A part whose role cannot be read is missing. One that is private only is left out.
    #[test]
    fn a_role_that_cannot_be_read_is_not_a_private_one() {
        let read = |bytes: &[u8], root| {
            answers::can_read(&MessageText::decode_message(bytes).unwrap(), root)
        };
        let text = answer("s", None, |body| body.write_string("29").unwrap());
        assert_eq!(read(&text, None), None);
        assert_eq!(read(&text, Some(Role::Alert)), None);
        let of_role = |role: Role| {
            answer("u", None, |body| {
                body.write_u32(role.input_value()).unwrap();
            })
        };
        assert_eq!(read(&of_role(Role::FieldOfPassword), None), Some(false));
        assert_eq!(read(&of_role(Role::Caption), None), Some(true));
        assert_eq!(read(&of_role(Role::Alert), Some(Role::Alert)), Some(true));
    }

    // Only a notice that is one for sure is told when its words do not come in time.
    #[test]
    fn a_late_notice_is_told_once_it_is_confirmed() {
        for (next, step, is_told) in [
            (0, Step::Role, false),
            (0, Step::Name, true),
            (1, Step::Role, true),
        ] {
            let mut pending = RequestNotification::new();
            (pending.next, pending.step) = (next, step);
            let now = pending.deadline;
            assert!(!pending.has_run_out(now.checked_sub(Duration::from_millis(1)).unwrap()));
            assert!(!pending.is_cut());
            assert!(pending.has_run_out(now));
            assert_eq!(pending.is_cut(), is_told, "{next} {step:?}");
        }
    }

    // What a panel had inside goes with it, and what is next to it stays.
    #[test]
    fn a_private_part_takes_what_it_has_inside() {
        let mut pending = RequestNotification::new();
        for (path, parent) in [
            ("/alert", 0),
            ("/panel", 0),
            ("/label", 0),
            ("/inner", 1),
            ("/deep", 3),
        ] {
            pending.add_path(path, parent);
        }
        for (private, expected) in [
            (1, [false, true, false, true, true]),
            (0, [true; 5]),
            (9, [false; 5]),
        ] {
            let under = [0, 1, 2, 3, 4].map(|part| pending.is_under(part, |one| one == private));
            assert_eq!(under, expected, "{private}");
        }
    }

    // The name of a part that became a password goes, with its comma, and the others stay.
    #[test]
    fn a_name_that_became_private_leaves_the_rest() {
        let names = [0..5, 5..13, 13..21];
        for (kept, expected) in [
            (vec![0, 1, 2], "Aviso, clave1, cierre"),
            (vec![0, 2], "Aviso, cierre"),
            (vec![2], "cierre"),
            (vec![], ""),
        ] {
            let mut text = TextFixed::<64>::new();
            text.write_str("Aviso, clave1, cierre").unwrap();
            keep_names(&mut text, kept.iter().map(|&index: &usize| &names[index]));
            assert_eq!(text.as_str(), expected);
        }
    }

    // What was cut from a name is known after the private names have been taken out.
    #[test]
    fn a_long_name_is_known_to_be_cut() {
        let long = format!("Total {} 987654", "abcde ".repeat(9));
        let answer = response_name(&long);
        let message = MessageText::decode_message(&answer).unwrap();
        let mut text = TextFixed::<64>::new();
        append_name(&message, &mut text);
        assert!(text.trimmed() && text.as_str().ends_with("abcde"));
        keep_names(&mut text, std::iter::once(&(0..5)));
        assert!(text.trimmed());
        assert_eq!(text.as_str(), "Total");
    }

    // A popup must name a distinct accessible in its own application.
    #[test]
    fn popup_requires_a_same_provider_target() {
        let sender = ":1.7";
        let path = "/org/a11y/atspi/accessible/10";
        let target = "/org/a11y/atspi/accessible/11";
        for (target_bus, target_path, expected) in [
            (sender, target, true),
            (":1.8", target, false),
            (sender, path, false),
            (sender, "/org/a11y/atspi/null", false),
        ] {
            let bytes = response_relations(&[(
                Relation::PopupOf.input_value(),
                &[(target_bus, target_path)],
            )]);
            let message = MessageText::decode_message(&bytes).unwrap();
            assert_eq!(has_popup_target(&message, sender, path), expected);
        }
    }
}
