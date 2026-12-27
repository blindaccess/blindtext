//! Typed doubles: they test the inventory, they do not replace a real Linux test.

use super::*;
use ffi_linux::Errno;

fn keyboard(item_index: u32, identity: u64) -> Observation<(), u64> {
    Observation {
        item_index,
        current_status: StatePolling::Keyboard {
            descriptor: (),
            identity,
        },
    }
}

fn first_addition(inventory: &mut Inventory<(), u64>) -> IdentifierKeyboard {
    inventory
        .reconcile(vec![keyboard(2, 10)], false)
        .expect("alta")
        .registrations[0]
}

#[test]
fn reused_index_retires_old_identity_and_assigns_new_generation() {
    let mut inventory = Inventory::new_item();
    let previous = first_addition(&mut inventory);
    let report = inventory
        .reconcile(vec![keyboard(2, 20)], false)
        .expect("cambio");
    assert_eq!(report.removals, [previous]);
    assert_eq!(report.registrations.len(), 1);
    assert_eq!(report.registrations[0].item_index, previous.item_index);
    assert!(report.registrations[0].generation > previous.generation);
    assert_eq!(inventory.queries().len(), 1);
}

#[test]
fn continuous_identity_preserves_generation_without_additions_or_removals() {
    let mut inventory = Inventory::new_item();
    let previous = first_addition(&mut inventory);
    let report = inventory
        .reconcile(vec![keyboard(2, 10)], false)
        .expect("continuidad");
    assert_eq!(report.registrations.len(), 0);
    assert_eq!(report.removals.len(), 0);
    assert_eq!(
        inventory.queries().next().expect("conocido").identifier,
        previous
    );
}

#[test]
fn permission_denial_preserves_known_uncertain_state_and_reports_diagnostic() {
    let mut inventory = Inventory::new_item();
    let previous = first_addition(&mut inventory);
    let cause = CauseProblemKeyboard::AccessDenied(Errno::ACCESS);
    let report = inventory
        .reconcile(
            vec![Observation {
                item_index: 2,
                current_status: StatePolling::Uncertain(cause),
            }],
            false,
        )
        .expect("incertidumbre");
    assert_eq!(report.removals.len(), 0);
    assert_eq!(
        report.problems,
        [ProblemDetectionKeyboards {
            item_index: 2,
            cause
        }]
    );
    let known = inventory.queries().next().expect("retenido");
    assert_eq!(known.identifier, previous);
    assert_eq!(known.validity, ValidityKeyboard::Unsure);
    assert_eq!(report.exploration, StateExplorationKeyboards::Unsure);
}

#[test]
fn seen_node_race_does_not_become_removal() {
    let mut inventory = Inventory::new_item();
    first_addition(&mut inventory);
    let report = inventory
        .reconcile(
            vec![Observation {
                item_index: 2,
                current_status: StatePolling::Uncertain(CauseProblemKeyboard::Race(Errno::NOENT)),
            }],
            false,
        )
        .expect("carrera");
    assert_eq!(report.removals.len(), 0);
    assert_eq!(inventory.queries().len(), 1);
    assert_eq!(report.problems.len(), 1);
}

#[test]
fn overflow_is_visible_and_reconciles_survivors() {
    let mut inventory = Inventory::new_item();
    let previous = first_addition(&mut inventory);
    let report = inventory
        .reconcile(vec![keyboard(8, 80)], true)
        .expect("desborde");
    assert!(report.loss_changes);
    assert_eq!(report.removals, [previous]);
    assert_eq!(report.registrations[0].item_index, 8);
}

#[test]
fn exhaustion_publishes_no_partial_removals_and_reuses_no_generation() {
    let mut inventory = Inventory::new_item();
    let previous = first_addition(&mut inventory);
    inventory.last_generation = u64::MAX;
    let outcome = inventory.reconcile(vec![keyboard(2, 20)], false);
    assert_eq!(
        outcome.err(),
        Some(CauseErrorMonitorKeyboards::GenerationsExhausted)
    );
    assert_eq!(
        inventory.queries().next().expect("retenido").identifier,
        previous
    );
    assert_eq!(inventory.last_generation, u64::MAX);
}

#[test]
fn limit_preserves_previous_inventory_without_partial_additions() {
    let mut inventory = Inventory::new_item();
    let previous = first_addition(&mut inventory);
    let observations = (0..=256)
        .map(|item_index| keyboard(item_index, u64::from(item_index)))
        .collect();
    let outcome = inventory.reconcile(observations, false);
    assert_eq!(
        outcome.err(),
        Some(CauseErrorMonitorKeyboards::LimitKeyboards)
    );
    assert_eq!(inventory.queries().len(), 1);
    assert_eq!(
        inventory.queries().next().expect("retenido").identifier,
        previous
    );
}

#[test]
fn confirmed_absence_and_no_keyboard_both_trigger_removal() {
    let mut inventory = Inventory::new_item();
    let previous = first_addition(&mut inventory);
    let report = inventory.reconcile(Vec::new(), false).expect("ausencia");
    assert_eq!(report.removals, [previous]);
    let second_item = first_addition(&mut inventory);
    let report = inventory
        .reconcile(
            vec![Observation {
                item_index: 2,
                current_status: StatePolling::NoKeyboard,
            }],
            false,
        )
        .expect("otro dispositivo");
    assert_eq!(report.removals, [second_item]);
    assert!(inventory.queries().next().is_none());
}
