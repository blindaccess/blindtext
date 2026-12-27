//! Exact names and conservative grouping of sequences for reading.

mod catalog;
mod component_parts;
mod properties;

use std::cmp::Ordering;
use std::iter::Peekable;
use unicode_segmentation::{GraphemeIndices, UnicodeSegmentation};

/// Looks up an exact sequence of the catalog; does not modify selectors nor normalize.
#[must_use]
pub fn name_emoji(sequence_chain: &str) -> Option<&'static str> {
    catalog::EMOJIS
        .binary_search_by(|(keycode, _)| keycode.cmp(&sequence_chain))
        .ok()
        .map(|item_index| catalog::EMOJIS[item_index].1)
}

fn belongs(character: char, ranges: &[(u32, u32)]) -> bool {
    let point = u32::from(character);
    ranges
        .binary_search_by(|&(startup_state, end_point)| {
            if point < startup_state {
                Ordering::Greater
            } else if point > end_point {
                Ordering::Less
            } else {
                Ordering::Equal
            }
        })
        .is_ok()
}

fn is_extension(character: char) -> bool {
    belongs(character, properties::EXTENSIONS)
}

fn control_check(character: char) -> bool {
    belongs(character, properties::CONTROLS_GRAFEMA)
}

/// Discards texts that cannot contain an emoji or protected group.
pub(super) fn can_require_groups(spoken_text: &str) -> bool {
    spoken_text.chars().any(is_candidate_emoji)
}

/// `true` if the character can be part of an emoji group or a protected span, that is, if the full
/// path could read it differently from how it arrives. It looks at the same tables as
/// [`puede_requerir_grupos`], so it can be used character by character in a single pass.
pub(super) fn is_candidate_emoji(character: char) -> bool {
    !character.is_ascii()
        && (belongs(character, component_parts::CANDIDATES_EMOJI)
            || is_extension(character)
            || belongs(character, properties::PREFIXES_GRAFEMA)
            || character == '\u{fe0e}')
}

/// An ordinary span, or a sequence that must be considered complete.
#[derive(Clone, Copy)]
pub(super) struct ObjectGroup<'a> {
    pub spoken_text: &'a str,
    pub object_name: Option<&'static str>,
    pub protected: bool,
}

/// Keeps UTF-8 indices and incremental state, without copying or accumulating graphemes.
pub(super) struct Groups<'a> {
    spoken_text: &'a str,
    leftovers_state: Peekable<GraphemeIndices<'a>>,
}

impl<'a> Groups<'a> {
    pub fn new_item(spoken_text: &'a str) -> Self {
        Self {
            spoken_text,
            leftovers_state: spoken_text.grapheme_indices(true).peekable(),
        }
    }
}

/// Last character that is not a grapheme extension.
#[derive(Default, PartialEq, Eq)]
enum EndGroup {
    #[default]
    Ordinary,
    Union,
    Prefix,
    Control,
}

/// State of the previous boundary; updated only once per character.
#[derive(Default)]
struct Edge {
    end_point: EndGroup,
    protected: bool,
}

impl Edge {
    fn add_to_end(&mut self, part: &str) {
        for character in part.chars() {
            if !is_extension(character) {
                self.end_point = if control_check(character) {
                    EndGroup::Control
                } else if belongs(character, properties::PREFIXES_GRAFEMA) {
                    EndGroup::Prefix
                } else if character == '\u{200d}' {
                    EndGroup::Union
                } else {
                    EndGroup::Ordinary
                };
            }
            self.protected |=
                matches!(character, '\u{200d}' | '\u{fe0e}' | '\u{fe0f}' | '\u{20e3}');
        }
    }

    fn joins(&self, following: &str) -> bool {
        let Some(first_element) = following.chars().next() else {
            return false;
        };
        self.end_point != EndGroup::Control
            && !control_check(first_element)
            && (matches!(self.end_point, EndGroup::Union | EndGroup::Prefix)
                || is_extension(first_element))
    }
}

impl<'a> Iterator for Groups<'a> {
    type Item = ObjectGroup<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let (startup_state, first_entry) = self.leftovers_state.next()?;
        let mut end_point = startup_state + first_entry.len();
        let mut edge = Edge::default();
        edge.add_to_end(first_entry);
        let mut combined = false;
        while let Some(&(item_index, following)) = self.leftovers_state.peek() {
            if !edge.joins(following) {
                break;
            }
            let _ = self.leftovers_state.next();
            end_point = item_index + following.len();
            edge.add_to_end(following);
            combined = true;
        }
        let spoken_text = &self.spoken_text[startup_state..end_point];
        let object_name = name_emoji(spoken_text);
        Some(ObjectGroup {
            spoken_text,
            object_name,
            protected: object_name.is_none()
                && (combined || edge.protected || contains_component_emoji(spoken_text)),
        })
    }
}

/// Keeps unknown sequences with components present in emoji-test.
fn contains_component_emoji(spoken_text: &str) -> bool {
    spoken_text
        .chars()
        .any(|character| belongs(character, component_parts::CANDIDATES_EMOJI))
}

#[cfg(test)]
mod test_suite {
    use super::{Groups, can_require_groups};

    #[test]
    fn filter_is_required_for_relevant_groups() {
        let classes = [
            'a', '1', '#', 'é', '\u{7}', '\u{600}', '\u{301}', '\u{903}', '\u{200d}', '\u{fe0e}',
            '\u{fe0f}', '\u{20e3}', '😀', '🇦',
        ];
        for first_element in classes {
            for second_item in classes {
                for third in classes {
                    let spoken_text: String =
                        [first_element, second_item, third].into_iter().collect();
                    let relevant = Groups::new_item(&spoken_text).any(|object_group| {
                        object_group.object_name.is_some() || object_group.protected
                    });
                    assert!(
                        !relevant || can_require_groups(&spoken_text),
                        "{spoken_text:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn filter_discards_precomposed_text_and_preserves_boundary_classes() {
        for spoken_text in ["", "abc123", "canción", "año 123"] {
            assert!(!can_require_groups(spoken_text), "{spoken_text:?}");
        }
        for spoken_text in ["e\u{301}", "a\u{903}", "\u{600}a", "a\u{fe0e}", "😀"] {
            assert!(can_require_groups(spoken_text), "{spoken_text:?}");
        }
    }

    #[test]
    fn extensions_preserve_prefix_and_union() {
        let groups: Vec<_> = Groups::new_item("\u{600}\u{301}😀🚀")
            .map(|object_group| object_group.spoken_text)
            .collect();
        assert_eq!(groups, ["\u{600}\u{301}😀", "🚀"]);
        let groups: Vec<_> = Groups::new_item("😀‍\u{301}🇦🇷🚀")
            .map(|object_group| object_group.spoken_text)
            .collect();
        assert_eq!(groups, ["😀‍\u{301}🇦🇷", "🚀"]);
    }

    #[test]
    fn controls_prevent_joins_on_both_sides() {
        let groups: Vec<_> = Groups::new_item("\u{600}\u{301}\u{7}😀")
            .map(|object_group| object_group.spoken_text)
            .collect();
        assert_eq!(groups, ["\u{600}\u{301}", "\u{7}", "😀"]);
        let groups: Vec<_> = Groups::new_item("😀‍\u{7}🇦🇷")
            .map(|object_group| object_group.spoken_text)
            .collect();
        assert_eq!(groups, ["😀‍", "\u{7}", "🇦🇷"]);
    }
}
