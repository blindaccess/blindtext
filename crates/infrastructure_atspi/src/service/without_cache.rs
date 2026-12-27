//! the list of applications without cache or that did not answer: they are not retried.

use super::{ServiceMirror, WITHOUT_CACHE_MAXIMUM};

impl ServiceMirror {
    pub(super) fn remember_without_cache(&mut self, bus: &str) {
        note_without_repeat(&mut self.without_cache, bus, WITHOUT_CACHE_MAXIMUM);
    }

    /// which applications have no cache or did not answer: they are not retried.
    #[must_use]
    pub fn without_cache(&self) -> &[String] {
        &self.without_cache
    }
}

/// adds `bus` to the list if it is not there and there is room. an application may fail more than
/// once (addition, socket notice, cache ready) and must not appear twice.
fn note_without_repeat(listing: &mut Vec<String>, bus: &str, greatest: usize) {
    if listing.len() < greatest && !listing.iter().any(|annotated| annotated == bus) {
        listing.push(bus.to_owned());
    }
}

#[cfg(test)]
mod tests_without_cache {
    use super::note_without_repeat;

    #[test]
    fn same_application_is_not_registered_twice() {
        let mut listing = Vec::new();
        note_without_repeat(&mut listing, ":1.4", 8);
        note_without_repeat(&mut listing, ":1.4", 8);
        note_without_repeat(&mut listing, ":1.5", 8);
        assert_eq!(listing, [":1.4", ":1.5"]);
    }

    #[test]
    fn respects_maximum() {
        let mut listing = Vec::new();
        note_without_repeat(&mut listing, ":1.4", 1);
        note_without_repeat(&mut listing, ":1.5", 1);
        assert_eq!(listing, [":1.4"]);
    }
}
