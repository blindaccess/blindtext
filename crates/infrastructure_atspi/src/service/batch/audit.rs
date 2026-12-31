mod awakening;
mod clipping;
mod geometry;
mod long_line;
mod next_line;
mod protocol;
mod validity;

use std::time::{Duration, Instant};

use accessible_mirror::ExtentsRevision;
use domain::{RangeText, ReferenceObject, TextFixed, TextGranularity};

pub(super) use self::awakening::Awakening;
use self::clipping::LineClipping;
use self::protocol::{Container, bounded, displacement, range_extent, range_line};
use super::RequestText;
use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual};
use crate::access_path::AccessibleObject;
use crate::batch::{ArgumentsBatch, ArgumentsGeometry};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_TEXT, METHOD_ORG_A11Y_ATSPI_TEXT_GET_BOUNDED_RANGES,
    METHOD_ORG_A11Y_ATSPI_TEXT_GET_OFFSET_AT_POINT,
};
use crate::review_content::BYTES_FRAGMENT;
pub use crate::review_content::{FragmentReview, StripReview};
use crate::service::ServiceMirror;
use application_layer::queries::{
    AskedText, QueryRefusal, Reply, StateReview, TextQueries, Toolkit,
};

const TIMEOUT: Duration = Duration::from_secs(1);
const MAXIMUM_FRAGMENTS: usize = 96;
/// Lines of one block of a page. The time of the query ends it before in a slow browser.
const MAXIMUM_DOCUMENT_FRAGMENTS: usize = 4_096;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Container,
    PendingBounds(Option<ExtentsRevision>),
    Bounded(Container),
    Length(Container),
    Point(Container, usize),
    Line(Container, i32),
    /// What is left of a line that does not fit in one fragment.
    Part(Container, RangeText),
    Strip(Container),
    Clipping(Container, RangeText),
    Completed,
}

// Defines the tree that provides the text of the review.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ReviewScope {
    Window,
    Document,
}

pub struct RequestReview {
    accessible_object: AccessibleObject,
    step: Step,
    upper_bound: Instant,
    search_query: RequestIndividual,
    text_line: RequestText,
    sequence_length: i32,
    pending: Option<FragmentReview>,
    clipping: Option<LineClipping>,
    fragments: Vec<FragmentReview>,
    current_status: StateReview,
    /// The whole range of the last line, if it was read by parts.
    divided_line: Option<RangeText>,
    start_uncertain: bool,
    chromium: bool,
    without_geometry: bool,
    scope: ReviewScope,
    pub(super) awakening: Awakening,
}

impl RequestReview {
    #[must_use]
    pub fn new(accessible_object: ReferenceObject<'_>) -> Self {
        Self {
            accessible_object: AccessibleObject {
                sender: accessible_object.sender.to_owned(),
                file_path: accessible_object.path.to_owned(),
            },
            step: Step::Container,
            upper_bound: Instant::now() + TIMEOUT,
            search_query: RequestIndividual::new(),
            text_line: RequestText::new(),
            sequence_length: 0,
            pending: None,
            clipping: None,
            fragments: Vec::new(),
            current_status: StateReview::InProgress,
            start_uncertain: false,
            divided_line: None,
            chromium: false,
            without_geometry: false,
            scope: ReviewScope::Window,
            awakening: Awakening::default(),
        }
    }

    #[must_use]
    pub fn fragments(&self) -> &[FragmentReview] {
        &self.fragments
    }

    // Delivers the collected ranges to the window review.
    pub(super) fn take_fragments(&mut self) -> Vec<FragmentReview> {
        std::mem::take(&mut self.fragments)
    }

    #[must_use]
    pub fn in_progress(&self) -> bool {
        self.current_status == StateReview::InProgress
    }

    fn incomplete(&mut self) {
        self.complete(if self.fragments.is_empty() {
            StateReview::FailedAttempt
        } else {
            StateReview::Partial
        });
    }

    fn complete(&mut self, current_status: StateReview) {
        self.step = Step::Completed;
        self.current_status = match current_status {
            StateReview::CompleteState if self.start_uncertain => StateReview::Partial,
            other_item => other_item,
        };
    }

