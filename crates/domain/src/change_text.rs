//! What an application did to a text.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeText {
    Insertion,
    Deletion,
}
