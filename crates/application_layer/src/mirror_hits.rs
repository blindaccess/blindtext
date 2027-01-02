//! the mirror hit rate by toolkit (f06.037).
//!
//! a focus is a hit if its batch finished complete without any bus trip: the mirror already knew
//! everything the first and second parts need. the focus batch reports it in `ResultBatch`; here
//! it is counted per toolkit, in a fixed table, without reserving memory or blocking: it is called
//! on the path of each focus.

use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use domain::TextFixed;
use messages::speak_focus::{NAME_OTHERS_TOOLKITS, NAME_TOOLKIT_UNKNOWN};

use crate::queries::{LabelApplication, ResultBatch, SourceLabel};

/// distinct toolkits counted separately; the following ones are added to `others`.
pub const SLOTS_TOOLKIT: usize = 8;
/// bytes of a toolkit's name; a longer one is truncated.
pub const LONG_NAME_TOOLKIT: usize = 128;

/// where the name used to group a focus came from.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SourceName {
    /// the `ToolkitName` property of the application.
    Toolkit,
    /// the application did not report its toolkit: it is its name.
    ApplicationInstance,
    /// neither the toolkit nor the name was known.
    #[default]
    NothingSelected,
}

/// focus cases in a group and how many were resolved with zero trips.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Count {
    pub focuses: u32,
    pub zero_round_trips: u32,
}

impl Count {
    fn add_values(&mut self, correct_hit: bool) {
        self.focuses = self.focuses.saturating_add(1);
        if correct_hit {
            self.zero_round_trips = self.zero_round_trips.saturating_add(1);
        }
    }
}

/// the count for a toolkit.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HitsToolkit {
    /// what tells its whole name from the others, although only a part of it is kept.
    mark: u64,
    pub object_name: TextFixed<LONG_NAME_TOOLKIT>,
    /// The name did not fit, and another one may have the same beginning.
    is_cut: bool,
    pub origin_state: SourceName,
    pub item_count: Count,
}

/// the hit table by toolkit for the whole run.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HitsMirror {
    slots: [HitsToolkit; SLOTS_TOOLKIT],
    consumed: usize,
    others: Count,
}

/// the batch finished complete without going to the bus even once: the mirror already knew
/// everything.
#[must_use]
pub fn is_success(outcome: &ResultBatch) -> bool {
    outcome.round_trips == 0 && outcome.complete_item && !outcome.deadline_elapsed
}

impl HitsToolkit {
    /// A number that tells a name that was cut from the others with the same beginning.
    #[must_use]
    pub fn cut_mark(&self) -> Option<u64> {
        self.is_cut.then_some(self.mark)
    }
}

impl HitsMirror {
    /// counts a focus of the given toolkit, with the result of its batch.
    pub fn count_items(
        &mut self,
        accessible_label: Option<LabelApplication<'_>>,
        outcome: &ResultBatch,
    ) {
        let correct_hit = is_success(outcome);
        let (object_name, origin_state) = match accessible_label {
            Some(e) if e.origin_state == SourceLabel::Toolkit => {
                (e.object_name, SourceName::Toolkit)
            }
            Some(e) => (e.object_name, SourceName::ApplicationInstance),
            None => (NAME_TOOLKIT_UNKNOWN, SourceName::NothingSelected),
        };
        match self.slot_of(object_name, origin_state) {
            Some(slot_index) => slot_index.item_count.add_values(correct_hit),
            None => self.others.add_values(correct_hit),
        }
    }

    /// the name's slot, creating it if there is room; `None` if the table is full.
    fn slot_of(&mut self, object_name: &str, origin_state: SourceName) -> Option<&mut HitsToolkit> {
        let mark = mark_of(object_name);
        let existing_state = self.slots[..self.consumed]
            .iter()
            .position(|r| r.origin_state == origin_state && r.mark == mark);
        let item_position = match existing_state {
            Some(item_position) => item_position,
            None if self.consumed < SLOTS_TOOLKIT => {
                let mut kept = TextFixed::new();
                let _ = kept.write_str(object_name);
                self.slots[self.consumed] = HitsToolkit {
                    mark,
                    object_name: kept,
                    is_cut: object_name.len() > LONG_NAME_TOOLKIT,
                    origin_state,
                    item_count: Count::default(),
                };
                self.consumed += 1;
                self.consumed - 1
            }
            None => return None,
        };
        self.slots.get_mut(item_position)
    }

    /// the toolkits counted, in the order they appeared.
    pub fn toolkits(&self) -> impl Iterator<Item = &HitsToolkit> {
        self.slots[..self.consumed].iter()
    }

    /// the focus cases of toolkits that no longer fit in the table, if any.
    #[must_use]
    pub fn others(&self) -> Option<HitsToolkit> {
        if self.others.focuses == 0 {
            return None;
        }
        let mut object_name = TextFixed::new();
        let _ = object_name.write_str(NAME_OTHERS_TOOLKITS);
        Some(HitsToolkit {
            is_cut: false,
            mark: 0,
            object_name,
            origin_state: SourceName::NothingSelected,
            item_count: self.others,
        })
    }
}

