//! What the reader reports about the system on request: battery and usage (f20.029).

/// Whether the battery is charging, discharging or full.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Charging {
    Charging,
    Discharging,
    Full,
    /// Plugged in and kept below full, for example by a charge limit.
    Held,
    /// The system does not know it.
    Unknown,
}

/// The charge of all the batteries of the computer together.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BatteryLevel {
    /// de 0 a 100.
    pub percent: u8,
    pub charging: Charging,
    /// Another battery could not be read, so these are not all of them.
    pub is_partial: bool,
}

/// The processor load and the memory in use.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SystemUsage {
    /// The load average of the last minute, in hundredths.
    pub load_hundredths: u32,
    /// Memory in use, from 0 to 100.
    pub memory_percent: u8,
}
