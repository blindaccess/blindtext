//! style in which the role name appears in the braille line.

/// how the role is written in the braille line of the focus.
///
/// By default it is `Largo`, the same as orca's `rolename-style`: the same text as the speech.
/// `Corto` uses its own abbreviation of two to five letters to save space on the cell.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum BrailleRoleStyle {
    /// the same spoken text of the role.
    #[default]
    Long,
    /// short abbreviation specific to each role.
    Short,
}
