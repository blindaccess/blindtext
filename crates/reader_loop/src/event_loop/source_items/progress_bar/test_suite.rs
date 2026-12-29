use super::super::super::test_events::{declare_old, mirror_with};
use super::*;

// A bar that may be something else by now is asked what it is before its value is said.
#[test]
fn a_bar_with_another_role_is_in_doubt() {
    let mut mirror = mirror_with(":1.7", "/bar", "Copy", Role::BarOfProgress);
    let bar = mirror.id_of(":1.7", "/bar").unwrap();
    assert!(!role_in_doubt(&mirror, bar));
    declare_old(&mut mirror, ":1.7", "/bar", "accessible-role");
    assert!(role_in_doubt(&mirror, bar));
}
