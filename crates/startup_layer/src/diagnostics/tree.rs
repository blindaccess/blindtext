//! `blindtext diagnostico arbol`: builds the local mirror of each application's tree with
//! `Cache.GetItems`, keeps it up to date with the events, and dumps it.
//!
//! used to test f06 against a real session: how much each toolkit's cache carries, whether there is
//! a direct connection, how many round trips a focus change costs, and what the mirror looks like.

#[cfg(target_os = "linux")]
mod accessible_object;
#[cfg(target_os = "linux")]
mod effects;
#[cfg(target_os = "linux")]
mod watch;

use std::error::Error;

use crate::order::TreeOptions;

type Outcome = Result<(), Box<dyn Error>>;

/// runs the command.
///
/// # Errors
/// could not connect to the accessibility bus or the preparation failed.
pub fn execute(options: &TreeOptions) -> Outcome {
    #[cfg(target_os = "linux")]
    {
        linux::execute(options)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = options;
        Err(crate::diagnostics::texts::ONLY_LINUX.into())
    }
}

/// minimum, median, 99th percentile and maximum of a list of durations in microseconds, sorted by
/// this function. the percentile p takes the position ⌈(n-1)·p/100⌉ of the sorted samples. `None`
/// if there are no samples.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn percentiles(mut micros: Vec<u64>) -> Option<[u64; 4]> {
    micros.sort_unstable();
    let last_entry = micros.len().checked_sub(1)?;
    let en = |fraction_hundredths: usize| {
        let item_position = last_entry.saturating_mul(fraction_hundredths).div_ceil(100);
        micros
            .get(item_position.min(last_entry))
            .copied()
            .unwrap_or(0)
    };
    Some([en(0), en(50), en(99), en(100)])
}

#[cfg(target_os = "linux")]
mod linux {
    use std::time::Duration;

    use std::collections::HashSet;

    use domain::{Role, allows_simular_focus};
    use infrastructure_atspi::access_path::{BusEnvironment, TIMEOUT_DEREGISTRATION};
    use infrastructure_atspi::mirror::LimitsMirror;
    use infrastructure_atspi::mirror::table::TableApplication;
    use infrastructure_atspi::service::{
        AtspiServiceConfig, ServiceMirror, StateDirect, SummaryApplication,
    };
    use infrastructure_atspi::service_reconnectable::{
        OptionsReconnectable, PolicyReconnection, ServiceReconnectable,
    };
    use infrastructure_atspi::straight::VARIABLE_DISABLE_DIRECT;
    use infrastructure_atspi::traversal_live::{
        EndTraversal, LimitsTraversal, NodeLive, Traversal, traverse_application,
    };
    use messages::text_role;

    use super::{
        Outcome, accessible_object::fields_object, effects::Effects, percentiles, watch::Watch,
    };
    use crate::diagnostics::output_result::{
        Output, names_of_states, number, write_deregistration,
    };
    use crate::diagnostics::text_line::{Data, Format};
    use crate::diagnostics::texts;
    use crate::order::TreeOptions;

    /// deadline of each preparation request.
    const TIMEOUT_REQUEST: Duration = Duration::from_secs(5);
    /// events waiting in the ring while the main thread works.
    const SLOTS_EVENTS: usize = 4096;
    /// applications that fit in the mirror.
    const APPLICATIONS: usize = 64;
    /// total time spent on an application's live tree.
    const TIMEOUT_TRAVERSAL: Duration = Duration::from_secs(30);

    /// The service with its channel, its reconnection and the bus of the environment.
    pub(super) type Live = ServiceReconnectable<fn() -> BusEnvironment>;

