//! `blindtext diagnostics tree`: builds the local mirror of each application's tree with
//! `Cache.GetItems`, keeps it up to date with the events, and dumps it.
//!
//! used to test f06 against a real session: how much each toolkit's cache carries, whether there is
//! a direct connection, how many round trips a focus change costs, and what the mirror looks like.

#[cfg(target_os = "linux")]
mod accessible_object;
#[cfg(target_os = "linux")]
mod batch_line;
#[cfg(target_os = "linux")]
mod effects;
#[cfg(target_os = "linux")]
mod live;
#[cfg(target_os = "linux")]
mod requests;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod samples;
#[cfg(target_os = "linux")]
mod totals;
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
    use std::error::Error;
    use std::time::Duration;

    use accessible_mirror::LimitsMirror;

    use infrastructure_atspi::access_path::{BusEnvironment, TIMEOUT_DEREGISTRATION};
    use infrastructure_atspi::service::{AtspiServiceConfig, StateDirect, SummaryApplication};
    use infrastructure_atspi::service_reconnectable::{
        OptionsReconnectable, PolicyReconnection, ServiceReconnectable,
    };
    use infrastructure_atspi::straight::VARIABLE_DISABLE_DIRECT;

    use super::live::dump_live;
    use super::requests::{measure_round_trips, simular_focus};
    use super::totals::dump_contents;
    use super::{Outcome, effects::Effects, watch::Watch};
    use crate::diagnostics::output_result::{Output, number, write_deregistration};
    use crate::diagnostics::text_line::{Data, Format};
    use crate::diagnostics::texts;
    use crate::order::TreeOptions;

    /// deadline of each preparation request.
    pub(super) const TIMEOUT_REQUEST: Duration = Duration::from_secs(5);
    /// events waiting in the ring while the main thread works.
    const SLOTS_EVENTS: usize = 4096;
    /// applications that fit in the mirror.
    const APPLICATIONS: usize = 64;

    /// The service with its channel, its reconnection and the bus of the environment.
    pub(super) type Live = ServiceReconnectable<fn() -> BusEnvironment>;

    pub(super) fn execute(options: &TreeOptions) -> Outcome {
        let standard_form = std::io::stdout();
        let format = if options.json {
            Format::Json
        } else {
            Format::TextContent
        };
        let mut output_result = Output::new(standard_form.lock(), format);
        let mut live = open_service(options)?;
        let summaries = live.service().discover()?;
        summaries
            .iter()
            .try_for_each(|summary| print_application(&mut output_result, summary))?;
        measure_requests(&mut output_result, &mut live, &summaries, options)?;
        let effects = follow_events(&mut output_result, &mut live, &summaries, options)?;
        dump_result(&mut output_result, &mut live, options, &effects)?;
        // normal end: the registry is notified, without anything depending on it answering.
        let unregistration = live.close_unregistering(TIMEOUT_DEREGISTRATION)?;
        write_deregistration(&mut output_result, unregistration)?;
        effects.batches.require(texts::NO_BATCH_ANSWERED)
    }

    /// The live trees, if they were asked for, and what the mirror holds.
    fn dump_result(
        output_result: &mut Output<'_>,
        live: &mut Live,
        options: &TreeOptions,
        effects: &Effects,
    ) -> Outcome {
        if options.live {
            dump_live(output_result, live.service(), options)?;
        }
        dump_contents(output_result, live.service_ref(), options.greatest, effects)
    }

    fn measure_requests(
        output_result: &mut Output<'_>,
        live: &mut Live,
        summaries: &[SummaryApplication],
        options: &TreeOptions,
    ) -> Outcome {
        options.round_trips.map_or(Ok(()), |quantity| {
            measure_round_trips(output_result, live.service(), summaries, quantity)
        })
    }

    /// The service with the limits and the connections that the command asks for.
    fn open_service(options: &TreeOptions) -> Result<Live, Box<dyn Error>> {
        let disable = if options.without_direct {
            Some("1".to_owned())
        } else {
            std::env::var(VARIABLE_DISABLE_DIRECT).ok()
        };
        let live = ServiceReconnectable::open_resource(
            BusEnvironment::of_process as fn() -> BusEnvironment,
            OptionsReconnectable {
                slots_channel: SLOTS_EVENTS,
                timeout_connection: TIMEOUT_REQUEST,
                limits: LimitsMirror {
                    applications: APPLICATIONS,
                    objects_per_application: options.limit_objects,
                    bytes_arena: options.limit_arena,
                },
                configuration: AtspiServiceConfig::with_environment(disable.as_deref()),
                policy: PolicyReconnection::default(),
                require_record: true,
            },
        )?;
        Ok(live)
    }

    /// Watches the events for the time asked for, with the simulated focus in the middle.
    fn follow_events(
        output_result: &mut Output<'_>,
        live: &mut Live,
        summaries: &[SummaryApplication],
        options: &TreeOptions,
    ) -> Result<Effects, Box<dyn Error>> {
        let mut effects = Effects::default();
        let mut unknowns = options.batch_unknowns;
        if options.simular_focus > 0 {
            if options.delay_focus > 0 {
                let before = Watch {
                    seconds: options.delay_focus,
                    focus: false,
                };
                before.apply(output_result, live, &mut unknowns, &mut effects)?;
            }
            simular_focus(
                output_result,
                live.service(),
                summaries,
                options.simular_focus,
            )?;
        }
        let watch = Watch {
            seconds: options.seconds,
            focus: options.navigation_target,
        };
        watch.apply(output_result, live, &mut unknowns, &mut effects)?;
        Ok(effects)
    }

    fn print_application(output_result: &mut Output<'_>, summary: &SummaryApplication) -> Outcome {
        let (straight, detail) = match &summary.straight {
            StateDirect::Open => ("abierta", String::new()),
            StateDirect::Without(reason_code) => ("sin", reason_code.to_string()),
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

    /// A duration in whole microseconds.
    pub(super) fn micros(duration: Duration) -> Data {
        Data::Number(i64::try_from(duration.as_micros()).unwrap_or(i64::MAX))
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