/// a number for a whole name, without reserving memory.
fn mark_of(object_name: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    object_name.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn batch(round_trips: usize, complete_item: bool, deadline_elapsed: bool) -> ResultBatch {
        ResultBatch {
            round_trips,
            deadline_elapsed,
            complete_item,
            ..ResultBatch::default()
        }
    }

    fn gtk() -> LabelApplication<'static> {
        LabelApplication {
            object_name: "GTK",
            origin_state: SourceLabel::Toolkit,
        }
    }

    #[test]
    fn only_complete_batch_without_round_trips_counts_as_success() {
        assert!(is_success(&batch(0, true, false)));
        assert!(!is_success(&batch(1, true, false)));
        assert!(!is_success(&batch(0, false, true)));
        assert!(!is_success(&batch(0, false, false)));
    }

    #[test]
    fn counts_focus_events_and_hits_by_toolkit() {
        let mut table = HitsMirror::default();
        table.count_items(Some(gtk()), &batch(1, true, false));
        table.count_items(Some(gtk()), &batch(0, true, false));
        table.count_items(Some(gtk()), &batch(0, true, false));
        let qt = Some(LabelApplication {
            object_name: "Qt",
            origin_state: SourceLabel::Toolkit,
        });
        table.count_items(qt, &batch(2, false, true));
        let listing: Vec<_> = table.toolkits().collect();
        assert_eq!(listing.len(), 2);
        assert_eq!(listing[0].object_name.as_str(), "GTK");
        assert_eq!(
            listing[0].item_count,
            Count {
                focuses: 3,
                zero_round_trips: 2
            }
        );
        assert_eq!(
            listing[1].item_count,
            Count {
                focuses: 1,
                zero_round_trips: 0
            }
        );
    }

    #[test]
    fn application_name_and_unknown_value_remain_separate() {
        let mut table = HitsMirror::default();
        let app = Some(LabelApplication {
            object_name: "Mi app \"rara\"",
            origin_state: SourceLabel::ApplicationInstance,
        });
        table.count_items(app, &batch(0, true, false));
        table.count_items(None, &batch(0, true, false));
        let listing: Vec<_> = table.toolkits().collect();
        assert_eq!(listing[0].object_name.as_str(), "Mi app \"rara\"");
        assert_eq!(listing[0].origin_state, SourceName::ApplicationInstance);
        assert_eq!(listing[1].object_name.as_str(), NAME_TOOLKIT_UNKNOWN);
        assert_eq!(listing[1].origin_state, SourceName::NothingSelected);
    }

    // Names that look alike when they are written or cut are of different applications.
    #[test]
    fn similar_names_are_counted_apart() {
        let long = "n".repeat(LONG_NAME_TOOLKIT);
        let pairs = [
            ("Mi app".to_owned(), "Mi_app".to_owned()),
            (format!("{long}a"), format!("{long}b")),
        ];
        for (one, other) in pairs {
            let mut table = HitsMirror::default();
            for (name, round_trips) in [(&one, 1), (&other, 0), (&one, 1)] {
                let label = LabelApplication {
                    object_name: name,
                    origin_state: SourceLabel::ApplicationInstance,
                };
                table.count_items(Some(label), &batch(round_trips, true, false));
            }
            let listing: Vec<_> = table.toolkits().collect();
            let counted = listing.iter().map(|group| {
                let Count {
                    focuses,
                    zero_round_trips,
                } = group.item_count;
                (group.object_name.as_str(), focuses, zero_round_trips)
            });
            let cut = |name: &str| name[..name.len().min(LONG_NAME_TOOLKIT)].to_owned();
            let expected = [(cut(&one), 2, 0), (cut(&other), 1, 1)];
            let expected = expected
                .iter()
                .map(|(name, focuses, zero)| (name.as_str(), *focuses, *zero));
            assert!(counted.eq(expected), "{listing:?}");
            // two rows with the same text still tell which one each is
            let marks = [&listing[0], &listing[1]].map(|group| group.cut_mark());
            let is_cut = one.len() > LONG_NAME_TOOLKIT;
            assert_eq!(marks.map(|mark| mark.is_some()), [is_cut; 2]);
            assert!(!is_cut || marks[0] != marks[1]);
        }
    }

    #[test]
    fn items_outside_table_are_counted_as_other() {
        let mut table = HitsMirror::default();
        let names = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"];
        for object_name in names {
            let accessible_label = Some(LabelApplication {
                object_name,
                origin_state: SourceLabel::Toolkit,
            });
            table.count_items(accessible_label, &batch(0, true, false));
        }
        assert_eq!(table.toolkits().count(), SLOTS_TOOLKIT);
        let others = table.others().unwrap();
        assert_eq!(
            others.item_count,
            Count {
                focuses: 2,
                zero_round_trips: 2
            }
        );
        assert_eq!(others.object_name.as_str(), NAME_OTHERS_TOOLKITS);
    }
}
