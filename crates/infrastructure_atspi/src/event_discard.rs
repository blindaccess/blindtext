//! Discards old events that a newer one overrides.
//!
//! Does not allocate memory: it works on a portion the caller preallocated. The rule is Orca's:
//! same object and same event, and only for types whose last value is the one that matters. Those
//! that add information (inserted text, children, windows, announcements) are never overridden
//! among themselves. The priority comes from `docs/referencia/15-orca-paridad.md`.

use crate::input_event::{AtspiEvent, changes_geometry_terminal, updates_terminal};
use domain::ReferenceObject;

/// Priority of an event, from lowest to highest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Removal,
    MoreRemoval,
    Normal,
    Media,
    MediaAddition,
    Addition,
    MoreAddition,
    Maximum,
}

/// What identifies an event, borrowed from the message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent<'a> {
    pub accessible_object: ReferenceObject<'a>,
    pub class_kind: &'a str,
    pub value_type: &'a str,
    pub detail: &'a str,
    pub data1: i32,
}

impl<'a> From<&AtspiEvent<'a>> for KeyEvent<'a> {
    fn from(input_event: &AtspiEvent<'a>) -> Self {
        Self {
            accessible_object: input_event.accessible_object,
            class_kind: input_event.class_kind,
            value_type: input_event.value_type,
            detail: input_event.detail,
            data1: input_event.data1,
        }
    }
}

/// An event waiting its turn.
#[derive(Clone, Copy, Debug)]
pub struct Pending<'a> {
    pub keycode: KeyEvent<'a>,
    pub current_state: bool,
}

/// Priority of the event. The expanded menu on focus and the active window or dialog depend on the
/// object's role, which the header does not carry: here `active` counts as the highest, and the
/// rest falls under its general rule.
#[must_use]
pub fn precedence(keycode: &KeyEvent<'_>) -> Priority {
    match (keycode.class_kind, keycode.value_type, keycode.detail) {
        ("Window", _, _) | ("Object", "StateChanged", "active") => Priority::Maximum,
        // Assertive (2) or polite announcement
        ("Object", "Announcement", _) if keycode.data1 == 2 => Priority::Maximum,
        ("Object", "StateChanged", "focused")
        | ("Object", "ActiveDescendantChanged" | "Announcement", _)
        | ("Focus", _, _) => Priority::Addition,
        ("Object", "TextChanged", _) => Priority::MediaAddition,
        ("Object", "TextSelectionChanged", _) => Priority::Media,
        ("Object", "StateChanged", "invalid-entry")
        | ("Object", "PropertyChange", "accessible-description") => Priority::MoreRemoval,
        (
            "Object",
            "ChildrenChanged" | "ModelChanged" | "RowInserted" | "RowReordered" | "RowDeleted"
            | "ColumnInserted" | "ColumnReordered" | "ColumnDeleted" | "BoundsChanged"
            | "TextBoundsChanged" | "VisibleDataChanged",
            _,
        )
        | ("Document", "ContentChanged", _)
        | ("Mouse", "Abs" | "Rel", _) => Priority::Removal,
        _ => priority_remaining(keycode),
    }
}

fn priority_remaining(keycode: &KeyEvent<'_>) -> Priority {
    if geometry_terminal(keycode) {
        Priority::Removal
    } else {
        Priority::Normal
    }
}

fn geometry_terminal(keycode: &KeyEvent<'_>) -> bool {
    keycode.class_kind == "Terminal" && changes_geometry_terminal(keycode.value_type)
}

