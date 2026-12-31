//! pure information order; texts and technology belong to other layers.

use crate::{AccessibleObject, ObjectId, Role, State, StateSet};

/// one-based position, validated within a group of known size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupPosition {
    number: u32,
    total: u32,
}

impl GroupPosition {
    /// converts a zero-based index; rejects empty groups and external indices.
    #[must_use]
    pub const fn from_index(item_index: u32, total: u32) -> Option<Self> {
        if item_index < total {
            Some(Self {
                number: item_index + 1,
                total,
            })
        } else {
            None
        }
    }

    /// one-based position within the group.
    #[must_use]
    pub const fn number(self) -> u32 {
        self.number
    }

    /// total number of elements of the group.
    #[must_use]
    pub const fn total(self) -> u32 {
        self.total
    }
}

/// semantic unit that messages later converts into spoken language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentationData<'a> {
    Ancestor(ObjectId),
    Name(&'a str),
    Role(Role),
    State(State),
    /// a state that is said by its absence: «no marcado», «no disponible».
    StateAbsent(State),
    Position(GroupPosition),
    Description(&'a str),
}

/// roles that carry a mark: a checkbox without the `tagged` state is said «no marcada».
const fn role_allows_marked(role: Role) -> bool {
    matches!(
        role,
        Role::CheckboxOfVerification
            | Role::ButtonOfToggle
            | Role::ElementOfMenuWithCheckbox
            | Role::Switch
    )
}

/// roles that can be disabled: without the `sensible` state they are said «no disponible».
const fn role_can_be_disabled(role: Role) -> bool {
    matches!(
        role,
        Role::ControlButton
            | Role::ButtonWithMenu
            | Role::ButtonOfToggle
            | Role::CheckboxOfVerification
            | Role::ButtonOfOption
            | Role::FrameCombined
            | Role::FieldOfText
            | Role::FieldOfPassword
            | Role::FieldNumeric
            | Role::ControlSlider
            | Role::Dial
            | Role::EditorOfDate
            | Role::ElementOfMenu
            | Role::ElementOfMenuWithCheckbox
            | Role::ElementOfMenuOfOption
            | Role::ElementOfMenuDetachable
            | Role::Link
            | Role::Switch
            | Role::ColorSelector
            | Role::SelectorOfSource
    )
}

/// says whether the absence of a state is said with its own phrase: «no marcado», «no disponible»,
/// «no seleccionado», «no presionado». It is the only rule for absences, the same on focus and on
/// change (`state_transition`). A `Verifiable` object carries the mark even if its role does not
/// promise it.
pub(crate) const fn says_per_absence(role: Role, states: StateSet, current_status: State) -> bool {
    if states.includes(current_status) {
        return false;
    }
    match current_status {
        State::Marked => {
            // a button that is pressed says so, and has no other mark
            let is_pressed =
                matches!(role, Role::ButtonOfToggle) && states.includes(State::Pressed);
            !is_pressed
                && (role_allows_marked(role) || states.includes(State::Verifiable))
                && !states.includes(State::Indeterminate)
        }
        State::Sensitive => role_can_be_disabled(role),
        State::Picked => states.includes(State::Selectable),
        State::Pressed => matches!(role, Role::ButtonOfToggle),
        _ => false,
    }
}

/// Resolves the states that depend on another capability of the object.
pub(crate) const fn allows_say_state(states: StateSet, current_status: State) -> bool {
    match current_status {
        State::Collapsed => states.includes(State::Expandable),
        State::Editable => !states.includes(State::OnlyReading),
        State::Marked => !states.includes(State::Indeterminate),
        _ => true,
    }
}

/// An object that is declared both expanded and collapsed: how it is stays unknown until it says one.
pub(crate) const fn contradicts_itself(states: StateSet, current_status: State) -> bool {
    matches!(current_status, State::Collapsed | State::ExpandedState)
        && states.includes(State::Collapsed)
        && states.includes(State::ExpandedState)
}

/// An expandable object that is declared neither expanded nor collapsed is collapsed.
pub(crate) const fn implicitly_collapsed(states: StateSet) -> bool {
    states.includes(State::Expandable)
        && !states.includes(State::ExpandedState)
        && !states.includes(State::Collapsed)
}

/// the states that are said by their absence on focus, after those present.
fn states_missing(
    accessible_object: AccessibleObject<'_>,
) -> impl Iterator<Item = PresentationData<'_>> {
    implicitly_collapsed(accessible_object.states)
        .then_some(PresentationData::State(State::Collapsed))
        .into_iter()
        .chain(
            [State::Marked, State::Sensitive]
                .into_iter()
                .filter(move |current_status| {
                    says_per_absence(
                        accessible_object.role,
                        accessible_object.states,
                        *current_status,
                    )
                })
                .map(PresentationData::StateAbsent),
        )
}

