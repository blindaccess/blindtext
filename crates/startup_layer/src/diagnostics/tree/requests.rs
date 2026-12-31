//! How long the requests take: round trips to each application, and batches of a focus.

use domain::allows_simular_focus;
use infrastructure_atspi::service::{ServiceMirror, SummaryApplication};

use super::batch_line::print_batch;
use super::samples::require_samples;
use super::{Outcome, percentiles};
use crate::diagnostics::output_result::{Output, number};
use crate::diagnostics::text_line::Data;
use crate::diagnostics::texts;

pub(super) fn measure_round_trips(
    output_result: &mut Output<'_>,
    service: &mut ServiceMirror,
    summaries: &[SummaryApplication],
    quantity: usize,
) -> Outcome {
    const ROOT: &str = "/org/a11y/atspi/accessible/root";
    let mut measured = 0;
    for summary in summaries.iter().filter(|r| r.loading.is_ok()) {
        let mut paths = vec![("bus", false)];
        if service.has_direct(&summary.bus) {
            paths.push(("directa", true));
        }
        for (object_name, per_direct) in paths {
            // a warm-up round trip: the first call pays the application's startup
            let _ = service.measure_round_trips(&summary.bus, ROOT, 1, per_direct);
            let durations =
                service.measure_round_trips(&summary.bus, ROOT, quantity, per_direct)?;
            let micros = durations
                .iter()
                .map(|d| u64::try_from(d.as_micros()).unwrap_or(u64::MAX))
                .collect();
            let [minimum, middle_value, p99, greatest] = percentiles(micros).unwrap_or_default();
            output_result.text_line(
                texts::TYPE_ROUND_TRIPS,
                &[
                    ("bus", summary.bus.as_str().into()),
                    ("camino", object_name.into()),
                    ("viajes", number(quantity)),
                    ("minimo_us", microseconds(minimum)),
                    ("mediana_us", microseconds(middle_value)),
                    ("p99_us", microseconds(p99)),
                    ("maximo_us", microseconds(greatest)),
                ],
            )?;
            measured += 1;
        }
    }
    require_samples(measured, &format!("{}: 0", texts::TYPE_ROUND_TRIPS))
}

fn microseconds(figure: u64) -> Data {
    Data::Number(i64::try_from(figure).unwrap_or(i64::MAX))
}

/// the focus batch of the first focusable objects available on screen, twice each.
pub(super) fn simular_focus(
    output_result: &mut Output<'_>,
    service: &mut ServiceMirror,
    summaries: &[SummaryApplication],
    quantity: usize,
) -> Outcome {
    let mut sampled = 0;
    for summary in summaries.iter().filter(|r| r.loading.is_ok()) {
        let objectives: Vec<String> = {
            let mirror = service.mirror();
            let Some(application_layer) = mirror.application_layer(&summary.bus) else {
                continue;
            };
            mirror
                .objects_of(application_layer)
                .filter(|view| allows_simular_focus(view.states))
                .filter_map(|view| {
                    mirror
                        .reference(view.id)
                        .map(|(_, file_path)| file_path.to_owned())
                })
                .take(quantity)
                .collect()
        };
        for file_path in objectives {
            for repetition in 1..=2 {
                sampled += usize::from(print_batch(
                    output_result,
                    service,
                    (&summary.bus, &file_path),
                    repetition,
                )?);
            }
        }
    }
    require_samples(sampled, texts::NO_BATCH_ANSWERED)
}
