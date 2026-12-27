//! Names that a table gives to its cells.

/// Distinguishes spreadsheet cell names from label texts like «Año 2026».
#[must_use]
pub fn is_cell_coordinate(name: &str) -> bool {
    let name = name.trim();
    let letters = name.bytes().take_while(u8::is_ascii_uppercase).count();
    let (column, row) = name.split_at(letters);
    !column.is_empty()
        && row
            .as_bytes()
            .first()
            .is_some_and(|digit| matches!(digit, b'1'..=b'9'))
        && row.bytes().all(|digit| digit.is_ascii_digit())
}
