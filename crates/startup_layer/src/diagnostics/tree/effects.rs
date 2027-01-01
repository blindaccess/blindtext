//! Effects of the signals applied to the mirror during the tree diagnostic.

use super::samples::BatchTally;
use crate::diagnostics::output_result::{Output, number};
use crate::diagnostics::texts;
use accessible_mirror::{Effect, Mirror};

/// what the events did to the mirror.
#[derive(Default)]
pub(super) struct Effects {
    updated: usize,
    outdated: usize,
    attributes_text: usize,
    destroyed: usize,
    unknowns: usize,
    ignored_state: usize,
    caches_ready: usize,
    /// Events that a newer one overrode before they were presented.
    pub(super) voided: usize,
    /// events that the filter left out for being from unknown applications.
    pub(super) filtered_items: usize,
    /// The focus batches that the events asked for.
    pub(super) batches: BatchTally,
}

impl Effects {
    pub(super) fn count_items(&mut self, effect: Effect) {
        match effect {
            Effect::Updated(_) => self.updated += 1,
            Effect::Stale(_) => self.outdated += 1,
            Effect::AttributesTextChanged(_) => self.attributes_text += 1,
            Effect::DestroyedObject(_) => self.destroyed += 1,
            Effect::ApplicationUnknown | Effect::ObjectUnknown => {
                self.unknowns += 1;
            }
            Effect::Ignored => self.ignored_state += 1,
            Effect::CacheList => self.caches_ready += 1,
        }
    }

    pub(super) fn dump_contents(
        &self,
        output_result: &mut Output<'_>,
        mirror: &Mirror,
    ) -> std::io::Result<()> {
        output_result.text_line(
            texts::TYPE_MIRROR,
            &[
                ("aplicaciones", number(mirror.applications().count())),
                ("objetos", number(mirror.objects())),
                ("actualizados", number(self.updated)),
                ("desactualizados", number(self.outdated)),
                ("atributos_texto", number(self.attributes_text)),
                ("destruidos", number(self.destroyed)),
                ("desconocidos", number(self.unknowns)),
                ("ignorados", number(self.ignored_state)),
                ("caches_listos", number(self.caches_ready)),
                ("anulados", number(self.voided)),
                ("filtrados", number(self.filtered_items)),
            ],
        )
    }
}

pub(super) fn dump_times(
    output_result: &mut Output<'_>,
    timing_values: &infrastructure_atspi::service::TimesHandlers,
) -> std::io::Result<()> {
    for (handler, time_elapsed) in timing_values.iter() {
        let object_name = name_handler(handler);
        output_result.text_line(
            texts::TYPE_TIME_HANDLER,
            &[
                ("manejador", object_name.into()),
                (
                    "tope_ns",
                    i64::try_from(handler.limit().as_nanos())
                        .unwrap_or(i64::MAX)
                        .into(),
                ),
                (
                    "atendidas",
                    i64::try_from(time_elapsed.attended)
                        .unwrap_or(i64::MAX)
                        .into(),
                ),
                (
                    "excesos",
                    i64::try_from(time_elapsed.excesses)
                        .unwrap_or(i64::MAX)
                        .into(),
                ),
                (
                    "maximo_ns",
                    i64::try_from(time_elapsed.greatest.as_nanos())
                        .unwrap_or(i64::MAX)
                        .into(),
                ),
            ],
        )?;
    }
    Ok(())
}

fn name_handler(handler: infrastructure_atspi::service::HandledSignal) -> &'static str {
    use infrastructure_atspi::service::HandledSignal;
    match handler {
        HandledSignal::Addition => texts::HANDLER_ADDITION,
        HandledSignal::Removal => texts::HANDLER_REMOVAL,
        HandledSignal::Record => texts::HANDLER_RECORD,
        HandledSignal::CacheList => texts::HANDLER_CACHE_LIST,
        HandledSignal::Mirror => texts::HANDLER_MIRROR,
        HandledSignal::Filter => texts::HANDLER_FILTER,
        HandledSignal::Incorporation => texts::HANDLER_INCORPORATION,
        HandledSignal::Reload => texts::HANDLER_RELOAD,
        HandledSignal::Recovery => texts::HANDLER_RECOVERY,
    }
}
