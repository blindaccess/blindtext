//! Pure rules for focus changes, selection and logical tree levels.

use crate::{AccessibleObject, ObjectId, Role, State, StateSet};

/// Identifies the accessible name of the GNOME Shell root.
#[must_use]
pub fn is_gnome_shell(application_layer: Option<&str>) -> bool {
    application_layer.is_some_and(|object_name| object_name.eq_ignore_ascii_case("gnome-shell"))
}

/// Recognizes the overview panel that GNOME exposes in English or Spanish.
#[must_use]
pub fn is_view_general(
    application_layer: Option<&str>,
    role: Role,
    object_name: Option<&str>,
) -> bool {
    role == Role::Panel
        && matches!(object_name, Some("Overview" | "Vista general"))
        && is_gnome_shell(application_layer)
}

/// Says whether an ancestor is announced in the first part of a focus.
///
/// The window and the dialog are the context that orients most: they are always said, with their
/// name if they have one. Containers with their own name (panel, group, tab, toolbar, form,
/// section) are said only if they have one: an unnamed panel is layout. Lists, trees, tables and
/// menus are said by their role even without a name, because they change how one navigates inside.
/// The rest (filler, glass or layered panels, the application) never.
#[must_use]
pub const fn must_announce_ancestor(role: Role, has_name: bool) -> bool {
    match role {
        // Always: the window and the dialog orient even without a name; lists, trees, tables and
        // menus change how one navigates inside.
        Role::Pane
        | Role::WindowOfApplication
        | Role::WindowInternal
        | Role::WindowOfMethodOfInput
        | Role::Dialog
        | Role::Alert
        | Role::List
        | Role::FrameOfList
        | Role::ListOfTabs
        | Role::Tree
        | Role::Grid
        | Role::TableInTree
        | Role::Menu
        | Role::MenuPopup
        | Role::BarOfMenus => true,
        Role::Panel
        | Role::ObjectGroup
        | Role::Tab
        | Role::PanelOfOptions
        | Role::BarOfTools
        | Role::InputForm
        | Role::Section => has_name,
        _ => false,
    }
}

/// Skips a layout container that only wraps a single child.
#[must_use]
pub fn collapsible_review_container(object: &AccessibleObject<'_>) -> bool {
    const RETAIN_STATES: [State; 5] = [
        State::Focusable,
        State::Editable,
        State::Selectable,
        State::Expandable,
        State::HasHelpPopup,
    ];
    matches!(
        object.role,
        Role::Padding | Role::Panel | Role::ObjectGroup | Role::Section | Role::ObjectRedundant
    ) && object.amount_children == Some(1)
        && [object.object_name, object.details]
            .into_iter()
            .flatten()
            .all(|text| text.trim().is_empty())
        && !RETAIN_STATES
            .into_iter()
            .any(|state| object.states.includes(state))
}

/// Says whether the role is a window that orients (the same list that announces
/// `debe_anunciar_ancestro`).
#[must_use]
pub const fn is_role_window(role: Role) -> bool {
    matches!(
        role,
        Role::Pane | Role::WindowOfApplication | Role::WindowInternal | Role::WindowOfMethodOfInput
    )
}

/// Says whether the role is a container for which it is worth saying how many children it has when
/// announced.
///
/// These are the containers one walks inside, where the size decides how one navigates: lists, tab
/// lists, trees, tables and menus. The menu bar is left out: its children are few, have names and
/// are discovered by moving; saying how many there are on entering the window adds noise. Windows
/// and dialogs are not either: one does not navigate inside them by children.
#[must_use]
pub const fn carries_amount_of_children(role: Role) -> bool {
    matches!(
        role,
        Role::List
            | Role::FrameOfList
            | Role::ListOfTabs
            | Role::Tree
            | Role::Grid
            | Role::TableInTree
            | Role::Menu
            | Role::MenuPopup
    )
}