fn replaceable(keycode: &KeyEvent<'_>) -> bool {
    matches!(
        (keycode.class_kind, keycode.value_type),
        (
            "Object",
            "StateChanged"
                | "PropertyChange"
                | "AttributesChanged"
                | "TextAttributesChanged"
                | "TextCaretMoved"
                | "TextSelectionChanged"
                | "ActiveDescendantChanged"
                | "LinkSelected"
                | "BoundsChanged"
                | "TextBoundsChanged"
                | "VisibleDataChanged"
                | "SelectionChanged"
        ) | (
            "Document",
            "PageChanged"
                | "AttributesChanged"
                | "ContentChanged"
                | "Reload"
                | "LoadStopped"
                | "LoadComplete"
        ) | (
            "Window",
            "PropertyChange"
                | "Minimize"
                | "Maximize"
                | "Restore"
                | "Close"
                | "Reparent"
                | "Move"
                | "Resize"
                | "Shade"
                | "Unshade"
                | "uUshade"
                | "Raise"
                | "Lower"
                | "Restyle"
        ) | ("Mouse", "Abs")
    ) || (keycode.class_kind == "Terminal" && updates_terminal(keycode.value_type))
}

// Each value of these says something of its own. A page that starts and ends loading at once tells
// that it is another load, and what appears and hides at once may be a notice.
fn keeps_each_value(keycode: &KeyEvent<'_>) -> bool {
    matches!(keycode.value_type, "LinkSelected" | "LineChanged")
        || keycode.value_type == "StateChanged" && matches!(keycode.detail, "busy" | "showing")
}

/// The new event overrides the old one.
#[must_use]
pub fn voids(new_item: &KeyEvent<'_>, former: &KeyEvent<'_>) -> bool {
    replaceable(new_item)
        && new_item.accessible_object == former.accessible_object
        && new_item.class_kind == former.class_kind
        && new_item.value_type == former.value_type
        && new_item.detail == former.detail
        && (!keeps_each_value(new_item) || new_item.data1 == former.data1)
        && precedence(new_item) >= precedence(former)
}

