use super::geometry::geometry_unknown;
use super::next_line::next_displacement;
use super::{range_line, skips_bounded_ranges};
use accessible_mirror::Extents;

#[test]
fn preserves_empty_line_and_advances_one_character() {
    let first_entry = range_line(0, 15, 0, 32, None);
    let empties = range_line(16, 16, 16, 32, first_entry);
    assert!(empties.is_some_and(domain::RangeText::is_empty_value));
    assert_eq!(next_displacement(16, 32), Some(17));
    assert!(range_line(17, 32, 17, 32, empties).is_some());
    assert_eq!(next_displacement(32, 32), None);
    // after the last line break there is no character left
    assert_eq!(next_displacement(31, 32), None);
    assert_eq!(next_displacement(30, 32), Some(31));
    assert_eq!(
        (next_displacement(1, 2), next_displacement(1, 3)),
        (None, Some(2))
    );
}

#[test]
fn validates_provider_progress_and_length() {
    let first_entry = range_line(0, 20, 0, 40, None);
    assert!(range_line(20, 40, 21, 40, first_entry).is_some());
    assert!(range_line(0, 20, 20, 40, first_entry).is_none());
    assert!(range_line(-1, 20, 4, 40, None).is_none());
    assert!(range_line(30, 41, 35, 40, first_entry).is_none());
    assert!(range_line(25, 40, 21, 40, first_entry).is_none());
}

#[test]
fn reads_gtk_lines_without_bounded_ranges() {
    assert!(skips_bounded_ranges("gtk"));
    assert!(skips_bounded_ranges("GTK"));
    assert!(!skips_bounded_ranges("Qt"));
}

#[test]
fn reads_without_geometry_only_when_every_measure_is_unknown() {
    let box_of = |x, y, width, height| Extents {
        x,
        y,
        width,
        height,
    };
    assert!(geometry_unknown(box_of(-1, -1, -1, -1)));
    assert!(!geometry_unknown(box_of(0, 0, 0, 0)));
    assert!(!geometry_unknown(box_of(-1, -1, 200, 40)));
}

// A line of one letter right after another one is not taken for a line break.
#[test]
fn a_line_of_one_letter_is_not_skipped() {
    let line = |start, end| domain::RangeText::new(start, end, end).unwrap();
    let view = super::protocol::box_validated(0, 0, 10, 10).unwrap();
    let object = domain::ReferenceObject {
        sender: ":1.1",
        path: "/text",
    };
    let mut request = super::RequestReview::new(object);
    request.sequence_length = 10;
    request.fragments.push(super::FragmentReview {
        range_extent: line(0, 5),
        text: domain::TextFixed::new(),
        strip_off: None,
        is_wide: false,
    });
    assert_eq!(request.next_offset(5), Some(5));
    assert!(!request.skips_line_break(view, 5, Some(line(5, 6))));
    assert!(!request.skips_line_break(view, 6, Some(line(0, 5))));
    // the same line again: a line break stands there
    assert!(request.skips_line_break(view, 5, Some(line(0, 5))));
    assert!(request.step == super::Step::Line(view, 6));
}

// Chromium may not know where an object is, and then its lines are read as they come.
#[test]
fn a_line_is_kept_when_its_object_has_no_box() {
    let object = domain::ReferenceObject {
        sender: ":1.1",
        path: "/text",
    };
    let mut request = super::RequestReview::new(object);
    request.chromium = true;
    request.sequence_length = 5;
    request.read_without_geometry();
    let mut text = domain::TextFixed::new();
    std::fmt::Write::write_str(&mut text, "Total").unwrap();
    let piece = super::FragmentReview {
        range_extent: domain::RangeText::new(0, 5, 5).unwrap(),
        text,
        strip_off: None,
        is_wide: false,
    };
    let view = super::protocol::box_validated(0, 0, 1, 1).unwrap();
    request.prepare_strip(view, piece);
    assert!(request.clipping.is_none() && request.pending.is_none());
    assert_eq!(request.fragments()[0].text.as_str(), "Total");
}
