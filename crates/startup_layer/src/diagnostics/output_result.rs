//! standard output with the chosen format, for the Linux diagnostic commands.

use std::io::{StdoutLock, Write as _};

use domain::{State, StateSet};
use infrastructure_atspi::access_path::SummaryDeregistration;
use infrastructure_atspi::service_reconnectable::NoticeBus;
use messages::diagnostics::{name_state, state_unknown};

use crate::diagnostics::text_line::{Data, Format, assemble};
use crate::diagnostics::texts;

/// standard output with the chosen format; each line is flushed when it is written.
pub struct Output<'a> {
    destination: StdoutLock<'a>,
    value_format: Format,
}

impl<'a> Output<'a> {
    /// output over the locked standard input.
    pub const fn new_instance(destination: StdoutLock<'a>, value_format: Format) -> Self {
        Self {
            destination,
            value_format,
        }
    }

    /// the chosen format.
    pub const fn value_format(&self) -> Format {
        self.value_format
    }

    /// writes a line with type and fields.
    ///
    /// # Errors
    /// the write fails.
    pub fn text_line(
        &mut self,
        value_type: &str,
        data_fields: &[(&str, Data)],
    ) -> std::io::Result<()> {
        let spoken_text = assemble(self.value_format, value_type, data_fields);
        self.unprocessed(&spoken_text)
    }

    /// writes an already built line.
    ///
    /// # Errors
    /// the write fails.
    pub fn unprocessed(&mut self, spoken_text: &str) -> std::io::Result<()> {
        writeln!(self.destination, "{spoken_text}")?;
        self.destination.flush()
    }
}

/// a count as a datum of a line.
pub fn number(quantity: usize) -> Data {
    Data::Number(i64::try_from(quantity).unwrap_or(i64::MAX))
}

/// the line that counts the `DeregisterEvent` calls made on exit.
///
/// # Errors
/// the write fails.
pub fn write_deregistration(
    output_result: &mut Output<'_>,
    summary: SummaryDeregistration,
) -> std::io::Result<()> {
    output_result.text_line(
        texts::TYPE_DEREGISTRATION,
        &[
            ("eventos", number(summary.unregistered)),
            ("omitidos", number(summary.skipped_items)),
        ],
    )
}

/// the names of the states present, in the order of their bits.
#[must_use]
pub fn names_of_states(states: StateSet) -> Vec<String> {
    (0..u64::BITS)
        .filter(|item_index| states.contains_index(*item_index))
        .map(|item_index| {
            State::from_value(item_index)
                .map_or_else(|| state_unknown(item_index), |e| name_state(e).to_owned())
        })
        .collect()
}

/// the line of the lost or reconnected bus notice. the voice that announces it belongs to f11.
///
/// # Errors
/// the write fails.
pub fn write_notice_bus(output_result: &mut Output<'_>, notice: NoticeBus) -> std::io::Result<()> {
    let value_type = match notice {
        NoticeBus::Lost => texts::TYPE_BUS_LOST,
        NoticeBus::Reconnected => texts::TYPE_BUS_RECONNECTED,
    };
    output_result.text_line(value_type, &[])
}
