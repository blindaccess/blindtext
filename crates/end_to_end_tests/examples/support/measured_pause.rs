//! How long a measurement waits between two phrases.

use std::time::Duration;

const USUAL_PAUSE_MS: u64 = 500;
const LONGEST_PAUSE_MS: u64 = 60_000;

/// Reads the pause in milliseconds, or gives the usual one if nobody chose another. Zero, which is a
/// random pause, gives none.
pub(crate) fn measured_pause(argument: Option<&str>) -> Result<Option<Duration>, String> {
    let chosen = argument.map_or(Some(USUAL_PAUSE_MS), |text| text.parse().ok());
    chosen
        .filter(|pause| *pause <= LONGEST_PAUSE_MS)
        .map(|pause| (pause > 0).then(|| Duration::from_millis(pause)))
        .ok_or_else(|| {
            let text = argument.unwrap_or_default();
            format!("the pause goes from 0 to {LONGEST_PAUSE_MS} ms, not {text}")
        })
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn a_pause_is_possible_or_is_refused() {
        let most = u64::MAX.to_string();
        for wrong in ["text", "", "-1", most.as_str()] {
            assert!(measured_pause(Some(wrong)).is_err(), "{wrong}");
        }
        assert_eq!(measured_pause(Some("0")), Ok(None));
        for (argument, expected) in [(None, 500), (Some("20"), 20)] {
            let expected = Duration::from_millis(expected);
            assert_eq!(measured_pause(argument), Ok(Some(expected)));
        }
    }
}
