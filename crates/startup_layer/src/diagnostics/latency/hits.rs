//! the mirror hit rate per toolkit, read from the `aciertos_espejo` lines that `diagnostics
//! speak-focus` prints (f06.037): focus events resolved with zero bus round trips over the total.

use std::collections::BTreeMap;

use messages::latency::TYPE_HITS_MIRROR_TOTAL;
use messages::speak_focus::TYPE_HITS_MIRROR;

use crate::diagnostics::text_line::{Data, Format, assemble};

/// the focus events of a toolkit and those resolved without round trips, summed over the whole
/// input.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Count {
    pub focuses: u64,
    pub zero_round_trips: u64,
}

/// which toolkit (or application) and where its name came from.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ObjectGroup {
    pub toolkit: String,
    pub origin_state: String,
}

/// the input's hits, by group.
#[derive(Debug, Default)]
pub struct Hits {
    groups: BTreeMap<ObjectGroup, Count>,
}

impl Hits {
    /// adds a line already read. repeated groups (several runs together) are summed.
    pub fn note(&mut self, object_group: ObjectGroup, focuses: u64, zero_round_trips: u64) {
        let item_count = self.groups.entry(object_group).or_default();
        item_count.focuses = item_count.focuses.saturating_add(focuses);
        item_count.zero_round_trips = item_count
            .zero_round_trips
            .saturating_add(zero_round_trips.min(focuses));
    }

    /// one line per toolkit and the total line.
    #[must_use]
    pub fn line_count(&self, value_format: Format) -> Vec<String> {
        let mut line_count = Vec::new();
        let mut total = Count::default();
        for (object_group, item_count) in &self.groups {
            let [focuses, zero_round_trips, rate] = fields_count(*item_count);
            let data_fields = [
                ("toolkit", Data::from(object_group.toolkit.as_str())),
                ("origen", Data::from(object_group.origin_state.as_str())),
                focuses,
                zero_round_trips,
                rate,
            ];
            line_count.push(assemble(value_format, TYPE_HITS_MIRROR, &data_fields));
            total.focuses = total.focuses.saturating_add(item_count.focuses);
            total.zero_round_trips = total
                .zero_round_trips
                .saturating_add(item_count.zero_round_trips);
        }
        if !self.groups.is_empty() {
            line_count.push(assemble(
                value_format,
                TYPE_HITS_MIRROR_TOTAL,
                &fields_count(total),
            ));
        }
        line_count
    }
}

/// focus events, hits and rate per thousand (integer: 966 is 96.6 %). without focus events there is
/// no rate, and it says 0.
fn fields_count(item_count: Count) -> [(&'static str, Data); 3] {
    // in 128 bits, so two large counters do not saturate before the division
    let rate = (u128::from(item_count.zero_round_trips) * 1000)
        .checked_div(u128::from(item_count.focuses))
        .map_or(0, |rate| u64::try_from(rate).unwrap_or(u64::MAX));
    [
        ("focos", integer(item_count.focuses)),
        ("cero_viajes", integer(item_count.zero_round_trips)),
        ("tasa_por_mil", integer(rate)),
    ]
}

fn integer(input_value: u64) -> Data {
    Data::Number(i64::try_from(input_value).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn object_group(toolkit: &str) -> ObjectGroup {
        ObjectGroup {
            toolkit: toolkit.to_owned(),
            origin_state: "toolkit".to_owned(),
        }
    }

    #[test]
    fn rate_is_per_thousand_with_total_count() {
        let mut hits = Hits::default();
        hits.note(object_group("GTK"), 60, 58);
        hits.note(object_group("Qt"), 3, 1);
        let line_count = hits.line_count(Format::TextContent);
        assert_eq!(
            line_count[0],
            "aciertos_espejo: toolkit=GTK origen=toolkit focos=60 cero_viajes=58 tasa_por_mil=966"
        );
        assert_eq!(
            line_count[1],
            "aciertos_espejo: toolkit=Qt origen=toolkit focos=3 cero_viajes=1 tasa_por_mil=333"
        );
        assert_eq!(
            line_count[2],
            "aciertos_espejo_total: focos=63 cero_viajes=59 tasa_por_mil=936"
        );
    }

    #[test]
    fn repeated_runs_accumulate_but_hits_never_exceed_focuses() {
        let mut hits = Hits::default();
        hits.note(object_group("GTK"), 10, 10);
        hits.note(object_group("GTK"), 10, 99);
        let line_count = hits.line_count(Format::Json);
        assert_eq!(line_count.len(), 2);
        assert!(line_count[0].contains("\"focos\":20,\"cero_viajes\":20,\"tasa_por_mil\":1000"));
    }

    #[test]
    fn no_lines_produce_no_output() {
        let hits = Hits::default();
        assert_eq!(hits.line_count(Format::TextContent).len(), 0);
    }
}