/// position is announced only for list item, menu item, tab, tree item and radio button. Other
/// roles may have index or group by metadata, but they do not receive that announcement.
const fn role_allows_position(role: Role) -> bool {
    matches!(
        role,
        Role::ElementOfList
            | Role::ElementOfMenu
            | Role::Tab
            | Role::ElementOfTree
            | Role::ButtonOfOption
    )
}

/// presents new ancestors, name, role, states, position and description, in that order.
///
/// The caller first filters out redundant selection and already announced ancestors. Internal
/// states are omitted when translated into messages. Empty strings and unknown position data do not
/// produce an element. It does not copy nor reserve memory.
pub fn sort_presentation<'a>(
    ancestor_nodes: &'a [ObjectId],
    accessible_object: AccessibleObject<'a>,
) -> impl Iterator<Item = PresentationData<'a>> + 'a {
    let item_position = if role_allows_position(accessible_object.role) {
        accessible_object
            .index_in_parent
            .zip(accessible_object.size_of_group)
            .and_then(|(item_index, total)| GroupPosition::from_index(item_index, total))
    } else {
        None
    };
    ancestor_nodes
        .iter()
        .copied()
        .map(PresentationData::Ancestor)
        .chain(
            accessible_object
                .object_name
                .filter(|spoken_text| !spoken_text.is_empty())
                .map(PresentationData::Name),
        )
        .chain(Some(PresentationData::Role(accessible_object.role)))
        .chain((0..64).filter_map(move |item_index| {
            State::from_value(item_index)
                .filter(|current_status| {
                    accessible_object.states.includes(*current_status)
                        && allows_say_state(accessible_object.states, *current_status)
                        && !contradicts_itself(accessible_object.states, *current_status)
                })
                .map(PresentationData::State)
        }))
        .chain(states_missing(accessible_object))
        .chain(item_position.map(PresentationData::Position))
        .chain(
            accessible_object
                .details
                .filter(|spoken_text| !spoken_text.is_empty())
                .map(PresentationData::Description),
        )
}

/// ancestors that a presentation traversal keeps as segments; those beyond that are counted as
/// discarded. The focus path does not pass ancestors; the cap leaves room for a real deep tree
/// without enlarging each focus's array.
pub const MAXIMUM_ANCESTORS: usize = 8;

/// capacity of [`SegmentsPresentation`]: the eight ancestors plus name, role, the 64 states that
/// [`sort_presentation`] enumerates, the two absent states, position and description. This way
/// no datum admitted by the iterator is lost, and the states are not truncated.
pub const CAPACITY_SEGMENTS: usize = MAXIMUM_ANCESTORS + 70;

/// presentation data gathered into a fixed array, without reserving memory.
///
/// Filled just once from [`sort_presentation`]; the data borrow the mirror's strings, they do
/// not copy them. If the iterator produces more elements than `N`, it keeps the first ones and
/// counts the rest in `discarded_items`.
pub struct SegmentsPresentation<'a, const N: usize> {
    project_data: [Option<PresentationData<'a>>; N],
    length: usize,
    discarded_items: usize,
}

