//! bit table of the at-spi states and conversion of the integers of `GetState`.
//!
//! `GetState` returns `au`: two 32-bit integers. the first carries bits 0 to 31 and the second bits
//! 32 to 63; bit `n` is the state of value `n`. values from
//! `docs/referencia/04-atspi-enumeraciones.md` (at-spi2-core 2.62.0).

use domain::{State, StateSet};
#[cfg(any(target_os = "linux", test))]
use infrastructure_dbus::MessageText;
use infrastructure_dbus::{Amount, ErrorCable, List};

/// number of states defined by at-spi 2.62.0.
pub const AMOUNT_STATES: usize = 44;

/// value and name in the header of each state, in order of value.
pub const TABLE_STATES: [(u32, &str); AMOUNT_STATES] = [
    (0, "ATSPI_STATE_INVALID"),
    (1, "ATSPI_STATE_ACTIVE"),
    (2, "ATSPI_STATE_ARMED"),
    (3, "ATSPI_STATE_BUSY"),
    (4, "ATSPI_STATE_CHECKED"),
    (5, "ATSPI_STATE_COLLAPSED"),
    (6, "ATSPI_STATE_DEFUNCT"),
    (7, "ATSPI_STATE_EDITABLE"),
    (8, "ATSPI_STATE_ENABLED"),
    (9, "ATSPI_STATE_EXPANDABLE"),
    (10, "ATSPI_STATE_EXPANDED"),
    (11, "ATSPI_STATE_FOCUSABLE"),
    (12, "ATSPI_STATE_FOCUSED"),
    (13, "ATSPI_STATE_HAS_TOOLTIP"),
    (14, "ATSPI_STATE_HORIZONTAL"),
    (15, "ATSPI_STATE_ICONIFIED"),
    (16, "ATSPI_STATE_MODAL"),
    (17, "ATSPI_STATE_MULTI_LINE"),
    (18, "ATSPI_STATE_MULTISELECTABLE"),
    (19, "ATSPI_STATE_OPAQUE"),
    (20, "ATSPI_STATE_PRESSED"),
    (21, "ATSPI_STATE_RESIZABLE"),
    (22, "ATSPI_STATE_SELECTABLE"),
    (23, "ATSPI_STATE_SELECTED"),
    (24, "ATSPI_STATE_SENSITIVE"),
    (25, "ATSPI_STATE_SHOWING"),
    (26, "ATSPI_STATE_SINGLE_LINE"),
    (27, "ATSPI_STATE_STALE"),
    (28, "ATSPI_STATE_TRANSIENT"),
    (29, "ATSPI_STATE_VERTICAL"),
    (30, "ATSPI_STATE_VISIBLE"),
    (31, "ATSPI_STATE_MANAGES_DESCENDANTS"),
    (32, "ATSPI_STATE_INDETERMINATE"),
    (33, "ATSPI_STATE_REQUIRED"),
    (34, "ATSPI_STATE_TRUNCATED"),
    (35, "ATSPI_STATE_ANIMATED"),
    (36, "ATSPI_STATE_INVALID_ENTRY"),
    (37, "ATSPI_STATE_SUPPORTS_AUTOCOMPLETION"),
    (38, "ATSPI_STATE_SELECTABLE_TEXT"),
    (39, "ATSPI_STATE_IS_DEFAULT"),
    (40, "ATSPI_STATE_VISITED"),
    (41, "ATSPI_STATE_CHECKABLE"),
    (42, "ATSPI_STATE_HAS_POPUP"),
    (43, "ATSPI_STATE_READ_ONLY"),
];

/// second name of state 39 in the header.
pub const ALIAS_STATE_DEFAULT: (u32, &str) = (39, "ATSPI_STATE_DEFAULT");

/// joins the two integers of `GetState` into a 64-bit set without losing unknown bits.
#[must_use]
pub const fn set_from_integers(bajo: u32, high: u32) -> StateSet {
    StateSet::desde_bits((high as u64) << 32 | bajo as u64)
}

/// splits a set into the two integers that travel over the wire: the low one first.
#[must_use]
pub const fn integers_from_set(item_set: StateSet) -> (u32, u32) {
    let bits = item_set.bits();
    // the truncation is intentional: each half is one integer of the protocol
    #[allow(clippy::cast_possible_truncation)]
    (bits as u32, (bits >> 32) as u32)
}

