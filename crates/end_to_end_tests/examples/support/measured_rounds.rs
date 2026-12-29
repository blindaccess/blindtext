//! How many phrases a measurement is asked to send.

const USUAL_ROUNDS: usize = 60;
const MOST_ROUNDS: usize = 100_000;

/// Reads the number of rounds, or gives the usual one if nobody chose another. A measurement
/// without rounds measures nothing, so it is not accepted.
pub(crate) fn measured_rounds(argument: Option<&str>) -> Result<usize, String> {
    let Some(text) = argument else {
        return Ok(USUAL_ROUNDS);
    };
    text.parse()
        .ok()
        .filter(|rounds| (1..=MOST_ROUNDS).contains(rounds))
        .ok_or_else(|| format!("the rounds go from 1 to {MOST_ROUNDS}, not {text}"))
}

#[cfg(test)]
mod test_suite {
    use super::{USUAL_ROUNDS, measured_rounds};

    #[test]
    fn a_measurement_needs_a_possible_number_of_rounds() {
        let most = usize::MAX.to_string();
        for wrong in ["0", "text", most.as_str()] {
            assert!(measured_rounds(Some(wrong)).is_err(), "{wrong}");
        }
        assert_eq!(measured_rounds(Some("1")), Ok(1));
        assert_eq!(measured_rounds(None), Ok(USUAL_ROUNDS));
    }
}