/// Marks as no longer current the pending ones that `new` overrides. Returns how many.
pub fn discard_cancelled(pending_items: &mut [Pending<'_>], new_item: &KeyEvent<'_>) -> usize {
    let mut discarded_items = 0_usize;
    for pending in pending_items.iter_mut() {
        if pending.current_state && voids(new_item, &pending.keycode) {
            pending.current_state = false;
            discarded_items = discarded_items.saturating_add(1);
        }
    }
    discarded_items
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::input_event::decode_event;
    use crate::tests_common::input_event;
    use infrastructure_dbus::MessageText;

    const OBJECT: &str = "/org/a11y/atspi/accessible/3";

    // The absolute position replaces the previous one; deltas and transitions are kept.
    #[test]
    fn desktop_input_keeps_relative_movement_and_transitions() {
        for (class, member, detail, expected_priority, coalesces) in [
            ("Mouse", "Abs", "", Priority::Removal, true),
            ("Mouse", "Rel", "", Priority::Removal, false),
            ("Mouse", "Button", "1p", Priority::Normal, false),
            ("Keyboard", "Modifiers", "", Priority::Normal, false),
        ] {
            let first = input_event([class, member], [":1.7", OBJECT], detail, 10, None);
            let second = input_event([class, member], [":1.7", OBJECT], detail, 20, None);
            let prior = key_of(&first);
            let current = key_of(&second);
            assert_eq!(precedence(&current), expected_priority);
            assert_eq!(voids(&current, &prior), coalesces);
        }
    }

    fn key_of(bytes: &[u8]) -> KeyEvent<'_> {
        let correspondence = MessageText::decode_message(bytes).unwrap();
        // The key borrows texts from the message, which lives as long as the bytes.
        let input_event = decode_event(&correspondence).unwrap();
        let keycode = KeyEvent::from(&input_event);
        KeyEvent {
            accessible_object: ReferenceObject {
                sender: keycode.accessible_object.sender,
                path: keycode.accessible_object.path,
            },
            ..keycode
        }
    }

    #[test]
    fn latest_state_for_same_object_replaces_previous() {
        let former = input_event(
            ["Object", "StateChanged"],
            [":1.7", OBJECT],
            "focused",
            1,
            None,
        );
        let new_item = input_event(
            ["Object", "StateChanged"],
            [":1.7", OBJECT],
            "focused",
            0,
            None,
        );
        let mut pending_queue = [Pending {
            keycode: key_of(&former),
            current_state: true,
        }];
        assert_eq!(discard_cancelled(&mut pending_queue, &key_of(&new_item)), 1);
        assert!(!pending_queue[0].current_state);
    }

    // The start of a load is not lost because its end comes in the same batch.
    #[test]
    fn the_start_and_the_end_of_a_load_are_both_kept() {
        let busy = |value| {
            input_event(
                ["Object", "StateChanged"],
                [":1.7", OBJECT],
                "busy",
                value,
                None,
            )
        };
        let (start, end) = (busy(1), busy(0));
        assert!(!voids(&key_of(&end), &key_of(&start)));
        assert!(voids(&key_of(&end), &key_of(&end)));
    }

    #[test]
    fn only_equivalent_events_from_same_window_are_coalesced() {
        for (value_type, detail) in [
            ("PropertyChange", "accessible-name"),
            ("Maximize", ""),
            ("Close", ""),
            ("Reparent", ""),
            ("Move", ""),
            ("Resize", ""),
            ("Shade", ""),
            ("Restyle", ""),
            ("Raise", ""),
            ("Lower", ""),
            ("uUshade", ""),
        ] {
            let former = input_event(["Window", value_type], [":1.7", OBJECT], detail, 0, None);
            let new_item = input_event(["Window", value_type], [":1.7", OBJECT], detail, 1, None);
            let other_object =
                input_event(["Window", value_type], [":1.7", "/otro"], detail, 1, None);
            let other_application =
                input_event(["Window", value_type], [":1.8", OBJECT], detail, 1, None);
            let different = input_event(["Window", "Restore"], [":1.7", OBJECT], detail, 1, None);
            let new_item = key_of(&new_item);
            assert_eq!(precedence(&new_item), Priority::Maximum);
            assert!(voids(&new_item, &key_of(&former)));
            assert!(!voids(&new_item, &key_of(&other_object)));
            assert!(!voids(&new_item, &key_of(&other_application)));
            assert!(!voids(&new_item, &key_of(&different)));
        }
    }

    #[test]
    fn discarding_document_attributes_preserves_object_attributes() {
        let document_value = input_event(
            ["Document", "AttributesChanged"],
            [":1.7", OBJECT],
            "",
            0,
            None,
        );
        let accessible_object = input_event(
            ["Object", "AttributesChanged"],
            [":1.7", OBJECT],
            "",
            0,
            None,
        );
        let keycode = key_of(&document_value);
        assert_eq!(precedence(&keycode), Priority::Normal);
        assert!(voids(&keycode, &key_of(&document_value)));
        assert!(!voids(&keycode, &key_of(&accessible_object)));
    }

    #[test]
    fn document_notices_replace_only_same_type_and_object() {
        for (value_type, tier) in [
            ("ContentChanged", Priority::Removal),
            ("Reload", Priority::Normal),
            ("LoadStopped", Priority::Normal),
            ("LoadComplete", Priority::Normal),
        ] {
            let bytes = input_event(["Document", value_type], [":1.7", OBJECT], "", 0, None);
            let other_item = input_event(["Document", value_type], [":1.7", "/otro"], "", 0, None);
            let page = input_event(["Document", "PageChanged"], [":1.7", OBJECT], "", 0, None);
            let keycode = key_of(&bytes);
            assert_eq!(precedence(&keycode), tier);
            assert!(voids(&keycode, &key_of(&bytes)));
            assert!(!voids(&keycode, &key_of(&other_item)));
            assert!(!voids(&keycode, &key_of(&page)));
        }
    }

    fn descendant(file_path: &str, item_index: i32) -> Vec<u8> {
        input_event(
            ["Object", "ActiveDescendantChanged"],
            [":1.7", file_path],
            "",
            item_index,
            None,
        )
    }

    #[test]
    fn same_container_keeps_only_latest_active_descendant() {
        let previous = descendant(OBJECT, 1);
        let following = descendant(OBJECT, 2);
        let unrelated = descendant("/otro", 2);
        assert!(voids(&key_of(&following), &key_of(&previous)));
        assert!(!voids(&key_of(&unrelated), &key_of(&previous)));
    }

    #[test]
    fn latest_change_to_same_attribute_replaces_previous_change() {
        let former = input_event(
            ["Object", "AttributesChanged"],
            [":1.7", OBJECT],
            "class",
            0,
            None,
        );
        let new_item = input_event(
            ["Object", "AttributesChanged"],
            [":1.7", OBJECT],
            "class",
            0,
            None,
        );
        let other_item = input_event(
            ["Object", "AttributesChanged"],
            [":1.7", OBJECT],
            "level",
            0,
            None,
        );
        assert!(voids(&key_of(&new_item), &key_of(&former)));
        assert!(!voids(&key_of(&other_item), &key_of(&former)));
        assert_eq!(precedence(&key_of(&new_item)), Priority::Normal);
    }

    #[test]
    fn other_object_detail_or_inserted_text_does_not_cancel() {
        let state =
            |source, detail| input_event(["Object", "StateChanged"], source, detail, 1, None);
        let text = || {
            input_event(
                ["Object", "TextChanged"],
                [":1.7", OBJECT],
                "insert",
                0,
                None,
            )
        };
        let former = state([":1.7", OBJECT], "focused");
        let other_object = state([":1.7", "/org/a11y/atspi/accessible/4"], "focused");
        let other_detail = state([":1.7", OBJECT], "checked");
        let other_app = state([":1.8", OBJECT], "focused");
        let (text_old, text_new) = (text(), text());
        let mut pending_queue = [
            Pending {
                keycode: key_of(&former),
                current_state: true,
            },
            Pending {
                keycode: key_of(&text_old),
                current_state: true,
            },
        ];
        for new_item in [&other_object, &other_detail, &other_app, &text_new] {
            assert_eq!(discard_cancelled(&mut pending_queue, &key_of(new_item)), 0);
        }
        assert!(pending_queue.iter().all(|p| p.current_state));
    }

    #[test]
    fn text_selection_merges_repeats_and_goes_before_the_caret() {
        let former = input_event(
            ["Object", "TextSelectionChanged"],
            [":1.7", OBJECT],
            "",
            0,
            None,
        );
        let new_item = input_event(
            ["Object", "TextSelectionChanged"],
            [":1.7", OBJECT],
            "",
            0,
            None,
        );
        let caret = input_event(["Object", "TextCaretMoved"], [":1.7", OBJECT], "", 3, None);
        assert!(voids(&key_of(&new_item), &key_of(&former)));
        assert!(!voids(&key_of(&caret), &key_of(&former)));
        assert!(precedence(&key_of(&new_item)) > precedence(&key_of(&caret)));
    }

    #[test]
    fn announcements_are_never_merged_and_assertive_ones_go_first() {
        let polite = input_event(["Object", "Announcement"], [":1.7", OBJECT], "", 1, None);
        let assertive = input_event(["Object", "Announcement"], [":1.7", OBJECT], "", 2, None);
        let mut pending_queue = [Pending {
            keycode: key_of(&polite),
            current_state: true,
        }];
        assert_eq!(discard_cancelled(&mut pending_queue, &key_of(&polite)), 0);
        assert_eq!(
            discard_cancelled(&mut pending_queue, &key_of(&assertive)),
            0
        );
        assert!(pending_queue[0].current_state);
        assert_eq!(precedence(&key_of(&assertive)), Priority::Maximum);
        assert!(precedence(&key_of(&polite)) < Priority::Maximum);
    }

    #[test]
    fn discarded_pending_item_is_not_counted_twice() {
        let a = input_event(["Object", "TextCaretMoved"], [":1.7", OBJECT], "", 1, None);
        let b = input_event(["Object", "TextCaretMoved"], [":1.7", OBJECT], "", 2, None);
        let mut pending_queue = [Pending {
            keycode: key_of(&a),
            current_state: true,
        }];
        assert_eq!(discard_cancelled(&mut pending_queue, &key_of(&b)), 1);
        assert_eq!(discard_cancelled(&mut pending_queue, &key_of(&b)), 0);
    }

    #[test]
    fn page_change_preserves_latest_value_for_each_document() {
        let former = input_event(["Document", "PageChanged"], [":1.7", OBJECT], "", 3, None);
        let new_item = input_event(["Document", "PageChanged"], [":1.7", OBJECT], "", 4, None);
        let other_item = input_event(["Document", "PageChanged"], [":1.7", "/otro"], "", 5, None);
        let new_item = key_of(&new_item);
        let mut pending_queue = [
            Pending {
                keycode: key_of(&former),
                current_state: true,
            },
            Pending {
                keycode: key_of(&other_item),
                current_state: true,
            },
        ];
        assert_eq!(precedence(&new_item), Priority::Normal);
        assert_eq!(discard_cancelled(&mut pending_queue, &new_item), 1);
        assert!(!pending_queue[0].current_state);
        assert!(pending_queue[1].current_state);
    }

    #[test]
    fn legacy_focus_preserves_priority_without_cancelling_other_events() {
        let legacy = input_event(["Focus", "Focus"], [":1.7", OBJECT], "", 0, None);
        let current_item = input_event(
            ["Object", "StateChanged"],
            [":1.7", OBJECT],
            "focused",
            1,
            None,
        );
        let legacy = key_of(&legacy);
        assert_eq!(precedence(&legacy), Priority::Addition);
        assert!(!voids(&legacy, &legacy));
        assert!(!voids(&legacy, &key_of(&current_item)));
    }

    #[test]
    fn link_selection_replaces_only_same_index() {
        let hyperlink = input_event(["Object", "LinkSelected"], [":1.7", OBJECT], "", 4, None);
        let different = input_event(["Object", "LinkSelected"], [":1.7", OBJECT], "", 3, None);
        let other_object = input_event(["Object", "LinkSelected"], [":1.7", "/otro"], "", 4, None);
        let hyperlink = key_of(&hyperlink);

        assert_eq!(precedence(&hyperlink), Priority::Normal);
        assert!(voids(&hyperlink, &hyperlink));
        assert!(!voids(&hyperlink, &key_of(&different)));
        assert!(!voids(&hyperlink, &key_of(&other_object)));
    }

    #[test]
    fn geometry_and_view_notices_replace_only_matching_notifier() {
        let navigation_target = input_event(
            ["Object", "StateChanged"],
            [":1.7", OBJECT],
            "focused",
            1,
            None,
        );
        for value_type in ["BoundsChanged", "TextBoundsChanged", "VisibleDataChanged"] {
            let former = input_event(["Object", value_type], [":1.7", OBJECT], "", 0, None);
            let new_item = input_event(["Object", value_type], [":1.7", OBJECT], "", 1, None);
            let other_item = input_event(["Object", value_type], [":1.7", "/otro"], "", 1, None);
            let other_app = input_event(["Object", value_type], [":1.8", OBJECT], "", 1, None);
            let new_item = key_of(&new_item);
            assert_eq!(precedence(&new_item), Priority::Removal);
            assert!(voids(&new_item, &key_of(&former)));
            assert!(!voids(&new_item, &key_of(&other_item)));
            assert!(!voids(&new_item, &key_of(&other_app)));
            assert!(!voids(&new_item, &key_of(&navigation_target)));
        }
    }

    #[test]
    fn terminal_geometry_groups_by_object_type_and_emitter() {
        for value_type in ["ColumncountChanged", "LinecountChanged", "CharwidthChanged"] {
            let current_item =
                input_event(["Terminal", value_type], [":1.7", OBJECT], "", 30, None);
            let previous = input_event(["Terminal", value_type], [":1.7", OBJECT], "", 25, None);
            let unrelated = input_event(["Terminal", value_type], [":1.8", OBJECT], "", 25, None);
            let spoken_text =
                input_event(["Terminal", "LineChanged"], [":1.7", OBJECT], "", 25, None);
            let keycode = key_of(&current_item);
            assert_eq!(precedence(&keycode), Priority::Removal);
            assert!(voids(&keycode, &key_of(&previous)));
            assert!(!voids(&keycode, &key_of(&unrelated)));
            assert!(!voids(&keycode, &key_of(&spoken_text)));
        }
    }

    #[test]
    fn line_changes_merge_by_position() {
        let change_event = |text_line| {
            input_event(
                ["Terminal", "LineChanged"],
                [":1.7", OBJECT],
                "",
                text_line,
                None,
            )
        };
        let first_entry = change_event(25);
        let second_entry = change_event(26);
        let first_entry = key_of(&first_entry);
        assert_eq!(precedence(&first_entry), Priority::Normal);
        assert!(voids(&first_entry, &first_entry));
        assert!(!voids(&first_entry, &key_of(&second_entry)));
    }

    #[test]
    fn application_changes_merge_by_terminal() {
        let change_event = |file_path| {
            input_event(
                ["Terminal", "ApplicationChanged"],
                [":1.7", file_path],
                "",
                0,
                None,
            )
        };
        let current_item = change_event(OBJECT);
        let unrelated_entry = change_event("/otra");
        let current_item = key_of(&current_item);
        assert_eq!(precedence(&current_item), Priority::Normal);
        assert!(voids(&current_item, &current_item));
        assert!(!voids(&current_item, &key_of(&unrelated_entry)));
    }

    #[test]
    fn table_changes_accumulate_even_when_repeated() {
        // Reorderings do not carry a snapshot either, which would allow replacing them safely.
        for value_type in [
            "ModelChanged",
            "RowInserted",
            "RowReordered",
            "RowDeleted",
            "ColumnInserted",
            "ColumnReordered",
            "ColumnDeleted",
        ] {
            let bytes = input_event(["Object", value_type], [":1.7", OBJECT], "", 3, None);
            let keycode = key_of(&bytes);
            let mut pending_queue = [Pending {
                keycode,
                current_state: true,
            }];
            assert_eq!(precedence(&keycode), Priority::Removal, "{value_type}");
            assert_eq!(
                discard_cancelled(&mut pending_queue, &keycode),
                0,
                "{value_type}"
            );
            assert!(pending_queue[0].current_state);
        }
    }

    #[test]
    fn priorities_follow_orca_table() {
        let p = |class_kind, value_type, detail, data1| {
            let bytes = input_event(
                [class_kind, value_type],
                [":1.7", OBJECT],
                detail,
                data1,
                None,
            );
            precedence(&key_of(&bytes))
        };
        assert_eq!(p("Window", "Activate", "", 0), Priority::Maximum);
        assert_eq!(p("Object", "Announcement", "", 2), Priority::Maximum);
        assert_eq!(p("Object", "Announcement", "", 1), Priority::Addition);
        assert_eq!(
            p("Object", "StateChanged", "focused", 1),
            Priority::Addition
        );
        assert_eq!(
            p("Object", "TextChanged", "insert", 0),
            Priority::MediaAddition
        );
        assert_eq!(p("Object", "TextSelectionChanged", "", 0), Priority::Media);
        assert_eq!(p("Object", "SelectionChanged", "", 0), Priority::Normal);
        assert_eq!(
            p("Object", "StateChanged", "invalid-entry", 1),
            Priority::MoreRemoval
        );
        assert_eq!(p("Object", "ChildrenChanged", "add", 0), Priority::Removal);
        assert!(
            Priority::Removal < Priority::MoreRemoval && Priority::Addition < Priority::Maximum
        );
    }
}
