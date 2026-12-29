//! Decides when to ask again about the objects that said that they are not live regions.
//!
//! Firefox may answer the first question about an object of a new page before it has the part that
//! tells of its live region, and it sends no event when that part comes.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use domain::ObjectId;

/// The objects of a page that are asked again. The others keep their first answer.
const FOLLOWED: usize = 512;
/// A page has sent everything about its objects some time after they first change.
const SETTLED: Duration = Duration::from_secs(2);

/// The objects whose first answer may not be the last word.
#[derive(Default)]
pub struct Silences(VecDeque<Silence>);

struct Silence {
    object: ObjectId,
    since: Instant,
    /// It was asked again after the page had time to send the rest.
    is_final: bool,
}

impl Silences {
    /// Forgets the objects of the page.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Tells whether to ask again, which happens at the first change and at the first one after the
    /// page has settled.
    pub fn is_doubtful(&mut self, object: ObjectId, now: Instant) -> bool {
        if let Some(silence) = self.0.iter_mut().find(|silence| silence.object == object) {
            let is_due = !silence.is_final && now - silence.since >= SETTLED;
            silence.is_final |= is_due;
            return is_due;
        }
        let has_room = self.0.len() < FOLLOWED;
        if has_room {
            self.0.push_back(Silence {
                object,
                since: now,
                is_final: false,
            });
        }
        has_room
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // An object is asked again twice at most, and the second time once its page has settled.
    #[test]
    fn a_silent_object_is_asked_again_twice() {
        let object = |id| ObjectId::new(id).unwrap();
        let start = Instant::now();
        let mut silences = Silences::default();
        for (id, after, expected) in [
            (1, 0, true),
            (1, 1_000, false),
            (2, 1_500, true),
            (1, 2_000, true),
            (1, 9_000, false),
            (2, 3_499, false),
            (2, 3_500, true),
        ] {
            let now = start + Duration::from_millis(after);
            assert_eq!(silences.is_doubtful(object(id), now), expected, "{after}");
        }
        // a page with too many objects does not ask without end
        let asked = |silences: &mut Silences| {
            let all = 3..3 + 2 * u32::try_from(FOLLOWED).unwrap();
            all.filter(|&id| silences.is_doubtful(object(id), start))
                .count()
        };
        assert_eq!(asked(&mut silences), FOLLOWED - 2);
        silences.clear();
        assert!(silences.is_doubtful(object(1), start));
    }
}
