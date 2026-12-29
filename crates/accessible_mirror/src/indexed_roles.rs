//! The roles that the index of a document keeps, by category.

use domain::Role;

/// Each category with its own ordered entries: headings, links, controls and tables.
pub const INDEXED_ROLES: [&[Role]; 4] = [
    &[Role::Title],
    &[Role::Link],
    &[
        Role::FieldOfText,
        Role::FrameCombined,
        Role::ControlButton,
        Role::CheckboxOfVerification,
        Role::ButtonOfOption,
        Role::FieldNumeric,
    ],
    &[Role::Grid, Role::TableInTree],
];

/// Tells whether the objects of a role are among the destinations of an index.
pub(super) fn is_indexed(role: Role) -> bool {
    INDEXED_ROLES.iter().any(|roles| roles.contains(&role))
}
