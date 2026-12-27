//! relationships between accessible objects according to AT-SPI 2.62.0.

/// relationship defined by AT-SPI 2.62.0.
///
/// the discriminant matches the value transmitted in the protocol.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u8)]
pub enum Relation {
    WithoutRelation = 0,
    LabelOf = 1,
    LabeledPer = 2,
    ControlsTO = 3,
    ControlledPer = 4,
    MemberOf = 5,
    HelpPopupOf = 6,
    ChildLogicalOf = 7,
    ParentLogicalOf = 8,
    ExtendedForm = 9,
    StreamToward = 10,
    StreamFrom = 11,
    SubwindowOf = 12,
    Embeds = 13,
    EmbeddedPer = 14,
    PopupOf = 15,
    WindowParentOf = 16,
    DescriptionOf = 17,
    DescribedPer = 18,
    HasDetallesIn = 19,
    ProvidesDetallesTO = 20,
    MessageOfErrorIn = 21,
    IsMessageOfErrorOf = 22,
}

impl Relation {
    /// converts a protocol value and rejects values outside the enumeration.
    #[must_use]
    pub const fn from_value(input_value: u32) -> Option<Self> {
        Some(match input_value {
            0 => Self::WithoutRelation,
            1 => Self::LabelOf,
            2 => Self::LabeledPer,
            3 => Self::ControlsTO,
            4 => Self::ControlledPer,
            5 => Self::MemberOf,
            6 => Self::HelpPopupOf,
            7 => Self::ChildLogicalOf,
            8 => Self::ParentLogicalOf,
            9 => Self::ExtendedForm,
            10 => Self::StreamToward,
            11 => Self::StreamFrom,
            12 => Self::SubwindowOf,
            13 => Self::Embeds,
            14 => Self::EmbeddedPer,
            15 => Self::PopupOf,
            16 => Self::WindowParentOf,
            17 => Self::DescriptionOf,
            18 => Self::DescribedPer,
            19 => Self::HasDetallesIn,
            20 => Self::ProvidesDetallesTO,
            21 => Self::MessageOfErrorIn,
            22 => Self::IsMessageOfErrorOf,
            _ => return None,
        })
    }

    /// returns the value transmitted by the protocol.
    #[must_use]
    pub const fn input_value(self) -> u32 {
        self as u32
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod test_suite {
    use super::Relation;

    #[test]
    fn recognizes_all_reference_relations() {
        for input_value in 0..=22 {
            let relation =
                Relation::from_value(input_value).expect("valor enumerado en la referencia");
            assert_eq!(relation.input_value(), input_value);
        }
        assert_eq!(Relation::from_value(23), None);
        assert_eq!(Relation::from_value(u32::MAX), None);
    }

    #[test]
    fn preserves_contract_relevant_relation_names() {
        assert_eq!(Relation::LabeledPer.input_value(), 2);
        assert_eq!(Relation::MemberOf.input_value(), 5);
        assert_eq!(Relation::ChildLogicalOf.input_value(), 7);
        assert_eq!(Relation::DescribedPer.input_value(), 18);
    }
}
