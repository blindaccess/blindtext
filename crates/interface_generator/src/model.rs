//! Model of a D-Bus interface.

/// Direction of an argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Input,
    Output,
}

/// Argument of a method or a signal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Argument {
    pub object_name: Option<String>,
    pub signature: String,
    pub direction_value: Direction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Method {
    pub object_name: String,
    pub details: Option<String>,
    pub call_arguments: Vec<Argument>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signal {
    pub object_name: String,
    pub details: Option<String>,
    pub call_arguments: Vec<Argument>,
}

/// Access permission of a property.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accesso {
    Reading,
    Writing,
    ReadingWriting,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Property {
    pub object_name: String,
    pub signature: String,
    pub access_path: Accesso,
    pub details: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interface {
    pub object_name: String,
    pub methods: Vec<Method>,
    pub signals: Vec<Signal>,
    pub properties: Vec<Property>,
}

impl Interface {
    /// Total number of members.
    #[must_use]
    pub fn amount_members(&self) -> usize {
        self.methods.len() + self.signals.len() + self.properties.len()
    }
}