    pub(super) fn execute(options: &TreeOptions) -> Outcome {
        let standard_form = std::io::stdout();
        let mut output_result = Output::new_instance(
            standard_form.lock(),
            if options.json {
                Format::Json
            } else {
                Format::TextContent
            },
        );
        let disable = if options.without_direct {
            Some("1".to_owned())
        } else {
            std::env::var(VARIABLE_DISABLE_DIRECT).ok()
        };
        let limits = LimitsMirror {
            applications: APPLICATIONS,
            objects_per_application: options.limit_objects,
            bytes_arena: options.limit_arena,
        };
        let mut live = ServiceReconnectable::open_resource(
            BusEnvironment::of_process as fn() -> BusEnvironment,
            OptionsReconnectable {
                slots_channel: SLOTS_EVENTS,
                timeout_connection: TIMEOUT_REQUEST,
                limits,
                configuration: AtspiServiceConfig::with_environment(disable.as_deref()),
                policy: PolicyReconnection::default(),
                require_record: true,
            },
        )?;
        let summaries = live.service().discover()?;
        for summary in &summaries {
            print_application(&mut output_result, summary)?;
        }
        if let Some(quantity) = options.round_trips {
            measure_round_trips(&mut output_result, live.service(), &summaries, quantity)?;
        }
        let mut effects = Effects::default();
        let mut unknowns = options.batch_unknowns;
        if options.simular_focus > 0 {
            if options.delay_focus > 0 {
                let before = Watch {
                    seconds: options.delay_focus,
                    focus: false,
                };
                before.apply(&mut output_result, &mut live, &mut unknowns, &mut effects)?;
            }
            simular_focus(
                &mut output_result,
                live.service(),
                &summaries,
                options.simular_focus,
            )?;
        }
        let watch = Watch {
            seconds: options.seconds,
            focus: options.navigation_target,
        };
        watch.apply(&mut output_result, &mut live, &mut unknowns, &mut effects)?;
        if options.live {
            dump_live(&mut output_result, live.service(), options)?;
        }
        dump_contents(
            &mut output_result,
            live.service_ref(),
            options.greatest,
            &effects,
        )?;
        // normal end: the registry is notified, without anything depending on it answering.
        let unregistration = live.close_unregistering(TIMEOUT_DEREGISTRATION)?;
        write_deregistration(&mut output_result, unregistration)?;
        Ok(())
    }

    /// Compares the live tree of each application with the mirror.
    fn dump_live(
        output_result: &mut Output<'_>,
        service: &mut ServiceMirror,
        options: &TreeOptions,
    ) -> Outcome {
        let buses: Vec<String> = service
            .mirror()
            .applications()
            .map(|(_, bus)| bus.to_owned())
            .collect();
        let limits = LimitsTraversal {
            depth: options.depth,
            limit_nodes: options.limit_nodes,
            timeout_total: TIMEOUT_TRAVERSAL,
        };
        for bus in buses {
            let traversal = traverse_application(service, &bus, limits, TIMEOUT_REQUEST);
            print_traversal(output_result, service, &bus, &traversal)?;
        }
        Ok(())
    }

    /// first the summary and the comparison with the mirror, then one node per line.
    fn print_traversal(
        output_result: &mut Output<'_>,
        service: &ServiceMirror,
        bus: &str,
        traversal: &Traversal,
    ) -> Outcome {
        output_result.text_line(
            texts::TYPE_TRAVERSAL,
            &[
                ("bus", bus.into()),
                ("fin", traversal.end_point.lexical_item().into()),
                ("nodos", number(traversal.nodes.len())),
                ("podados", number(traversal.pruned)),
                ("repetidos", number(traversal.reiterated_items)),
            ],
        )?;
        if traversal.end_point != EndTraversal::Omitted {
            print_comparison(output_result, service, bus, traversal)?;
        }
        for node in &traversal.nodes {
            output_result.text_line(texts::TYPE_NODE, &fields_node(node))?;
        }
        Ok(())
    }

    /// counts the live tree's objects against the mirror's. the difference is only valid as a test
    /// if the walk was complete (`valido`): a truncated one always sees fewer.
    fn print_comparison(
        output_result: &mut Output<'_>,
        service: &ServiceMirror,
        bus: &str,
        traversal: &Traversal,
    ) -> Outcome {
        let mirror = service.mirror();
        let living: HashSet<(&str, &str)> = traversal
            .nodes
            .iter()
            .map(|n| (n.reference.bus.as_str(), n.reference.file_path.as_str()))
            .collect();
        let only_live = living
            .iter()
            .filter(|(b, r)| mirror.id_de(b, r).is_none())
            .count();
        let (in_mirror, only_mirror) =
            mirror
                .application_layer(bus)
                .map_or((0, 0), |application_layer| {
                    let total = mirror
                        .table(application_layer)
                        .map_or(0, TableApplication::occupied_items);
                    let only = mirror
                        .objects_of(application_layer)
                        .filter(|view| {
                            mirror
                                .reference(view.id)
                                .is_some_and(|reference| !living.contains(&reference))
                        })
                        .count();
                    (total, only)
                });
        let difference = i64::try_from(traversal.nodes.len()).unwrap_or(i64::MAX)
            - i64::try_from(in_mirror).unwrap_or(i64::MAX);
        output_result.text_line(
            texts::TYPE_COMPARISON,
            &[
                ("bus", bus.into()),
                ("vivos", number(traversal.nodes.len())),
                ("espejo", number(in_mirror)),
                ("diferencia", difference.into()),
                ("solo_vivo", number(only_live)),
                ("solo_espejo", number(only_mirror)),
                (
                    "valido",
                    (traversal.end_point == EndTraversal::CompleteItem).into(),
                ),
            ],
        )?;
        Ok(())
    }

