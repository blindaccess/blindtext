//! What to request from each object on the walk up through the parents, in one round of the focus
//! batch.
//!
//! The round is planned over fixed buffers: the current object lives in the batch's texts and the
//! tasks in an array of the batch, so planning reserves no memory (f11.031).

use std::fmt::Write as _;

use accessible_mirror::{Mirror, ViewObject, option_flags};
use domain::{Role, TextFixed};

use crate::batch::ModeToken;

use super::super::OBJECTS_PER_ROUND;
use super::processing_round::BatchFocus;
use super::requests::Task;

/// What the round needs to know to plan: whether the first object is the focus and how its record
/// is requested.
#[derive(Clone, Copy, Debug)]
pub(super) struct PlanOfRound {
    pub with_focus: bool,
    pub operation_mode: ModeToken,
}

/// The mirror has the object's minimum data, not just its path.
pub(super) fn known(mirror: &Mirror, bus: &str, path: &str) -> bool {
    mirror
        .id_of(bus, path)
        .and_then(|id| mirror.accessible_object(id))
        .is_some()
}

// Go back to the object of the batch if an event changed its role while it was asked. Nothing is
// safe to read without the role, so it is asked once more.
pub(super) fn repeats_role(mirror: &Mirror, batch: &mut BatchFocus) -> bool {
    let tasks = batch.tasks.get(..batch.amount_tasks).unwrap_or_default();
    let first = tasks.first().filter(|_| batch.processing_round == 1);
    let Some(task) = first.copied() else {
        return false;
    };
    let is_old = view_of(mirror, task.bus(), task.path())
        .is_some_and(|view| view.obsolete(option_flags::OBSOLETE_ROLE));
    if is_old {
        batch.continue_from(task.bus(), task.path());
    }
    is_old
}

/// Whether another round goes on from the last object of this one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Rise {
    No,
    /// More objects are left above it.
    Further,
    /// It went to another parent, which it is being asked for.
    ToNewParent,
}

impl Rise {
    // What is above an object without a known parent.
    fn above(mirror: &Mirror, bus: &str, path: &str) -> Self {
        if mirror.parent_is_old(bus, path) {
            Self::ToNewParent
        } else if mirror.parent_is_gone(bus, path) {
            Self::Further
        } else {
            Self::No
        }
    }
}

// Tell whether nothing is left above. An application that does not say the new parent would be asked
// for ever.
pub(super) fn ends_here(mirror: &Mirror, batch: &BatchFocus) -> bool {
    let (bus, path) = (batch.current_bus.as_str(), batch.current_path.as_str());
    match batch.rises {
        Rise::No => true,
        Rise::Further => false,
        Rise::ToNewParent => mirror.parent_is_old(bus, path),
    }
}

/// Walks from the current object upward collecting what is missing. Fills the tasks from the
/// beginning and leaves in `current_bus`/`current_path` the object to continue from, if anything
/// remains. Returns how many tasks it built and whether another round must go up further.
pub(super) fn plan_round<const B: usize, const R: usize>(
    mirror: &Mirror,
    current_bus: &mut TextFixed<B>,
    current_path: &mut TextFixed<R>,
    processing_round: PlanOfRound,
    tasks: &mut [Task; OBJECTS_PER_ROUND],
) -> (usize, Rise) {
    let (with_focus, operation_mode) =
        (processing_round.with_focus, processing_round.operation_mode);
    let bus = *current_bus;
    let mut path = *current_path;
    let mut quantity = 0;
    let mut rises = Rise::No;
    for tier in 0..super::super::HEIGHT_MAXIMUM {
        let is_focus = with_focus && tier == 0;
        let plan = mirror.plan_query(bus.as_str(), path.as_str(), is_focus);
        if !plan.blank() {
            let Some(task) = tasks.get_mut(quantity) else {
                rises = Rise::Further;
                break;
            };
            task.load_data(bus.as_str(), path.as_str(), plan, operation_mode);
            quantity += 1;
        }
        let Some(view) = view_of(mirror, bus.as_str(), path.as_str()) else {
            // Nothing is known about this object, not even its parent: it is discovered in the next
            // round.
            rises = Rise::Further;
            break;
        };
        if is_role_of_window(view.role) {
            break;
        }
        match mirror.parent_of(bus.as_str(), path.as_str()) {
            // A path that does not fit would be the one of another object.
            Some((next_bus, next_path)) if next_bus == bus.as_str() && next_path.len() <= R => {
                path.clear();
                // The fixed buffers never return an error.
                let _ = path.write_str(next_path);
            }
            _ => {
                rises = Rise::above(mirror, bus.as_str(), path.as_str());
                break;
            }
        }
    }
    *current_path = path;
    (quantity, rises)
}

// What the mirror knows of an object.
fn view_of<'a>(mirror: &'a Mirror, bus: &str, path: &str) -> Option<ViewObject<'a>> {
    mirror.accessible_object(mirror.id_of(bus, path)?)
}

