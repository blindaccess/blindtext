//! Keeps the offsets while joining the text and its embedded objects.

use accessible_mirror::navigation_target::HEIGHT_MAXIMUM;
use domain::{ObjectId, ReviewFragment, ReviewPoint, RunMeasure};

use super::super::OBJECT_REPLACEMENT;
use super::embedded::EmbeddedTarget;
use super::{RequestWindowReview, WindowReviewSource, source_fragments};

impl RequestWindowReview {
    // Expands web lines and avoids presenting an embedded object twice.
    #[must_use]
    pub(in crate::service) fn document_fragments(&self) -> Vec<ReviewFragment<'_>> {
        let targets = self.links.as_ref().map_or(&[][..], |links| &links.targets);
        let mut fragments = DocumentFragments {
            sources: &self.sources,
            targets,
            output: Vec::new(),
        };
        for source in &self.sources {
            if !targets.iter().any(|target| target.object == source.id) {
                for fragment in source_fragments(source) {
                    fragments.append(fragment, HEIGHT_MAXIMUM);
                }
            }
        }
        fragments.output
    }
}

// Accumulates spans from different origins in their marker's line.
struct DocumentFragments<'a> {
    sources: &'a [WindowReviewSource],
    targets: &'a [EmbeddedTarget],
    output: Vec<ReviewFragment<'a>>,
}

impl<'a> DocumentFragments<'a> {
    // Splits the text at the markers and keeps the provider's offsets.
    fn append(&mut self, mut fragment: ReviewFragment<'a>, depth: usize) {
        if !fragment.text.contains(OBJECT_REPLACEMENT) {
            self.output.push(fragment);
            return;
        }
        let mut segments = fragment.text.split(OBJECT_REPLACEMENT).peekable();
        while let Some(text) = segments.next() {
            if !text.is_empty() {
                self.output.push(ReviewFragment {
                    text,
                    window_position: fragment.window_position,
                    source: fragment.source,
                    continues_line: fragment.continues_line,
                    measure: fragment.measure,
                });
                fragment.source.offset += fragment.measure.places(text);
                fragment.continues_line = true;
            }
            if segments.peek().is_some() {
                let previous = self.output.len();
                self.append_target(&mut fragment, depth);
                if self.output.len() == previous {
                    self.separate(&fragment);
                }
                fragment.source.offset += 1;
            }
        }
    }

    // Keeps apart the words around an object that gives nothing, which would become only one.
    fn separate(&mut self, fragment: &ReviewFragment<'a>) {
        let is_joined = |last: &ReviewFragment<'_>| !last.text.ends_with(char::is_whitespace);
        if fragment.continues_line && self.output.last().is_some_and(is_joined) {
            self.output.push(ReviewFragment {
                text: " ",
                window_position: fragment.window_position,
                source: fragment.source,
                continues_line: true,
                measure: fragment.measure,
            });
        }
    }

    // Keeps the marker geometry when inserting its child's text.
    fn append_target(&mut self, parent: &mut ReviewFragment<'_>, depth: usize) {
        if depth == 0 {
            return;
        }
        let Some(target) = self
            .targets
            .iter()
            .find(|target| target.point == parent.source)
        else {
            return;
        };
        let previous = self.output.len();
        if target.own_line {
            parent.continues_line = false;
        }
        if let Some(source) = self.text_source(target.object) {
            for mut child in source_fragments(source) {
                child.window_position = parent.window_position;
                child.continues_line = parent.continues_line || self.output.len() > previous;
                self.append(child, depth - 1);
            }
        }
        if self.output.len() == previous && !target.name.is_empty() {
            self.output.push(ReviewFragment {
                text: &target.name,
                window_position: parent.window_position,
                source: ReviewPoint {
                    object: target.object,
                    offset: 0,
                },
                continues_line: parent.continues_line,
                measure: RunMeasure {
                    is_cut: target.is_cut,
                    ..RunMeasure::default()
                },
            });
        }
        parent.continues_line =
            !target.own_line && (parent.continues_line || self.output.len() > previous);
    }

    // Recovers the already queried ranges of an embedded object.
    fn text_source(&self, object: ObjectId) -> Option<&'a WindowReviewSource> {
        self.sources.iter().find(|source| source.id == object)
    }
}