/// Says whether a focus repeats the last announcement.
///
/// `anterior` is the last announcement as (window, object) and `actual` is the new focus as
/// (window, object, `es_ventana`). It repeats when:
///
/// - the new object is the same one in the same window: focus left and came back in one movement
///   —the compositor delivers focus events from its own frame in between— and the user would hear
///   the same phrase twice;
/// - the new object is a window already announced as an ancestor of the last announcement: its late
///   focus adds nothing, the child's phrase already named it.
///
/// A different window or a different object is a new focus and is announced.
#[must_use]
pub const fn repeats_focus(
    previous: Option<(ObjectId, ObjectId)>,
    current_item: (ObjectId, ObjectId, bool),
) -> bool {
    match previous {
        Some((pane, accessible_object)) => {
            if current_item.2 {
                // The new object is a window: it repeats if it is the window of the last
                // announcement
                pane.input_value() == current_item.0.input_value()
            } else {
                pane.input_value() == current_item.0.input_value()
                    && accessible_object.input_value() == current_item.1.input_value()
            }
        }
        None => false,
    }
}

/// Says whether a window activation invalidates the last focus announcement.
///
/// `anuncio` is the window of the last announcement and `ventana` the one being activated.
/// `venia_desactivada` says that same window had been deactivated before, and `relevo` that the
/// change happened within the handover window in which the compositor deactivates and reactivates
/// in one movement.
///
/// The announcement is forgotten when the user could have gone elsewhere and come back:
///
/// - the announcement's window was deactivated and is activated again once the handover window has
///   passed;
/// - another window is activated once the handover window has passed.
///
/// Within the handover window nothing is forgotten: focus returning to the same object is the same
/// announcement.
#[must_use]
pub const fn forgets_announcement(
    announcement: Option<ObjectId>,
    pane: ObjectId,
    was_disabled: bool,
    handoff: bool,
) -> bool {
    match announcement {
        Some(announcement) => {
            !handoff && (was_disabled || announcement.input_value() != pane.input_value())
        }
        None => false,
    }
}

/// Returns the current ancestors, starting from the first one that differs from the previous focus.
///
/// `anteriores` and `actuales` are chains of parents, ordered from the root down to the parent, and
/// always exclude the corresponding focus. A visual parent is not considered a logical ancestor
/// unless the calling layer has set it.
#[must_use]
pub fn ancestors_new<'a>(preceding: &[ObjectId], current_items: &'a [ObjectId]) -> &'a [ObjectId] {
    // A new window can speak before its upper ancestors are known.
    let start = preceding
        .first()
        .and_then(|first| current_items.iter().position(|id| id == first))
        .unwrap_or(0);
    let common = preceding
        .iter()
        .zip(&current_items[start..])
        .take_while(|(previous, current_item)| previous == current_item)
        .count();
    &current_items[start + common..]
}

/// Removes `seleccionado` when it is redundant: selection follows focus, and this one has focus.
///
/// Only modifies the received copy; other states and unknown bits are kept.
#[must_use]
pub fn filter_state_selected(states: StateSet, selection_continues_focus: bool) -> StateSet {
    if selection_continues_focus && states.includes(State::Focused) {
        let mut filtered_items = states;
        filtered_items.remove_from(State::Picked);
        filtered_items
    } else {
        states
    }
}

/// Selects measurement targets that the user can focus on screen.
#[must_use]
pub fn allows_simular_focus(states: StateSet) -> bool {
    [
        State::Focusable,
        State::EnabledState,
        State::Visible,
        State::VisibleInScreen,
    ]
    .into_iter()
    .all(|current_status| states.includes(current_status))
}

/// Computes the one-based level from the number of logical ancestors.
///
/// Explicitly receives logical ancestors; does not infer the level from visual parents.
#[must_use]
pub const fn level_tree_logical(amount_ancestors_logical: usize) -> Option<usize> {
    amount_ancestors_logical.checked_add(1)
}

#[cfg(test)]
mod tests_of_ancestors {
    use super::must_announce_ancestor;
    use crate::Role;

    #[test]
    fn window_and_dialog_are_always_announced() {
        assert!(must_announce_ancestor(Role::Pane, true));
        assert!(must_announce_ancestor(Role::Pane, false));
        assert!(must_announce_ancestor(Role::Dialog, true));
        assert!(must_announce_ancestor(Role::Dialog, false));
        assert!(must_announce_ancestor(Role::Alert, false));
        assert!(must_announce_ancestor(Role::WindowInternal, false));
    }

    #[test]
    fn named_containers_are_announced_only_when_named() {
        for role in [
            Role::Panel,
            Role::ObjectGroup,
            Role::Tab,
            Role::BarOfTools,
            Role::InputForm,
            Role::Section,
        ] {
            assert!(must_announce_ancestor(role, true), "{role:?} con nombre");
            assert!(!must_announce_ancestor(role, false), "{role:?} sin nombre");
        }
    }