    fn fields_node(node: &NodeLive) -> Vec<(&'static str, Data)> {
        let index_card = &node.index_card;
        let role = index_card.role.map_or_else(String::new, |input_value| {
            text_role(Role::from_value(input_value)).to_owned()
        });
        let states = index_card
            .states
            .map_or_else(String::new, |e| names_of_states(e).join(","));
        vec![
            ("nivel", number(node.tier)),
            ("rol", role.into()),
            (
                "nombre",
                index_card.object_name.clone().unwrap_or_default().into(),
            ),
            (
                "hijos",
                index_card.children_declared.map_or(-1, i64::from).into(),
            ),
            (
                "listados",
                index_card
                    .children
                    .as_ref()
                    .map_or(-1, |h| i64::try_from(h.len()).unwrap_or(i64::MAX))
                    .into(),
            ),
            ("estados", states.into()),
            ("error", index_card.with_error.into()),
            (
                "objeto",
                format!("{}{}", node.reference.bus, node.reference.file_path).into(),
            ),
        ]
    }

    fn print_application(output_result: &mut Output<'_>, summary: &SummaryApplication) -> Outcome {
        let (straight, detail) = match &summary.straight {
            StateDirect::Open => ("abierta", String::new()),
            StateDirect::Sin(reason_code) => ("sin", reason_code.to_string()),
            StateDirect::Failure(reason_code) => ("fallo", reason_code.clone()),
            StateDirect::WithoutResponse(reason_code) => ("sin_respuesta", reason_code.clone()),
        };
        let mut data_fields: Vec<(&str, Data)> = vec![
            ("bus", summary.bus.as_str().into()),
            (
                "toolkit",
                summary
                    .project_data
                    .name_toolkit
                    .clone()
                    .unwrap_or_default()
                    .into(),
            ),
            (
                "version_toolkit",
                summary
                    .project_data
                    .version_toolkit
                    .clone()
                    .unwrap_or_default()
                    .into(),
            ),
            ("directa", straight.into()),
            ("detalle_directa", detail.into()),
            ("excedida", summary.over_threshold.into()),
        ];
        match &summary.loading {
            Ok(report) => {
                data_fields.push(("cargados", number(report.summary.imported)));
                data_fields.push(("ajenos", number(report.summary.foreign)));
                data_fields.push(("invalidos", number(report.summary.malformed_state)));
                data_fields.push(("cortada", report.summary.cut_operation.into()));
                data_fields.push(("bytes_items", number(report.bytes)));
                data_fields.push((
                    "formato",
                    format!("{:?}", report.value_format).to_lowercase().into(),
                ));
                data_fields.push(("carga_us", micros(report.duration)));
            }
            Err(error) => data_fields.push(("error", error.as_str().into())),
        }
        output_result.text_line(texts::TYPE_APPLICATION, &data_fields)?;
        Ok(())
    }