/// converts the `au` list of `GetState`. missing ones are zero and extra integers are ignored,
/// because a future sender could send more than 64 bits.
///
/// # Errors
/// if the list is malformed or carries an element that is not `u`.
pub fn set_from_list(listing: List<'_>) -> Result<StateSet, ErrorCable> {
    let mut integers = [0_u32; 2];
    for (destination, element) in integers.iter_mut().zip(listing) {
        match element? {
            Amount::U32(input_value) => *destination = input_value,
            _ => {
                return Err(ErrorCable::TypeUnexpected {
                    anticipated: b'u',
                    source_code: b'?',
                });
            }
        }
    }
    let [bajo, high] = integers;
    Ok(set_from_integers(bajo, high))
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn set_from_response(correspondence: &MessageText<'_>) -> Option<StateSet> {
    if correspondence
        .masthead()
        .data_fields
        .signature_body()
        .bytes()
        != b"au"
    {
        return None;
    }
    let Some(Ok(Amount::List(listing))) = correspondence.input_values().next() else {
        return None;
    };
    set_from_list(listing).ok()
}

/// value of the state named by the detail of a `StateChanged`, such as `focused` or
/// `manages-descendants`: the table's name without prefix, in lowercase and with hyphens. does not
/// reserve memory. `None` if the state is not known.
#[must_use]
pub fn value_of_detail(detail: &str) -> Option<u32> {
    // `default` is the short name of `is-default`
    if detail.eq_ignore_ascii_case("default") {
        return Some(ALIAS_STATE_DEFAULT.0);
    }
    TABLE_STATES.iter().find_map(|(input_value, object_name)| {
        let short_value = object_name.strip_prefix("ATSPI_STATE_")?;
        let equal = short_value.len() == detail.len()
            && short_value.bytes().zip(detail.bytes()).all(|(a, b)| {
                let b = if b == b'-' { b'_' } else { b };
                a.eq_ignore_ascii_case(&b)
            });
        equal.then_some(*input_value)
    })
}

/// known state for a table value; new protocol values give `None`.
#[must_use]
pub const fn state_of_value(input_value: u32) -> Option<State> {
    State::from_value(input_value)
}

/// Virtual containers manage children that a read must not materialize.
pub(crate) fn can_request_children(states: Option<StateSet>) -> bool {
    states.is_some_and(|states| {
        !states.includes(State::ManagesDescendants) && !states.includes(State::Invalid)
    })
}

#[cfg(test)]
mod tests_detail {
    use super::*;

    use infrastructure_dbus::{
        DataFields, Flags, MethodSignature, OrderBytes, TypeMessage, TypeUnique, WriterMessage,
    };

    fn response_of_states(project_data: &[u32]) -> Vec<u8> {
        let mut bytes = [0u8; 256];
        let data_fields = DataFields {
            serial_response: Some(1),
            signature: Some(MethodSignature::new_instance(b"au").unwrap()),
            ..DataFields::default()
        };
        let mut output_writer = WriterMessage::new_item(
            &mut bytes,
            OrderBytes::Small,
            TypeMessage::ReturnMethod,
            Flags::default(),
            1,
            &data_fields,
        )
        .unwrap();
        let message_body = output_writer.message_body();
        let listing = message_body
            .open_list(TypeUnique::new_item(b"u").unwrap())
            .unwrap();
        for &data_record in project_data {
            message_body.write_u32(data_record).unwrap();
        }
        message_body.close_list(listing).unwrap();
        output_writer.complete().unwrap().to_vec()
    }

    #[test]
    fn get_state_distinguishes_confirmed_focus_from_object_that_lost_it() {
        for (bit, anticipated) in [(1_u32 << 12, true), (0, false)] {
            let response = response_of_states(&[bit, 0]);
            let correspondence = MessageText::decode_message(&response).unwrap();
            let states = set_from_response(&correspondence).unwrap();
            assert_eq!(states.includes(State::Focused), anticipated);
        }
        let another_item = crate::tests_common::socket_available(":1.2", ":1.2");
        let correspondence = MessageText::decode_message(&another_item).unwrap();
        assert!(set_from_response(&correspondence).is_none());
    }

    #[test]
    fn queries_only_children_with_known_nonvirtual_states() {
        assert!(!can_request_children(None));
        let mut states = StateSet::default();
        assert!(can_request_children(Some(states)));
        states.insert_item(State::ManagesDescendants);
        assert!(!can_request_children(Some(states)));
        assert!(!can_request_children(Some(StateSet::desde_bits(1))));
    }

    #[test]
    fn state_changed_detail_maps_to_value() {
        assert_eq!(value_of_detail("focused"), Some(12));
        assert_eq!(value_of_detail("defunct"), Some(6));
        assert_eq!(value_of_detail("manages-descendants"), Some(31));
        assert_eq!(value_of_detail("read-only"), Some(43));
        assert_eq!(value_of_detail("is-default"), Some(39));
        assert_eq!(value_of_detail("default"), Some(39));
        assert_eq!(value_of_detail("inventado"), None);
        assert_eq!(value_of_detail(""), None);
    }

    #[test]
    fn recognizes_all_table_names() {
        for (input_value, object_name) in TABLE_STATES {
            let detail = object_name
                .strip_prefix("ATSPI_STATE_")
                .map_or_default(|short_value| short_value.to_lowercase().replace('_', "-"));
            assert_eq!(value_of_detail(&detail), Some(input_value), "{object_name}");
        }
    }
}
