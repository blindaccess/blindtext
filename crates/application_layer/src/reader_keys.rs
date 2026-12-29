//! What each key means for the reader: its modifiers, its table of shortcuts and the command of each one.
//!
//! It takes each key and gives its command back. Who reads the keyboard, and how, is not known here.

mod default_table;
mod modifiers;
mod shortcut_processor;
mod shortcut_table;

pub use default_table::{processor_for, track_reader_key};
pub use modifiers::{
    AssignmentModifier, ErrorModifiersVirtual, EventWithModifiers, ModifiersVirtual,
    PreparationModifiersReader, ProfileKeyboard, prepare_modifiers_reader,
};
pub use shortcut_processor::{EventResolved, ProcessorShortcuts};
pub use shortcut_table::{
    AssociationShortcut, CAPS_LOCK, ErrorTableShortcuts, MAXIMUM_ASSOCIATIONS_SHORTCUTS, NUM_LOCK,
    TableShortcuts, idle_locks,
};

/// Why the shortcuts of the reader could not be prepared.
#[derive(Clone, Copy, Debug, thiserror::Error, PartialEq, Eq)]
pub enum ErrorReaderKeys {
    #[error(transparent)]
    Modifiers(#[from] ErrorModifiersVirtual),
    #[error(transparent)]
    Table(#[from] ErrorTableShortcuts),
}