    // Keep a line, by parts if it belongs to a document and does not fit.
    fn save_line(
        &mut self,
        view: Container,
        range: Option<RangeText>,
        (spoken_text, is_wide): (&TextFixed<BYTES_FRAGMENT>, bool),
    ) {
        match range {
            None => self.incomplete(),
            Some(range) if spoken_text.trimmed() && self.scope == ReviewScope::Document => {
                self.divided_line = Some(range);
                self.save_part(view, range, (spoken_text.as_str(), is_wide));
            }
            Some(range_extent) => {
                self.divided_line = None;
                let strip_off = None;
                self.prepare_strip(
                    view,
                    FragmentReview {
                        range_extent,
                        spoken_text: *spoken_text,
                        strip_off,
                        is_wide,
                    },
                );
            }
        }
    }

    fn next_line(&mut self, view: Container, piece: FragmentReview) {
        let end_point = piece.range_extent.end();
        let complete_item = !piece.spoken_text.trimmed();
        let strip_off = piece.strip_off;
        self.fragments.push(piece);
        self.advance_after_line(view, end_point, strip_off, complete_item);
    }

    fn advance_after_line(
        &mut self,
        view: Container,
        end_point: usize,
        strip_off: Option<StripReview>,
        complete_item: bool,
    ) {
        let covers_background = self.scope == ReviewScope::Window
            && strip_off.is_some_and(|strip_off| strip_off.background() >= view.background());
        let limit = if self.scope == ReviewScope::Document {
            MAXIMUM_DOCUMENT_FRAGMENTS
        } else {
            MAXIMUM_FRAGMENTS
        };
        let following = self.next_offset(end_point).filter(|_| !covers_background);
        // a full review is only cut if there is something else to read
        match following.filter(|_| complete_item) {
            Some(following) if self.fragments.len() < limit => {
                self.step = Step::Line(view, following);
            }
            None if complete_item => self.complete(StateReview::CompleteState),
            _ => self.incomplete(),
        }
    }

    fn save_strip(&mut self, view: Container, strip_off: StripReview) {
        if let Some(mut piece) = self.pending.take() {
            self.start_uncertain |=
                self.fragments.is_empty() && piece.range_extent.start() > 0 && strip_off.y > view.y;
            piece.strip_off = Some(strip_off);
            self.next_line(view, piece);
        }
    }
}

