use std::error::Error;
use std::io;
use std::time::Duration;

use application_layer::AudioOutput;

type Outcome = Result<(), Box<dyn Error>>;

// The caller keeps the borrowed PCM until accepting the last suffix or aborting.
pub(super) fn output_all<S: AudioOutput>(
    output_result: &mut S,
    mut pcm: &[f32],
    mut inspect_state: impl FnMut() -> Outcome,
    mut progressed: impl FnMut(),
) -> Outcome
where
    S::Error: Error + 'static,
{
    while !pcm.is_empty() {
        inspect_state()?;
        let quantity = output_result.author(pcm)?;
        pcm = pcm
            .get(quantity..)
            .ok_or_else(|| io::Error::other("piper.sonda_aceptacion_excedida"))?;
        // only what was accepted gives more time
        if quantity == 0 {
            std::thread::sleep(Duration::from_millis(1));
        } else {
            progressed();
        }
    }
    Ok(())
}

// PipeWire reports seconds per frame as a fraction.
pub(super) fn check_clock(numerator: u32, denominator: u32) -> io::Result<()> {
    const FREQUENCY_GRAPH_HZ: u64 = 48_000;
    if numerator == 0 || u64::from(denominator) != u64::from(numerator) * FREQUENCY_GRAPH_HZ {
        return Err(io::Error::other(format!(
            "piper.sonda_reloj_grafo_inesperado: {denominator}/{numerator} Hz"
        )));
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;
    use std::cell::Cell;
    use std::collections::VecDeque;

    #[test]
    fn requires_clock_equivalent_to_48000_hz() {
        assert!(check_clock(1, 48_000).is_ok());
        assert!(check_clock(2, 96_000).is_ok());
        assert!(check_clock(0, 0).is_err());
        assert!(check_clock(1, 22_050).is_err());
        assert!(check_clock(1, 1_000_000_000).is_err());
    }

    struct OutputTest {
        responses: VecDeque<io::Result<usize>>,
        received_items: Vec<f32>,
    }

    impl AudioOutput for OutputTest {
        type Error = io::Error;

        fn author(&mut self, pcm: &[f32]) -> io::Result<usize> {
            let quantity = self.responses.pop_front().unwrap()?;
            self.received_items.extend_from_slice(&pcm[..quantity]);
            Ok(quantity)
        }

        fn cut_off(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn sends_suffix_after_partial_and_zero_acceptance() {
        let pcm = [0.125, 0.25, 0.5, 1.0];
        let mut output_result = OutputTest {
            responses: [Ok(2), Ok(0), Ok(2)].into(),
            received_items: Vec::new(),
        };
        output_all(&mut output_result, &pcm, || Ok(()), || ()).unwrap();
        assert_eq!(output_result.received_items, pcm);
    }

    #[test]
    fn no_retry_after_failure_once_prefix_is_accepted() {
        let mut output_result = OutputTest {
            responses: [Ok(2), Err(io::Error::other("fallo de salida")), Ok(2)].into(),
            received_items: Vec::new(),
        };
        let outcome = output_all(
            &mut output_result,
            &[0.125, 0.25, 0.5, 1.0],
            || Ok(()),
            || (),
        );
        assert!(outcome.is_err());
        assert_eq!(output_result.received_items, [0.125, 0.25]);
        assert_eq!(output_result.responses.len(), 1);
    }

    #[test]
    fn after_zero_checks_deadline_before_writing_again() {
        let mut output_result = OutputTest {
            responses: [Ok(0), Ok(1)].into(),
            received_items: Vec::new(),
        };
        let mut first_review = true;
        let outcome = output_all(
            &mut output_result,
            &[1.0],
            || {
                if std::mem::take(&mut first_review) {
                    Ok(())
                } else {
                    Err(io::Error::other("plazo vencido").into())
                }
            },
            || (),
        );
        assert!(outcome.is_err());
        assert_eq!(output_result.received_items, [] as [f32; 0]);
        assert_eq!(output_result.responses.len(), 1);
    }

    // A segment that goes in by parts keeps its time, and one that stops going in loses it.
    #[test]
    fn partial_acceptance_renews_the_deadline() {
        for (accepted, succeeds) in [(vec![1; 4], true), (vec![1, 0, 0, 0, 3], false)] {
            let mut output_result = OutputTest {
                responses: accepted.into_iter().map(Ok).collect(),
                received_items: Vec::new(),
            };
            // each look at the state is two seconds after the previous one, with five of patience
            let (clock, upper_bound) = (Cell::new(0_u32), Cell::new(5));
            let outcome = output_all(
                &mut output_result,
                &[0.5; 4],
                || {
                    clock.set(clock.get() + 2);
                    if clock.get() > upper_bound.get() {
                        return Err(io::Error::other("plazo vencido").into());
                    }
                    Ok(())
                },
                || upper_bound.set(clock.get() + 5),
            );
            assert_eq!(outcome.is_ok(), succeeds);
        }
    }
}
