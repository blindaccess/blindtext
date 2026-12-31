//! What the mirror holds and the counters of the service, at the end of the diagnostic.

use infrastructure_atspi::service::ServiceMirror;

use super::Outcome;
use super::accessible_object::fields_object;
use super::effects::{Effects, dump_times};
use super::linux::micros;
use crate::diagnostics::output_result::{Output, number};
use crate::diagnostics::text_line::Data;
use crate::diagnostics::texts;

/// Each application with its first objects, and the totals.
pub(super) fn dump_contents(
    output_result: &mut Output<'_>,
    service: &ServiceMirror,
    greatest: usize,
    effects: &Effects,
) -> Outcome {
    let mirror = service.mirror();
    for (application_layer, bus) in mirror.applications() {
        let Some(usage) = mirror.usage(application_layer) else {
            continue;
        };
        output_result.text_line(
            texts::TYPE_MIRROR_APPLICATION,
            &[
                ("bus", bus.into()),
                ("objetos", number(usage.objects)),
                ("capacidad", number(usage.capacity)),
                ("arena_vivos", number(usage.living_text)),
                ("arena_ocupados", number(usage.written_text)),
                ("arena_tope", number(usage.text_limit)),
                ("expulsiones", integer(usage.evictions)),
                ("compactaciones", integer(usage.compactions)),
                ("directa", service.has_direct(bus).into()),
            ],
        )?;
        for view in mirror.objects_of(application_layer).take(greatest) {
            let (_, file_path) = mirror.reference(view.id).unwrap_or(("", ""));
            output_result.text_line(texts::TYPE_OBJECT, &fields_object(&view, bus, file_path))?;
        }
    }
    dump_totals(output_result, service, effects)
}

/// resident memory and peak of the process in KiB, from `/proc/self/status`; zero if not read.
fn memory_of_process() -> (u64, u64) {
    let current_status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let kib = |keycode: &str| {
        current_status
            .lines()
            .find_map(|text_line| text_line.strip_prefix(keycode))
            .and_then(|remainder| remainder.split_whitespace().next())
            .and_then(|number| number.parse::<u64>().ok())
            .unwrap_or(0)
    };
    (kib("VmRSS:"), kib("VmHWM:"))
}

fn integer(input_value: u64) -> Data {
    Data::Number(i64::try_from(input_value).unwrap_or(i64::MAX))
}

fn dump_totals(
    output_result: &mut Output<'_>,
    service: &ServiceMirror,
    effects: &Effects,
) -> Outcome {
    effects.dump_contents(output_result, service.mirror())?;
    let e = service.summary_statistics();
    dump_times(output_result, &e.timing_values)?;
    output_result.text_line(
        texts::TYPE_SERVICE,
        &[
            ("cargas", i64::from(e.load_counts).into()),
            ("excedidas", i64::from(e.exceeded_limits).into()),
            ("items_maximo", number(e.items_maximum)),
            ("lotes", i64::from(e.lots).into()),
            ("viajes", i64::from(e.round_trips).into()),
            ("directas_abiertas", i64::from(e.direct_open).into()),
            ("directas_cerradas", i64::from(e.direct_closed).into()),
            (
                "aplicaciones_retiradas",
                i64::from(e.applications_removed).into(),
            ),
            ("eventos_filtrados", i64::from(e.events_filtered).into()),
            ("altas_escritorio", i64::from(e.additions_desktop).into()),
            ("registro_disponible", i64::from(e.record_available).into()),
            ("reregistros", i64::from(e.repeated_registrations).into()),
            (
                "reregistros_fallidos",
                i64::from(e.registrations_failed).into(),
            ),
            ("bajas_escritorio", i64::from(e.removals_desktop).into()),
            ("bajas_dueno", i64::from(e.removals_owner).into()),
            ("sin_cache", number(service.without_cache().len())),
            (
                "marcadas_sin_respuesta",
                i64::from(e.marked_without_response).into(),
            ),
            ("recuperadas", i64::from(e.restored_items).into()),
            ("bus_perdidos", i64::from(e.lost_buses).into()),
            ("bus_reconectados", i64::from(e.reconnected_buses).into()),
            (
                "reconexiones_fallidas",
                i64::from(e.reconnections_failed).into(),
            ),
            ("omitidas", number(service.applications_omitted().count())),
        ],
    )?;
    dump_process(output_result)?;
    dump_slow_applications(output_result, service)
}

fn dump_process(output_result: &mut Output<'_>) -> Outcome {
    let (rss, peak) = memory_of_process();
    output_result.text_line(
        texts::TYPE_PROCESS,
        &[("rss_kib", integer(rss)), ("pico_kib", integer(peak))],
    )?;
    Ok(())
}

fn dump_slow_applications(output_result: &mut Output<'_>, service: &ServiceMirror) -> Outcome {
    for slow_response in service.applications_slow() {
        output_result.text_line(
            texts::TYPE_SLOW,
            &[
                ("bus", slow_response.bus.as_str().into()),
                ("lotes", i64::from(slow_response.lots).into()),
                ("lentos", i64::from(slow_response.sluggish_items).into()),
                ("vencidos", i64::from(slow_response.expired_items).into()),
                ("salteados", i64::from(slow_response.skipped_cases).into()),
                ("sin_respuesta", slow_response.without_response().into()),
                ("recuperaciones", i64::from(slow_response.recoveries).into()),
                ("peor_us", micros(slow_response.worse)),
            ],
        )?;
    }
    Ok(())
}
