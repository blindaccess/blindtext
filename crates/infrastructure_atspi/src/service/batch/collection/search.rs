//! Where a search of the page starts, and which objects are ahead of it.

use accessible_mirror::{
    Mirror,
    navigation_target::web_document,
    page_order::{CollectionOrigin, page_order},
};
use domain::{NavigationDirection, ObjectId};
use infrastructure_dbus::DirectoryPath;

use crate::batch::CollectionSearch;

// Tell whether an object is strictly after another one in the direction of a jump.
pub(super) fn goes_on(
    mirror: &Mirror,
    document: ObjectId,
    (origin, target): (ObjectId, ObjectId),
    direction: NavigationDirection,
) -> bool {
    let places = [origin, target].map(|object| page_order(mirror, object, document));
    let [Some(origin), Some(target)] = places else {
        return false;
    };
    match direction {
        NavigationDirection::Next => target > origin,
        NavigationDirection::Previous => target < origin,
    }
}

// Restricts the references to the document and to ancestors with current metadata.
pub(super) fn selected_path(mirror: &Mirror, document: ObjectId, object: ObjectId) -> Option<&str> {
    if web_document(mirror, object) != Some(web_document(mirror, document)?) {
        return None;
    }
    page_order(mirror, object, document)?;
    mirror.reference(object).map(|(_, path)| path)
}

// Validates the initial path and adds it to the corresponding signature.
pub(super) fn collection_search(
    origin: CollectionOrigin,
    path: Option<&str>,
) -> Option<CollectionSearch<'_>> {
    match origin {
        CollectionOrigin::Root => Some(CollectionSearch::All),
        CollectionOrigin::Relative { direction, .. } => {
            let path = DirectoryPath::new(path?.as_bytes()).ok()?;
            Some(match direction {
                NavigationDirection::Next => CollectionSearch::From(path),
                NavigationDirection::Previous => CollectionSearch::To(path),
            })
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use accessible_mirror::test_objects::web_page;

    use super::*;

    // A jump never stays where it was nor goes back, also if the page moves its links meanwhile.
    #[test]
    fn a_jump_only_goes_on() {
        const SENDER: &str = ":1.7";
        let mut mirror = web_page(SENDER, "/page", &["/a", "/b", "/c"]);
        let place = |mirror: &mut Mirror, paths: [&str; 3]| {
            for (index, path) in (0..).zip(paths) {
                mirror.edit(SENDER, path).unwrap().item_index(index);
            }
        };
        place(&mut mirror, ["/a", "/b", "/c"]);
        let goes = |mirror: &Mirror, target: &str, direction| {
            let id = |path| mirror.id_of(SENDER, path).unwrap();
            goes_on(mirror, id("/page"), (id("/b"), id(target)), direction)
        };
        let answers = |mirror: &Mirror, direction| {
            ["/a", "/b", "/c"].map(|target| goes(mirror, target, direction))
        };
        let (next, previous) = (NavigationDirection::Next, NavigationDirection::Previous);
        assert_eq!(answers(&mirror, next), [false, false, true]);
        assert_eq!(answers(&mirror, previous), [true, false, false]);
        place(&mut mirror, ["/a", "/c", "/b"]);
        assert!(!goes(&mirror, "/c", next));
    }
}