impl<const N: usize> Default for SegmentsPresentation<'_, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a, const N: usize> SegmentsPresentation<'a, N> {
    /// empty array, no reservations.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            project_data: [None; N],
            length: 0,
            discarded_items: 0,
        }
    }

    /// fills the segments with what `sort_presentation` produces for the object.
    #[must_use]
    pub fn populate(
        ancestor_nodes: &'a [ObjectId],
        accessible_object: AccessibleObject<'a>,
    ) -> Self {
        let mut segment_collection = Self::new();
        for data_record in sort_presentation(ancestor_nodes, accessible_object) {
            if segment_collection.length < N {
                segment_collection.project_data[segment_collection.length] = Some(data_record);
                segment_collection.length += 1;
            } else {
                segment_collection.discarded_items += 1;
            }
        }
        segment_collection
    }

    /// the data in presentation order.
    pub fn iter(&self) -> impl Iterator<Item = PresentationData<'a>> + '_ {
        self.project_data
            .iter()
            .take(self.length)
            .flatten()
            .copied()
    }

    /// stored data.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.length
    }

    /// `true` if no data was stored.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.length == 0
    }

    /// data that did not fit for lack of room.
    #[must_use]
    pub const fn discarded_items(&self) -> usize {
        self.discarded_items
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;
    use crate::Attributes;

    #[test]
    fn validates_position_without_overflow_at_boundary() {
        assert_eq!(GroupPosition::from_index(0, 0), None);
        assert_eq!(GroupPosition::from_index(3, 3), None);
        let item_position = GroupPosition::from_index(2, 10).unwrap();
        assert_eq!((item_position.number(), item_position.total()), (3, 10));
        assert_eq!(
            GroupPosition::from_index(u32::MAX - 1, u32::MAX)
                .unwrap()
                .number(),
            u32::MAX
        );
        assert_eq!(GroupPosition::from_index(u32::MAX, u32::MAX), None);
    }

    #[test]
    fn sorts_data_and_omits_missing_information_without_losing_description() {
        let id = ObjectId::new(1).unwrap();
        let mut states = StateSet::default();
        states.insert_item(State::Marked);
        let accessible_object = AccessibleObject {
            id,
            role: Role::ElementOfList,
            states,
            object_name: Some("guardar"),
            details: Some("conservar documento"),
            parent_node: None,
            amount_children: Some(0),
            size_of_group: Some(10),
            index_in_parent: Some(2),
            attributes: Attributes::default(),
        };
        let item_position = GroupPosition::from_index(2, 10).unwrap();
        assert_eq!(
            sort_presentation(&[id], accessible_object).collect::<Vec<_>>(),
            [
                PresentationData::Ancestor(id),
                PresentationData::Name("guardar"),
                PresentationData::Role(Role::ElementOfList),
                PresentationData::State(State::Marked),
                PresentationData::Position(item_position),
                PresentationData::Description("conservar documento"),
            ]
        );
        let blank = AccessibleObject {
            object_name: Some(""),
            details: None,
            states: StateSet::from_bits(1 << 63),
            amount_children: None,
            size_of_group: None,
            ..accessible_object
        };
        assert_eq!(
            sort_presentation(&[], blank).collect::<Vec<_>>(),
            [PresentationData::Role(Role::ElementOfList),]
        );
    }

    #[test]
    fn position_uses_group_size_not_own_children() {
        let id = ObjectId::new(1).unwrap();
        let accessible_object = AccessibleObject {
            id,
            role: Role::ElementOfList,
            states: StateSet::default(),
            object_name: None,
            details: None,
            parent_node: None,
            amount_children: Some(0),
            size_of_group: Some(10),
            index_in_parent: Some(2),
            attributes: Attributes::default(),
        };
        let item_position = PresentationData::Position(GroupPosition::from_index(2, 10).unwrap());
        assert!(
            sort_presentation(&[], accessible_object)
                .any(|data_record| data_record == item_position)
        );

        let with_children = AccessibleObject {
            amount_children: Some(7),
            ..accessible_object
        };
        assert!(
            sort_presentation(&[], with_children).any(|data_record| data_record == item_position)
        );
    }

    #[test]
    fn omits_position_when_group_is_missing_or_index_is_out_of_range() {
        let id = ObjectId::new(1).unwrap();
        let base = AccessibleObject {
            id,
            role: Role::ElementOfList,
            states: StateSet::default(),
            object_name: None,
            details: None,
            parent_node: None,
            amount_children: Some(0),
            size_of_group: None,
            index_in_parent: Some(2),
            attributes: Attributes::default(),
        };
        assert!(
            !sort_presentation(&[], base)
                .any(|data_record| matches!(data_record, PresentationData::Position(_)))
        );
        let outside = AccessibleObject {
            size_of_group: Some(2),
            ..base
        };
        assert!(
            !sort_presentation(&[], outside)
                .any(|data_record| matches!(data_record, PresentationData::Position(_)))
        );
    }

    #[test]
    fn unchecked_checkbox_reports_absence_but_checked_does_not() {
        let base = AccessibleObject {
            id: ObjectId::new(1).unwrap(),
            role: Role::CheckboxOfVerification,
            states: StateSet::default(),
            object_name: Some("Recordar"),
            details: None,
            parent_node: None,
            amount_children: None,
            size_of_group: None,
            index_in_parent: None,
            attributes: Attributes::default(),
        };
        let without_mark: Vec<_> = sort_presentation(&[], base)
            .filter(|data_record| matches!(data_record, PresentationData::StateAbsent(_)))
            .collect();
        assert_eq!(
            without_mark,
            [
                PresentationData::StateAbsent(State::Marked),
                PresentationData::StateAbsent(State::Sensitive),
            ]
        );
        let mut flagged = base.states;
        flagged.insert_item(State::Marked);
        flagged.insert_item(State::Sensitive);
        let flagged = AccessibleObject {
            states: flagged,
            ..base
        };
        assert!(
            !sort_presentation(&[], flagged)
                .any(|data_record| matches!(data_record, PresentationData::StateAbsent(_)))
        );
    }

    #[test]
    fn expandable_without_expanded_is_collapsed_and_mixed_box_is_not_unchecked() {
        let mut states = StateSet::default();
        states.insert_item(State::Expandable);
        states.insert_item(State::Sensitive);
        let button = AccessibleObject {
            id: ObjectId::new(1).unwrap(),
            role: Role::ControlButton,
            states,
            object_name: Some("Detalles"),
            details: None,
            parent_node: None,
            amount_children: None,
            size_of_group: None,
            index_in_parent: None,
            attributes: Attributes::default(),
        };
        assert!(
            sort_presentation(&[], button)
                .any(|data_record| data_record == PresentationData::State(State::Collapsed))
        );
        let mut expanded = states;
        expanded.insert_item(State::ExpandedState);
        let expanded = AccessibleObject {
            states: expanded,
            ..button
        };
        assert!(
            !sort_presentation(&[], expanded)
                .any(|data_record| data_record == PresentationData::State(State::Collapsed))
        );
        let mut mixed = StateSet::default();
        mixed.insert_item(State::Indeterminate);
        mixed.insert_item(State::Sensitive);
        let checkbox = AccessibleObject {
            role: Role::CheckboxOfVerification,
            states: mixed,
            ..button
        };
        assert!(
            !sort_presentation(&[], checkbox)
                .any(|data_record| data_record == PresentationData::StateAbsent(State::Marked))
        );
    }

    // A box with both marks is only partly checked.
    #[test]
    fn a_partly_checked_box_is_not_checked_too() {
        let mut states = StateSet::default();
        for state in [State::Sensitive, State::Indeterminate, State::Marked] {
            states.insert_item(state);
        }
        let checkbox = AccessibleObject {
            id: ObjectId::new(1).unwrap(),
            role: Role::CheckboxOfVerification,
            states,
            object_name: None,
            details: None,
            parent_node: None,
            amount_children: None,
            size_of_group: None,
            index_in_parent: None,
            attributes: crate::Attributes::default(),
        };
        let is_told = |state| {
            sort_presentation(&[], checkbox).any(|data| data == PresentationData::State(state))
        };
        assert!(is_told(State::Indeterminate) && !is_told(State::Marked));
    }

    // Both ends at once tell nothing, and each one alone is told.
    #[test]
    fn an_object_that_contradicts_itself_tells_no_end() {
        let ends = [State::Collapsed, State::ExpandedState];
        for told in [&ends[..], &ends[..1], &ends[1..]] {
            let mut states = StateSet::default();
            states.insert_item(State::Expandable);
            states.insert_item(State::Sensitive);
            for end in told {
                states.insert_item(*end);
            }
            let button = AccessibleObject {
                id: ObjectId::new(1).unwrap(),
                role: Role::ControlButton,
                states,
                object_name: None,
                details: None,
                parent_node: None,
                amount_children: None,
                size_of_group: None,
                index_in_parent: None,
                attributes: Attributes::default(),
            };
            let said = sort_presentation(&[], button).filter_map(|data_record| match data_record {
                PresentationData::State(state) if ends.contains(&state) => Some(state),
                _ => None,
            });
            let said: Vec<_> = said.collect();
            let expected = if told.len() == 1 { told } else { &[] };
            assert_eq!(said, expected);
        }
    }

    #[test]
    fn disabled_button_says_unavailable_while_enabled_button_does_not() {
        let base = AccessibleObject {
            id: ObjectId::new(1).unwrap(),
            role: Role::ControlButton,
            states: StateSet::default(),
            object_name: Some("Aceptar"),
            details: None,
            parent_node: None,
            amount_children: None,
            size_of_group: None,
            index_in_parent: None,
            attributes: Attributes::default(),
        };
        assert!(
            sort_presentation(&[], base)
                .any(|data_record| data_record == PresentationData::StateAbsent(State::Sensitive))
        );
        let mut enabled = base.states;
        enabled.insert_item(State::Sensitive);
        let enabled = AccessibleObject {
            states: enabled,
            ..base
        };
        assert!(
            !sort_presentation(&[], enabled)
                .any(|data_record| matches!(data_record, PresentationData::StateAbsent(_)))
        );
    }

    #[test]
    fn segments_preserve_order_and_count_unfitted_items() {
        let id = ObjectId::new(1).unwrap();
        let mut states = StateSet::default();
        states.insert_item(State::Marked);
        states.insert_item(State::Editable);
        let accessible_object = AccessibleObject {
            id,
            role: Role::ElementOfList,
            states,
            object_name: Some("guardar"),
            details: Some("conserva el documento"),
            parent_node: None,
            amount_children: Some(0),
            size_of_group: Some(10),
            index_in_parent: Some(2),
            attributes: Attributes::default(),
        };
        let ancestor_nodes = [id];
        let segment_collection =
            SegmentsPresentation::<CAPACITY_SEGMENTS>::populate(&ancestor_nodes, accessible_object);
        assert_eq!(segment_collection.discarded_items(), 0);
        assert_eq!(
            segment_collection.iter().collect::<Vec<_>>(),
            sort_presentation(&ancestor_nodes, accessible_object).collect::<Vec<_>>()
        );

        let small_objects = SegmentsPresentation::<3>::populate(&ancestor_nodes, accessible_object);
        assert_eq!(small_objects.len(), 3);
        assert_eq!(
            small_objects.discarded_items(),
            segment_collection.len() - 3
        );
        assert!(!small_objects.is_empty());
        assert!(SegmentsPresentation::<CAPACITY_SEGMENTS>::new().is_empty());
    }

    #[test]
    fn role_without_semantic_position_suppresses_announcement() {
        let id = ObjectId::new(1).unwrap();
        let accessible_object = AccessibleObject {
            id,
            role: Role::ControlButton,
            states: StateSet::default(),
            object_name: None,
            details: None,
            parent_node: None,
            amount_children: Some(0),
            size_of_group: Some(10),
            index_in_parent: Some(2),
            attributes: Attributes::default(),
        };
        assert!(
            !sort_presentation(&[], accessible_object)
                .any(|data_record| matches!(data_record, PresentationData::Position(_)))
        );
    }
}
