//! Asks again about the objects that said that they are not live regions.
//!
//! Firefox may answer the first question about an object of a new page before it has the part that
//! tells of its live region, and it sends no event when that part comes.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use domain::ObjectId;
use infrastructure_atspi::live_region::is_plain;
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::service::ServiceMirror;

use super::changes::Change;

/// The objects of a page that are asked again. The others keep their first answer.
const FOLLOWED: usize = 512;
/// A page has sent everything about its objects some time after they first change.
const SETTLED: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct Silences(VecDeque<Silence>);

struct Silence {
    object: ObjectId,
    since: Instant,
    /// It was asked again after the page had time to send the rest.
    is_final: bool,
}

impl Silences {
    // Forget the answers about the objects of these changes that may not be the last word.
    pub(super) fn doubt(&mut self, service: &mut ServiceMirror, changes: &[Change<'_>]) {
        let now = Instant::now();
        for &(emitter, ..) in changes {
            let object = plain_object(service.mirror(), (emitter.sender, emitter.file_path));
            if let Some(object) = object.filter(|&object| self.is_doubtful(object, now)) {
                service.doubt_attributes(object);
            }
        }
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    // Tell whether to ask again, which happens at the first change and at the first one after the
    // page has settled.
    fn is_doubtful(&mut self, object: ObjectId, now: Instant) -> bool {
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

// The object of a reference, if what is known of it does not name any live region.
fn plain_object(mirror: &Mirror, (sender, file_path): (&str, &str)) -> Option<ObjectId> {
    let view = mirror.accessible_object(mirror.id_de(sender, file_path)?)?;
    is_plain(mirror, &view).then_some(view.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    // An object is asked again twice at most, and the second time once its page has settled.
    #[test]
    fn a_silent_object_is_asked_again_twice() {
        let object = |id| ObjectId::new_item(id).unwrap();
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
