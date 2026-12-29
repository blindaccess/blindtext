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

/// Tells whether the name of a cell leaves out what is written in it: it is empty or only its place.
#[must_use]
pub fn hides_cell_content(name: &str) -> bool {
    name.trim().is_empty() || is_cell_coordinate(name)
}

#[cfg(test)]
mod tests {
    use super::hides_cell_content;

    // Only a name with content of its own is enough to tell a cell.
    #[test]
    fn an_empty_name_and_a_place_hide_the_content() {
        for (name, hides) in [("", true), (" \t", true), ("B7", true), ("Total", false)] {
            assert_eq!(hides_cell_content(name), hides, "{name:?}");
        }
    }
}
