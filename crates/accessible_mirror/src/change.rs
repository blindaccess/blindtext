//! What an application says that has changed, in the words of the mirror.
//!
//! Whoever reads the messages of the applications translates them into these. The mirror does not know where
//! they come from.

use domain::{ObjectId, ReferenceObject};

/// Which of the texts of an object changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectText {
    Name,
    Description,
}

/// A change of an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change<'a> {
    /// A state begins or ends. Without a number, nobody knows which one.
    State { state: Option<u32>, is_active: bool },
    /// The object is gone.
    Destroyed,
    /// Another text, if the application gives it.
    Text {
        field: ObjectText,
        text: Option<&'a str>,
    },
    /// Another role, which has to be asked.
    Role,
    /// Another parent, if the application gives it.
    Parent(Option<ReferenceObject<'a>>),
    /// A child that comes or goes, if the application says which of both.
    Children {
        adds: Option<bool>,
        child: Option<ReferenceObject<'a>>,
        index: i32,
    },
    /// The format of what is written in it.
    TextFormat,
    /// Some data is old, given by its [flags](super::option_flags).
    Old(u16),
    /// Something that the mirror does not keep.
    Unkept,
}

/// A change and the object that has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeNotice<'a> {
    pub object: ReferenceObject<'a>,
    pub change: Change<'a>,
}

/// What a change did to the mirror.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// The event does not change anything the mirror stores.
    Ignored,
    /// The application is not registered: it must be registered and its cache loaded.
    ApplicationUnknown,
    /// The object is not in the mirror, or only its path is known.
    ObjectUnknown,
    /// The change was applied to the object.
    Updated(ObjectId),
    /// The event says that something changed without its value, so it is worth asking.
    Stale(ObjectId),
    /// The format exposed by Text on the object changed.
    AttributesTextChanged(ObjectId),
    /// The object was destroyed: it was removed or marked `defunct`.
    DestroyedObject(ObjectId),
    /// The application reported that `GetItems` can now be requested.
    CacheList,
}
