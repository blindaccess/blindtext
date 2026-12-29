//! Inventory closed by the API; it has no phrases copied by hand.
use domain::{KeyClipCharacter, PunctuationLevel, Role, State};
use messages::{
    LETTERS_PACKAGE_DANIELA, name_symbol, text_role, text_state, text_state_absent_for_role,
    text_state_for_role, write_cardinal, write_character,
};

pub struct Input {
    pub keycode: String,
    pub spoken_text: String,
}
fn add_to_end(rows: &mut Vec<Input>, keycode: String, spoken_text: impl Into<String>) {
    rows.push(Input {
        keycode,
        spoken_text: spoken_text.into(),
    });
}
fn letters(rows: &mut Vec<Input>) -> std::fmt::Result {
    for c in LETTERS_PACKAGE_DANIELA.chars() {
        for letter in std::iter::once(c).chain(c.to_uppercase()) {
            let mut spoken_text = String::new();
            write_character(&mut spoken_text, letter)?;
            add_to_end(
                rows,
                KeyClipCharacter::Letter(letter).to_string(),
                spoken_text,
            );
        }
    }
    Ok(())
}
fn digits_and_signs(rows: &mut Vec<Input>) -> std::fmt::Result {
    for numeral in 0_u8..=9 {
        let mut spoken_text = String::new();
        write_cardinal(i64::from(numeral), &mut spoken_text)?;
        add_to_end(
            rows,
            KeyClipCharacter::Digit(numeral).to_string(),
            spoken_text,
        );
    }
    // All Unicode scalars are queried, without copying the internal catalog.
    for n in 0..=0x0010_ffff {
        if let Some(c) = char::from_u32(n)
            && let Some(spoken_text) = name_symbol(c, PunctuationLevel::Everyone)
        {
            add_to_end(rows, KeyClipCharacter::Sign(c).to_string(), spoken_text);
        }
    }
    Ok(())
}
fn roles(rows: &mut Vec<Input>) {
    for input_value in 0..=130 {
        let role = Role::from_value(input_value);
        if !matches!(role, Role::NoRecognized(_)) {
            add_to_end(rows, format!("rol/{input_value:03}"), text_role(role));
        }
    }
}
fn states(rows: &mut Vec<Input>) {
    for input_value in 0..=43 {
        let Some(current_status) = State::from_value(input_value) else {
            continue;
        };
        if text_state(current_status).is_none() {
            continue;
        }
        for role_value in 0..=130 {
            let role = Role::from_value(role_value);
            if matches!(role, Role::NoRecognized(_)) {
                continue;
            }
            if let Some(spoken_text) = text_state_for_role(current_status, role) {
                add_to_end(
                    rows,
                    format!("estado/presente/{input_value:02}/rol/{role_value:03}"),
                    spoken_text,
                );
            }
        }
    }
    for input_value in 0..=130 {
        let role = Role::from_value(input_value);
        if matches!(role, Role::NoRecognized(_)) {
            continue;
        }
        for current_status in (0..=43).filter_map(State::from_value) {
            if let Some(spoken_text) = text_state_absent_for_role(current_status, role) {
                add_to_end(
                    rows,
                    format!(
                        "estado/ausente/{:02}/rol/{input_value:03}",
                        current_status.item_index()
                    ),
                    spoken_text,
                );
            }
        }
    }
}
pub fn inventory() -> Result<Vec<Input>, std::fmt::Error> {
    let mut rows = Vec::new();
    letters(&mut rows)?;
    digits_and_signs(&mut rows)?;
    roles(&mut rows);
    states(&mut rows);
    Ok(rows)
}

#[cfg(test)]
mod test_suite {
    use super::inventory;

    // Every absence that the catalog can say has its key, also those of a tab and a toggle button.
    #[test]
    fn every_announced_absence_has_a_key() -> Result<(), std::fmt::Error> {
        let rows = inventory()?;
        for keycode in ["estado/ausente/23/rol/037", "estado/ausente/20/rol/062"] {
            assert!(rows.iter().any(|row| row.keycode == keycode), "{keycode}");
        }
        Ok(())
    }
}