    #[test]
    fn lists_trees_tables_and_menus_use_their_role_names() {
        for role in [
            Role::List,
            Role::Tree,
            Role::Grid,
            Role::Menu,
            Role::BarOfMenus,
        ] {
            assert!(must_announce_ancestor(role, false), "{role:?} sin nombre");
        }
    }

    #[test]
    fn layout_and_application_are_never_announced() {
        for role in [
            Role::Padding,
            Role::PanelRoot,
            Role::PanelOfGlass,
            Role::PanelInLayers,
            Role::Separator,
            Role::ApplicationInstance,
        ] {
            assert!(!must_announce_ancestor(role, true), "{role:?}");
            assert!(!must_announce_ancestor(role, false), "{role:?}");
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::{
        ancestors_new, carries_amount_of_children, filter_state_selected, forgets_announcement,
        is_role_window, level_tree_logical, must_announce_ancestor, repeats_focus,
    };
    use crate::{ObjectId, Role, State, StateSet};

    fn id(input_value: u32) -> ObjectId {
        ObjectId::new_item(input_value).unwrap()
    }

    #[test]
    fn returns_suffix_after_branch_or_ancestor_change() {
        let preceding = [id(1), id(2), id(3)];
        let current_items = [id(1), id(4), id(5)];
        assert_eq!(
            ancestors_new(&preceding, &current_items),
            &current_items[1..]
        );

        let preceding = [id(1), id(2)];
        let current_items = [id(1), id(2), id(3)];
        assert_eq!(
            ancestors_new(&preceding, &current_items),
            &current_items[2..]
        );
    }

    #[test]
    fn sibling_changes_add_no_ancestors_and_parent_changes_use_parent_chain() {
        // Sibling focuses share the same parent chain.
        let parents_focus_previous = [id(1), id(2)];
        let parents_focus_sibling = [id(1), id(2)];
        assert_eq!(
            ancestors_new(&parents_focus_previous, &parents_focus_sibling),
            &[]
        );

        // When moving up to the parent, its own chain excludes that new focus.
        let parents_focus_ancestor = [id(1)];
        assert_eq!(
            ancestors_new(&parents_focus_previous, &parents_focus_ancestor),
            &[]
        );
    }

    #[test]
    fn returns_no_ancestors_without_change_or_focus_parent() {
        let file_path = [id(1), id(2)];
        assert_eq!(ancestors_new(&file_path, &file_path), &[]);
        assert_eq!(ancestors_new(&[], &[]), &[]);

        let focus_in_ancestor = [id(1)];
        assert_eq!(ancestors_new(&file_path, &focus_in_ancestor), &[]);
    }

    // The list spoke before its window was known, so the next row adds nothing.
    #[test]
    fn incomplete_chain_does_not_repeat_the_window() {
        let (application, window, list, group) = (id(1), id(2), id(3), id(4));
        assert_eq!(ancestors_new(&[list], &[application, window, list]), &[]);
        assert_eq!(
            ancestors_new(&[window, list], &[application, window, group]),
            &[group]
        );
        assert_eq!(
            ancestors_new(&[list], &[application, window]),
            &[application, window]
        );
    }

    #[test]
    fn preserves_independent_or_unfocused_object_selection() {
        let bit_unknown = 1_u64 << 60;
        let mut states = StateSet::desde_bits(bit_unknown);
        states.insert_item(State::Picked);
        states.insert_item(State::Focused);

        let selection_independent = filter_state_selected(states, false);
        assert!(selection_independent.includes(State::Picked));
        assert!(selection_independent.includes(State::Focused));
        assert_eq!(selection_independent, states);

        let without_focus = StateSet::desde_bits(bit_unknown | (1_u64 << 23));
        let filtered_items = filter_state_selected(without_focus, true);
        assert!(filtered_items.includes(State::Picked));
        assert_eq!(filtered_items, without_focus);
    }

    #[test]
    fn skips_redundant_selection_without_changing_mirror_copy() {
        let bit_unknown = 1_u64 << 60;
        let mut states = StateSet::desde_bits(bit_unknown);
        states.insert_item(State::Picked);
        states.insert_item(State::Focused);
        let presented_items = filter_state_selected(states, true);
        assert!(!presented_items.includes(State::Picked));
        assert!(presented_items.includes(State::Focused));
        assert_eq!(presented_items.bits(), bit_unknown | (1_u64 << 12));
        assert!(states.includes(State::Picked));
    }

    #[test]
    fn calculates_one_based_level_and_detects_overflow() {
        assert_eq!(level_tree_logical(0), Some(1));
        assert_eq!(level_tree_logical(4), Some(5));
        assert_eq!(level_tree_logical(usize::MAX), None);
    }

    #[test]
    fn returning_focus_to_same_object_is_not_repeated() {
        let accessible_object = ObjectId::new_item(7).expect("id no nulo");
        let pane = ObjectId::new_item(3).expect("id no nulo");
        let other_item = ObjectId::new_item(8).expect("id no nulo");
        let other_window = ObjectId::new_item(4).expect("id no nulo");
        // Without a previous announcement, it is never a repeat
        assert!(!repeats_focus(None, (pane, accessible_object, false)));
        // Same object in the same window: it is the same phrase
        assert!(repeats_focus(
            Some((pane, accessible_object)),
            (pane, accessible_object, false)
        ));
        // Another object in the same window is a new focus
        assert!(!repeats_focus(
            Some((pane, accessible_object)),
            (pane, other_item, false)
        ));
        // The same object in another window too
        assert!(!repeats_focus(
            Some((pane, accessible_object)),
            (other_window, accessible_object, false)
        ));
        // The late focus of the window already announced with its child is not repeated
        assert!(repeats_focus(
            Some((pane, accessible_object)),
            (pane, pane, true)
        ));
        // The one from another window does
        assert!(!repeats_focus(
            Some((pane, accessible_object)),
            (other_window, other_window, true)
        ));
        // And without a previous announcement, it is not discarded either
        assert!(!repeats_focus(None, (pane, pane, true)));
    }

    #[test]
    fn reentering_same_window_after_deactivation_is_announced() {
        let pane = ObjectId::new_item(3).expect("id no nulo");
        let data_field = ObjectId::new_item(7).expect("id no nulo");
        // The user went to another application and came back: the announcement is forgotten and the
        // new focus is not treated as a repeat
        assert!(forgets_announcement(Some(pane), pane, true, false));
        let announcement = None;
        assert!(!repeats_focus(announcement, (pane, data_field, false)));
        // And the late focus from the compositor's frame still does not repeat
        assert!(repeats_focus(
            Some((pane, data_field)),
            (pane, data_field, false)
        ));
    }

    #[test]
    fn compositor_handoff_and_same_window_preserve_announcement() {
        let pane = ObjectId::new_item(3).expect("id no nulo");
        let another_item = ObjectId::new_item(4).expect("id no nulo");
        // Within the handover window nothing is forgotten: it is the same compositor movement
        assert!(!forgets_announcement(Some(pane), pane, true, true));
        assert!(!forgets_announcement(Some(pane), another_item, false, true));
        // Once the handover window has passed, activating another window does change the context
        assert!(forgets_announcement(Some(pane), another_item, false, false));
        // Reactivating the same window without it having been deactivated says nothing new
        assert!(!forgets_announcement(Some(pane), pane, false, false));
        // Without a previous announcement there is nothing to forget
        assert!(!forgets_announcement(None, another_item, true, false));
    }

    #[test]
    fn traversed_containers_report_their_child_count() {
        for role in [
            Role::List,
            Role::ListOfTabs,
            Role::Tree,
            Role::Grid,
            Role::TableInTree,
            Role::Menu,
            Role::MenuPopup,
        ] {
            assert!(carries_amount_of_children(role), "{role:?}");
        }
        // The menu bar and containers not navigated by children, no
        for role in [
            Role::BarOfMenus,
            Role::Pane,
            Role::Dialog,
            Role::Alert,
            Role::Panel,
            Role::ObjectGroup,
            Role::Tab,
            Role::InputForm,
            Role::ApplicationInstance,
        ] {
            assert!(!carries_amount_of_children(role), "{role:?}");
        }
    }

    #[test]
    fn windows_follow_ancestor_rule() {
        for role in [
            Role::Pane,
            Role::WindowOfApplication,
            Role::WindowInternal,
            Role::WindowOfMethodOfInput,
        ] {
            assert!(is_role_window(role), "{role:?}");
            assert!(must_announce_ancestor(role, false), "{role:?}");
        }
        assert!(!is_role_window(Role::Panel));
        assert!(!is_role_window(Role::Dialog));
    }
}

#[cfg(test)]
mod tests_of_view_general {
    use super::{Role, is_view_general};

    #[test]
    fn only_gnome_shell_overview_panel_is_general_view() {
        assert!(is_view_general(
            Some("gnome-shell"),
            Role::Panel,
            Some("Overview")
        ));
        assert!(is_view_general(
            Some("GNOME-SHELL"),
            Role::Panel,
            Some("Vista general")
        ));
        assert!(!is_view_general(
            Some("gnome-shell-ajeno"),
            Role::Panel,
            Some("Overview")
        ));
        // Another role is not the overview
        assert!(!is_view_general(
            Some("gnome-shell"),
            Role::Pane,
            Some("Overview")
        ));
        // otro nombre tampoco
        assert!(!is_view_general(
            Some("gnome-shell"),
            Role::Panel,
            Some("Notification list")
        ));
        // A panel with the same name in another application is not announced by this rule
        assert!(!is_view_general(
            Some("firefox"),
            Role::Panel,
            Some("Overview")
        ));
        assert!(!is_view_general(None, Role::Panel, Some("Overview")));
    }
}

#[cfg(test)]
mod tests_of_review_containers {
    use super::collapsible_review_container;
    use crate::{AccessibleObject, Attributes, ObjectId, Role, State, StateSet};

    // The navigator keeps named groups, controls, and groups with several children.
    #[test]
    fn collapses_only_an_unnamed_layout_wrapper() {
        let Some(id) = ObjectId::new_item(1) else {
            unreachable!("identificador de prueba");
        };
        let mut object = AccessibleObject {
            id,
            role: Role::Panel,
            states: StateSet::default(),
            object_name: None,
            details: None,
            parent_node: None,
            amount_children: Some(1),
            size_of_group: None,
            index_in_parent: None,
            attributes: Attributes::default(),
        };

        assert!(collapsible_review_container(&object));
        object.object_name = Some("Preferencias");
        assert!(!collapsible_review_container(&object));
        object.object_name = None;
        object.amount_children = Some(2);
        assert!(!collapsible_review_container(&object));
        object.amount_children = Some(1);
        object.states.insert_item(State::Focusable);
        assert!(!collapsible_review_container(&object));
    }
}

/// Returns a recognizable activation action with no same-name duplicate at its priority.
#[must_use]
pub fn default_activation_index<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<usize> {
    // The last group is the only activation that browsers and Qt give to links and boxes.
    const PRIORITIES: [&[&str]; 4] = [
        &["activate", "activar"],
        &["click", "hacer clic"],
        &["press", "pulsar"],
        &["jump", "open", "check", "uncheck", "select", "toggle"],
    ];
    let mut best = None;
    let mut ambiguous = false;
    for (index, name) in names.into_iter().enumerate() {
        let Some(rank) = PRIORITIES.iter().position(|aliases| {
            aliases
                .iter()
                .any(|alias| name.trim().eq_ignore_ascii_case(alias))
        }) else {
            continue;
        };
        match best {
            Some((existing, _)) if existing < rank => {}
            Some((existing, _)) if existing == rank => ambiguous = true,
            _ => {
                best = Some((rank, index));
                ambiguous = false;
            }
        }
    }
    if ambiguous {
        None
    } else {
        best.map(|(_, index)| index)
    }
}

#[cfg(test)]
mod tests_of_default_activation {
    use super::default_activation_index;

    // Keeps the published index and rejects foreign or ambiguous actions.
    #[test]
    fn selects_an_unambiguous_activation() {
        assert_eq!(
            default_activation_index(["dismiss", "click", "activate"]),
            Some(2)
        );
        assert_eq!(default_activation_index(["Éditer", " Pulsar "]), Some(1));
        assert_eq!(default_activation_index(["dismiss", "delete"]), None);
        assert_eq!(default_activation_index(["click", "click", "press"]), None);
    }

    // A link jumps and a box is checked; none of them offers a click by name.
    #[test]
    fn selects_the_activation_of_links_and_boxes() {
        for name in ["jump", "Toggle", "check", "uncheck", "select", "open"] {
            assert_eq!(default_activation_index([name, "showContextMenu"]), Some(0));
        }
        assert_eq!(default_activation_index(["jump", "click"]), Some(1));
        assert_eq!(default_activation_index(["check", "open"]), None);
    }
}