/// The walk up through the parents ends at the first window, dialog or application.
const fn is_role_of_window(role: Role) -> bool {
    matches!(
        role,
        Role::Pane | Role::Dialog | Role::WindowOfApplication | Role::ApplicationInstance
    )
}

#[cfg(test)]
mod tests {
    use accessible_mirror::{Change, ChangeNotice, LimitsMirror, Property, interfaces::Interfaces};
    use domain::{ReferenceObject, StateSet};

    use super::*;

    const BUS: &str = ":1.7";

    // An object that went to another parent is asked for it, and the new one is asked after it.
    #[test]
    fn a_parent_that_is_being_asked_is_followed() {
        let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
        mirror.register_application(BUS).unwrap();
        for parent in [None, Some((BUS, "/new"))] {
            let mut object = mirror.edit(BUS, "/field").unwrap();
            object.index_card("", "", 0, parent);
            object.role(Role::Paragraph.number());
            object.states(StateSet::default());
            object.interfaces(Interfaces::default());
            let plan = PlanOfRound {
                with_focus: false,
                operation_mode: ModeToken::of_toolkit(None),
            };
            let (mut bus, mut current) = (TextFixed::<8>::new(), TextFixed::<8>::new());
            let _ = (bus.write_str(BUS), current.write_str("/field"));
            let mut tasks = [Task::new(); OBJECTS_PER_ROUND];
            let (_, rises) = plan_round(&mirror, &mut bus, &mut current, plan, &mut tasks);
            assert_ne!(rises, Rise::No);
            let last = if parent.is_some() { "/new" } else { "/field" };
            assert_eq!(current.as_str(), last);
        }
    }

    // The field was in a window and goes to another parent. The batch goes on only once it knows which one.
    #[test]
    fn a_new_parent_is_asked_for_only_once() {
        for answers in [true, false] {
            let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
            mirror.register_application(BUS).unwrap();
            for (path, role, parent) in [
                ("/window", Role::Pane, "/root"),
                ("/field", Role::Paragraph, "/window"),
            ] {
                let mut object = mirror.edit(BUS, path).unwrap();
                object.index_card("", "", 0, Some((BUS, parent)));
                object.role(role.number());
                object.states(StateSet::default());
                object.interfaces(Interfaces::default());
            }
            let object = ReferenceObject {
                sender: BUS,
                path: "/field",
            };
            let mut batch = BatchFocus::new();
            batch.continue_from(BUS, object.path);
            let plan = |mirror: &Mirror, batch: &mut BatchFocus| {
                let plan = PlanOfRound {
                    with_focus: false,
                    operation_mode: ModeToken::of_toolkit(None),
                };
                let (bus, path) = (&mut batch.current_bus, &mut batch.current_path);
                (batch.amount_tasks, batch.rises) =
                    plan_round(mirror, bus, path, plan, &mut batch.tasks);
            };
            plan(&mirror, &mut batch);
            assert_eq!(batch.rises, Rise::No);
            let change = Change::Parent(None);
            mirror.apply(&ChangeNotice { object, change });
            batch.continue_from(BUS, object.path);
            plan(&mirror, &mut batch);
            assert_eq!((batch.rises, batch.amount_tasks), (Rise::ToNewParent, 1));
            assert_eq!(batch.current_path.as_str(), object.path);
            if answers {
                let mut field = mirror.edit(BUS, object.path).unwrap();
                field.property(Property::Parent(Some((BUS, "/new"))));
            }
            assert_eq!(ends_here(&mirror, &batch), !answers);
            if answers {
                plan(&mirror, &mut batch);
                assert_eq!(batch.current_path.as_str(), "/new");
            }
        }
    }

    // A parent whose path does not fit is left out: its beginning is the path of another object.
    #[test]
    fn a_parent_that_does_not_fit_is_not_asked() {
        let mut mirror = Mirror::new(LimitsMirror::default()).unwrap();
        mirror.register_application(BUS).unwrap();
        for (path, parent) in [("/child", "/parent/long"), ("/short", "/par")] {
            let mut object = mirror.edit(BUS, path).unwrap();
            object.index_card("", "", 0, Some((BUS, parent)));
            object.role(Role::Paragraph.number());
            object.states(StateSet::default());
            object.interfaces(Interfaces::default());
        }
        let plan = PlanOfRound {
            with_focus: true,
            operation_mode: ModeToken::of_toolkit(None),
        };
        for (path, last) in [("/child", "/child"), ("/short", "/par")] {
            let (mut bus, mut current) = (TextFixed::<8>::new(), TextFixed::<8>::new());
            let _ = (bus.write_str(BUS), current.write_str(path));
            let mut tasks = [Task::new(); OBJECTS_PER_ROUND];
            let _ = plan_round(&mirror, &mut bus, &mut current, plan, &mut tasks);
            assert_eq!(current.as_str(), last);
        }
    }
}
