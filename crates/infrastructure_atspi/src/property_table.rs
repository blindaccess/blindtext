//! Mapping between the details of `PropertyChange` and the table data.

use domain::FieldTable;

/// The details the ATK bridge can emit when a table's metadata changes.
#[must_use]
pub fn field_table(detail: &str) -> Option<FieldTable> {
    match detail {
        "accessible-table-caption-object" | "accessible-table-caption" => Some(FieldTable::Title),
        "accessible-table-summary" => Some(FieldTable::Summary),
        "accessible-table-row-header" => Some(FieldTable::HeaderRow),
        "accessible-table-column-header" => Some(FieldTable::HeaderColumn),
        "accessible-table-row-description" => Some(FieldTable::DescriptionRow),
        "accessible-table-column-description" => Some(FieldTable::DescriptionColumn),
        _ => None,
    }
}