    fn measure_round_trips(
        output_result: &mut Output<'_>,
        service: &mut ServiceMirror,
        summaries: &[SummaryApplication],
        quantity: usize,
    ) -> Outcome {
        const ROOT: &str = "/org/a11y/atspi/accessible/root";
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
                let [minimum, middle_value, p99, greatest] =
                    percentiles(micros).unwrap_or_default();
                output_result.text_line(
                    texts::TYPE_ROUND_TRIPS,
                    &[
                        ("bus", summary.bus.as_str().into()),
                        ("camino", object_name.into()),
                        ("viajes", number(quantity)),
                        (
                            "minimo_us",
                            Data::Number(i64::try_from(minimum).unwrap_or(i64::MAX)),
                        ),
                        (
                            "mediana_us",
                            Data::Number(i64::try_from(middle_value).unwrap_or(i64::MAX)),
                        ),
                        (
                            "p99_us",
                            Data::Number(i64::try_from(p99).unwrap_or(i64::MAX)),
                        ),
                        (
                            "maximo_us",
                            Data::Number(i64::try_from(greatest).unwrap_or(i64::MAX)),
                        ),
                    ],
                )?;
            }
        }
        Ok(())
    }

    /// the focus batch of the first focusable objects available on screen, twice each.
    fn simular_focus(
        output_result: &mut Output<'_>,
        service: &mut ServiceMirror,
        summaries: &[SummaryApplication],
        quantity: usize,
    ) -> Outcome {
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
                    print_batch(output_result, service, &summary.bus, &file_path, repetition)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn print_batch(
        output_result: &mut Output<'_>,
        service: &mut ServiceMirror,
        bus: &str,
        file_path: &str,
        repetition: usize,
    ) -> Outcome {
        // The deadline this batch gets: the application's adapted one, or the ceiling without history.
        let deadline = service.latencies().iter().find(|l| l.bus == bus).map_or(
            AtspiServiceConfig::with_environment(None).timeout_batch,
            |latency| latency.timeout_next,
        );
        let Ok(batch) = service.batch_focus(bus, file_path) else {
            return Ok(());
        };
        let view = service
            .mirror()
            .id_de(bus, file_path)
            .and_then(|id| service.mirror().accessible_object(id));
        output_result.text_line(
            texts::TYPE_BATCH,
            &[
                ("objeto", format!("{bus}{file_path}").into()),
                ("repeticion", number(repetition)),
                (
                    "rol",
                    view.map_or(-1, |v| i64::from(v.role.input_value())).into(),
                ),
                (
                    "nombre",
                    view.and_then(|v| v.object_name).unwrap_or("").into(),
                ),
                ("viajes", number(batch.round_trips)),
                ("pedidos", number(batch.requests)),
                ("objetos", number(batch.objects)),
                ("respondidos", number(batch.replies_received)),
                ("errores", number(batch.faults)),
                ("vencio", batch.deadline_elapsed.into()),
                ("completo", batch.complete_item.into()),
                ("us", micros(batch.duration)),
                ("plazo_us", micros(deadline)),
            ],
        )?;
        Ok(())
    }

    fn dump_contents(
        output_result: &mut Output<'_>,
        service: &ServiceMirror,
        greatest: usize,
        effects: &Effects,
    ) -> Outcome {
        let mirror = service.mirror();
        for (application_layer, bus) in mirror.applications() {
            let Some(table) = mirror.table(application_layer) else {
                continue;
            };
            let summary_statistics = table.summary_statistics();
            output_result.text_line(
                texts::TYPE_MIRROR_APPLICATION,
                &[
                    ("bus", bus.into()),
                    ("objetos", number(table.occupied_items())),
                    ("capacidad", number(table.buffer_capacity())),
                    ("arena_vivos", number(table.arena().living())),
                    ("arena_ocupados", number(table.arena().in_use())),
                    ("arena_tope", number(table.arena().limit())),
                    ("expulsiones", integer(summary_statistics.evictions)),
                    ("compactaciones", integer(summary_statistics.compactions)),
                    ("directa", service.has_direct(bus).into()),
                ],
            )?;
            for view in mirror.objects_of(application_layer).take(greatest) {
                let (_, file_path) = mirror.reference(view.id).unwrap_or(("", ""));
                output_result
                    .text_line(texts::TYPE_OBJECT, &fields_object(&view, bus, file_path))?;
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

    /// A duration in whole microseconds.
    fn micros(duration: Duration) -> Data {
        Data::Number(i64::try_from(duration.as_micros()).unwrap_or(i64::MAX))
    }

    fn dump_totals(
        output_result: &mut Output<'_>,
        service: &ServiceMirror,
        effects: &Effects,
    ) -> Outcome {
        effects.dump_contents(output_result, service.mirror())?;
        let e = service.summary_statistics();
        super::effects::dump_times(output_result, &e.timing_values)?;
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
        let (rss, peak) = memory_of_process();
        output_result.text_line(
            texts::TYPE_PROCESS,
            &[("rss_kib", integer(rss)), ("pico_kib", integer(peak))],
        )?;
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
}

#[cfg(test)]
mod test_suite {
    use super::percentiles;

    #[test]
    fn percentiles_report_minimum_median_p99_and_maximum() {
        let samples: Vec<u64> = (1..=100).rev().collect();
        // positions 0, ⌈49.5⌉ = 50, ⌈98.01⌉ = 99 and 99 of the 100 sorted samples
        assert_eq!(percentiles(samples), Some([1, 51, 100, 100]));
        assert_eq!(percentiles(vec![7]), Some([7, 7, 7, 7]));
        assert_eq!(percentiles(Vec::new()), None);
    }
}
