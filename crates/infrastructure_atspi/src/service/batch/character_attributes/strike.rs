//! Whether a line crosses the text out.

use domain::StrikeThrough;

// Read whether a line crosses the text out, in each way that a provider writes it.
pub(super) fn read_strike(input_value: &str) -> StrikeThrough {
    let is_one_of = |names: &[&str]| {
        names
            .iter()
            .any(|name| input_value.eq_ignore_ascii_case(name))
    };
    if is_one_of(&["true", "1", "yes", "solid", "single", "double"]) {
        StrikeThrough::Yes
    } else if is_one_of(&["false", "0", "no", "none", ""]) {
        StrikeThrough::No
    } else {
        StrikeThrough::Unknown
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // Each provider writes the same in its way, and what nobody understands is not a yes.
    #[test]
    fn a_strike_is_only_told_when_it_is_understood() {
        for (value, expected) in [
            ("true", StrikeThrough::Yes),
            ("True", StrikeThrough::Yes),
            ("1", StrikeThrough::Yes),
            ("0", StrikeThrough::No),
            ("False", StrikeThrough::No),
            ("none", StrikeThrough::No),
            ("desconocido", StrikeThrough::Unknown),
        ] {
            assert_eq!(read_strike(value), expected, "{value}");
        }
    }
}
