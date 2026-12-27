//! Translates the AT-SPI attributes of live regions.

use domain::{LivePoliteness, LiveRegion, LiveRelevance};

use crate::mirror::attributes::Attributes;
use crate::mirror::table::option_flags;
use crate::mirror::{Mirror, ViewObject};

/// Inherited policy and explicit limits of an object in the region.
#[derive(Clone, Copy, Debug)]
pub struct LiveAttributes {
    pub region: LiveRegion,
    pub atomic_root: bool,
    pub region_root: bool,
}

impl LiveAttributes {
    /// Reads the effective policy the provider exposes.
    #[must_use]
    pub fn from_attributes(attributes: &Attributes<'_>) -> Option<Self> {
        let own_live = attributes.retrieve_value("live");
        let politeness = match attributes.retrieve_value("container-live").or(own_live)? {
            "polite" => LivePoliteness::Polite,
            "assertive" => LivePoliteness::Assertive,
            _ => return None,
        };
        let atomic_root = attributes.retrieve_value("atomic") == Some("true");
        let atomic = attributes
            .retrieve_value("container-atomic")
            .map_or(atomic_root, |value| value == "true");
        let relevance = attributes
            .retrieve_value("container-relevant")
            .or_else(|| attributes.retrieve_value("relevant"))
            .map_or_else(LiveRelevance::default, relevance_of);
        Some(Self {
            region: LiveRegion {
                politeness,
                relevance,
                atomic,
            },
            atomic_root,
            region_root: own_live.is_some(),
        })
    }
}

/// Whether the attributes of an object are known, with the ones that make it a live region.
///
/// Firefox answers the first question about a new page with little more than the tag of each
/// element. A whole answer also has its `display`, except the one about a list that was empty when
/// the page loaded. An answer that already names its region is enough.
#[must_use]
pub fn knows_live_attributes(mirror: &Mirror, view: &ViewObject<'_>) -> bool {
    let is_first_answer = |attributes: Attributes<'_>| {
        attributes
            .retrieve_value("tag")
            .is_some_and(|tag| !tag.starts_with('#'))
            && ["display", "live", "container-live"]
                .iter()
                .all(|name| attributes.retrieve_value(name).is_none())
    };
    !view.obsolete(option_flags::OBSOLETE_ATTRIBUTES)
        && !mirror.attributes(view.id).is_some_and(is_first_answer)
}

/// Whether the attributes of an object are known and do not make it a live region. One that is turned
/// off counts too, because that answer may also be from before.
#[must_use]
pub fn is_plain(mirror: &Mirror, view: &ViewObject<'_>) -> bool {
    knows_live_attributes(mirror, view)
        && mirror
            .attributes(view.id)
            .is_none_or(|attributes| LiveAttributes::from_attributes(&attributes).is_none())
}

// Collects the change classes that aria-relevant declares.
fn relevance_of(value: &str) -> LiveRelevance {
    let mut relevance = LiveRelevance {
        additions: false,
        removals: false,
        text: false,
    };
    for token in value.split_ascii_whitespace() {
        match token {
            "all" => {
                return LiveRelevance {
                    additions: true,
                    removals: true,
                    text: true,
                };
            }
            "additions" => relevance.additions = true,
            "removals" => relevance.removals = true,
            "text" => relevance.text = true,
            _ => {}
        }
    }
    relevance
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::mirror::LimitsMirror;
    use crate::mirror::attributes::add_attribute;
    use crate::mirror::interfaces::Interfaces;
    use domain::{LiveChange, Role, StateSet};

    // Builds the attributes as the mirror stores them.
    fn live_of(pairs: &[(&str, &str)]) -> Option<LiveAttributes> {
        let mut bundle = Vec::new();
        for (key, value) in pairs {
            assert!(add_attribute(&mut bundle, key, value));
        }
        LiveAttributes::from_attributes(&Attributes::new_entries(&bundle))
    }

    #[test]
    fn own_region_uses_aria_defaults() {
        let live = live_of(&[("live", "polite")]).unwrap();
        assert_eq!(live.region.politeness, LivePoliteness::Polite);
        assert!(live.region_root && !live.atomic_root && !live.region.atomic);
        assert!(live.region.relevance.includes(LiveChange::Addition));
        assert!(live.region.relevance.includes(LiveChange::Text));
        assert!(!live.region.relevance.includes(LiveChange::Removal));
    }

    #[test]
    fn descendant_inherits_container_policy() {
        let live = live_of(&[
            ("container-live", "assertive"),
            ("container-atomic", "true"),
            ("container-relevant", "removals"),
        ])
        .unwrap();
        assert_eq!(live.region.politeness, LivePoliteness::Assertive);
        assert!(live.region.atomic && !live.region_root);
        assert!(live.region.relevance.includes(LiveChange::Removal));
        assert!(!live.region.relevance.includes(LiveChange::Text));
    }

    #[test]
    fn off_region_and_plain_objects_are_ignored() {
        assert!(live_of(&[("container-live", "off")]).is_none());
        assert!(live_of(&[("class", "status")]).is_none());
    }

    #[test]
    fn relevant_all_includes_every_change() {
        let live = live_of(&[("live", "polite"), ("relevant", "all")]).unwrap();
        for change in [LiveChange::Addition, LiveChange::Removal, LiveChange::Text] {
            assert!(live.region.relevance.includes(change));
        }
    }

    // Firefox first answers with the tag alone, and the rest comes when its page has sent it.
    #[test]
    fn the_first_answer_about_an_element_is_not_the_last() {
        let mut mirror = Mirror::new_item(LimitsMirror::default()).unwrap();
        mirror.register_application(":1.7").unwrap();
        let mut knows = |pairs: Option<&[(&str, &str)]>| {
            let mut element = mirror.edit(":1.7", "/p").unwrap();
            element.index_card("", "", 0, Some((":1.7", "/page")));
            element.role(Role::Paragraph.input_value());
            element.states(StateSet::default());
            element.interfaces(Interfaces::default());
            if let Some(pairs) = pairs {
                let mut bundle = Vec::new();
                for (key, value) in pairs {
                    assert!(add_attribute(&mut bundle, key, value));
                }
                element.attributes(&bundle);
            }
            let id = mirror.id_de(":1.7", "/p").unwrap();
            let view = mirror.accessible_object(id).unwrap();
            let is_known = knows_live_attributes(&mirror, &view);
            let is_live =
                pairs.is_some_and(|pairs| pairs.iter().any(|&(_, value)| value == "polite"));
            assert_eq!(is_plain(&mirror, &view), is_known && !is_live);
            is_known
        };
        assert!(!knows(None));
        assert!(!knows(Some(&[("tag", "p"), ("id", "form")])));
        assert!(knows(Some(&[("tag", "p"), ("display", "block")])));
        let log = [("tag", "div"), ("xml-roles", "log"), ("live", "polite")];
        assert!(knows(Some(&log)));
        assert!(knows(Some(&[("tag", "p"), ("container-live", "off")])));
        // A document has no display in Chromium, and a text has no attributes.
        assert!(knows(Some(&[("tag", "#document")])));
        assert!(knows(Some(&[])));
    }
}