impl ServiceMirror {
    #[allow(
        clippy::missing_errors_doc,
        reason = "Los errores de transporte son ErrorServicio"
    )]
    pub fn advance_review(
        &mut self,
        request: &mut RequestReview,
    ) -> Result<StateReview, QueryRefusal> {
        while request.in_progress() {
            if Instant::now() >= request.upper_bound {
                self.cancel_review(request);
                break;
            }
            let step = request.step;
            let advance = self.advance_step_review(request);
            // the same step goes on once there is room for its question
            if advance.as_ref().is_err_and(QueryRefusal::lacks_room) {
                break;
            }
            if let Err(error) = advance {
                self.cancel_review(request);
                return Err(error);
            }
            if step == request.step {
                break;
            }
        }
        Ok(request.current_status)
    }

    pub fn cancel_review(&mut self, request: &mut RequestReview) {
        self.cancel_individual(&mut request.search_query);
        self.cancel_text(&mut request.text_line);
        if !matches!(request.step, Step::Completed) {
            request.incomplete();
        }
    }

    // Dispatches the current stage of the review clipping.
    fn advance_step_review(&mut self, request: &mut RequestReview) -> Result<(), QueryRefusal> {
        match request.step {
            Step::Container => self.start_review_bounds(request),
            Step::PendingBounds(source) => self.advance_box_review(request, source),
            Step::Bounded(view) => self.advance_bounded_review(request, view),
            Step::Length(view) => self.advance_length_review(request, view),
            Step::Point(view, attempt) => self.advance_point_review(request, view, attempt),
            Step::Line(view, from) => self.advance_line_review(request, view, from),
            Step::Part(view, rest) => self.advance_part_review(request, view, rest),
            Step::Strip(view) => self.advance_strip_review(request, view),
            Step::Clipping(view, range_extent) => {
                self.advance_audit_clipping(request, view, range_extent)
            }
            Step::Completed => Ok(()),
        }
    }

    fn advance_bounded_review(
        &mut self,
        request: &mut RequestReview,
        view: Container,
    ) -> Result<(), QueryRefusal> {
        let method = method_text(
            METHOD_ORG_A11Y_ATSPI_TEXT_GET_BOUNDED_RANGES,
            ArgumentsGeometry::LimitsText {
                x: view.x,
                y: view.y,
                width: view.width,
                high: view.high,
            },
        );
        match self.query_review(request, method, bounded)? {
            EndIndividual::InProgress => {}
            EndIndividual::Response(Some((fragments, current_status))) => {
                request.fragments = fragments;
                request.complete(current_status);
            }
            // Qt can reject every point and give distinct lines identical bounds.
            _ => {
                let toolkit = self
                    .label_of(&request.accessible_object.sender)
                    .and_then(|label| label.toolkit());
                if Toolkit::of_name(toolkit) == Toolkit::Qt {
                    request.read_without_geometry();
                } else {
                    request.step = Step::Length(view);
                }
            }
        }
        Ok(())
    }

    fn advance_point_review(
        &mut self,
        request: &mut RequestReview,
        view: Container,
        attempt: usize,
    ) -> Result<(), QueryRefusal> {
        let Some((x, y)) = view.point(attempt) else {
            request.incomplete();
            return Ok(());
        };
        let method = method_text(
            METHOD_ORG_A11Y_ATSPI_TEXT_GET_OFFSET_AT_POINT,
            ArgumentsGeometry::Point { x, y },
        );
        match self.query_review(request, method, displacement)? {
            EndIndividual::InProgress => {}
            EndIndividual::Response(Some(from)) if from < request.sequence_length => {
                request.step = Step::Line(view, from);
            }
            _ => request.step = Step::Point(view, attempt + 1),
        }
        Ok(())
    }

    fn query_review<T>(
        &mut self,
        request: &mut RequestReview,
        method: MethodIndividual<'_>,
        read_from: impl FnMut(&infrastructure_dbus::MessageText<'_>) -> T,
    ) -> Result<EndIndividual<T>, QueryRefusal> {
        if !request.search_query.active_state() {
            let accessible_object = ReferenceObject {
                sender: &request.accessible_object.sender,
                path: &request.accessible_object.file_path,
            };
            self.send_individual(&mut request.search_query, accessible_object, method)?;
        }
        self.advance_individual(&mut request.search_query, read_from)
    }

    fn advance_line_review(
        &mut self,
        request: &mut RequestReview,
        view: Container,
        from: i32,
    ) -> Result<(), QueryRefusal> {
        if !request.text_line.active_state() {
            self.start_text(
                &mut request.text_line,
                &request.accessible_object.sender,
                &request.accessible_object.file_path,
                from,
                TextGranularity::Line,
            )?;
        }
        let mut spoken_text = TextFixed::new();
        match self.advance_text(&mut request.text_line, &mut spoken_text)? {
            Reply::Pending => {}
            Reply::Unavailable => request.incomplete(),
            Reply::Ready(()) => {
                let (startup_state, end_point) = request.text_line.range_extent();
                let same = range_extent(startup_state, end_point, request.sequence_length);
                if request.skips_line_break(view, from, same) {
                    return Ok(());
                }
                let previous = request.fragments.last().map(|piece| piece.range_extent);
                let range_extent = range_line(
                    startup_state,
                    end_point,
                    from,
                    request.sequence_length,
                    previous,
                )
                .filter(|_| !request.chromium || from < end_point);
                let is_wide = request.text_line.is_wide();
                request.save_line(view, range_extent, (&spoken_text, is_wide));
            }
        }
        Ok(())
    }
}

// GTK3 clips bounded ranges incorrectly and GTK4 does not offer them.
fn skips_bounded_ranges(toolkit: &str) -> bool {
    toolkit.eq_ignore_ascii_case("gtk")
}

fn method_text(
    member: &'static str,
    call_arguments: ArgumentsGeometry,
) -> MethodIndividual<'static> {
    MethodIndividual {
        interface: INTERFACE_ORG_A11Y_ATSPI_TEXT,
        member,
        call_arguments: ArgumentsBatch::Geometry(call_arguments),
    }
}

#[cfg(test)]
mod test_suite;
