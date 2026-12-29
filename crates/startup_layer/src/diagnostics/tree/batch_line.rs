//! The line of one focus batch, also of the one that failed.

use application_layer::queries::ResultBatch;
use infrastructure_atspi::service::{AtspiServiceConfig, ServiceMirror};

use super::linux::micros;
use super::samples::{BatchFigures, is_sample};
use crate::diagnostics::output_result::{Output, number};
use crate::diagnostics::texts;

/// Asks for the batch of an object and tells what it cost. Gives whether it is a sample.
pub(super) fn print_batch(
    output_result: &mut Output<'_>,
    service: &mut ServiceMirror,
    (bus, file_path): (&str, &str),
    repetition: usize,
) -> Result<bool, Box<dyn std::error::Error>> {
    // The deadline this batch gets: the application's adapted one, or the ceiling without history.
    let deadline = service.latencies().iter().find(|l| l.bus == bus).map_or(
        AtspiServiceConfig::with_environment(None).timeout_batch,
        |latency| latency.timeout_next,
    );
    let mut fields = vec![
        ("objeto", format!("{bus}{file_path}").into()),
        ("repeticion", number(repetition)),
    ];
    let batch = service.batch_focus(bus, file_path);
    let is_useful = batch.as_ref().is_ok_and(is_useful_batch);
    match batch {
        Ok(batch) => {
            let mirror = service.mirror();
            let view = mirror
                .id_of(bus, file_path)
                .and_then(|id| mirror.accessible_object(id));
            let role = view.map_or(-1, |view| i64::from(view.role.input_value()));
            let name = view.and_then(|view| view.object_name).unwrap_or("");
            fields.extend([
                ("rol", role.into()),
                ("nombre", name.into()),
                ("viajes", number(batch.round_trips)),
                ("pedidos", number(batch.requests)),
                ("objetos", number(batch.objects)),
                ("respondidos", number(batch.replies_received)),
                ("errores", number(batch.faults)),
                ("vencio", batch.deadline_elapsed.into()),
                ("completo", batch.complete_item.into()),
                ("us", micros(batch.duration)),
                ("plazo_us", micros(deadline)),
            ]);
        }
        Err(error) => fields.push(("fallo", error.to_string().into())),
    }
    output_result.text_line(texts::TYPE_BATCH, &fields)?;
    Ok(is_useful)
}

// Whether this batch measured something.
fn is_useful_batch(batch: &ResultBatch) -> bool {
    is_sample(BatchFigures {
        replies: batch.replies_received,
        requests: batch.requests,
        complete: batch.complete_item,
        expired: batch.deadline_elapsed,
    })
}
