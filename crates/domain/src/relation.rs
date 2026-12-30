//! relationships between accessible objects according to AT-SPI 2.62.0.

use crate::wire_values::wire_values;

wire_values! {
    /// relationship defined by AT-SPI 2.62.0.
    Relation {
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
        HasDetailsIn = 19,
        ProvidesDetailsTo = 20,
        MessageOfErrorIn = 21,
        IsMessageOfErrorOf = 22,
    }
}

impl Relation {
    /// returns the value transmitted by the protocol.
    #[must_use]
    pub const fn number(self) -> u32 {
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
            assert_eq!(relation.number(), input_value);
        }
        assert_eq!(Relation::from_value(23), None);
        assert_eq!(Relation::from_value(u32::MAX), None);
    }

    #[test]
    fn preserves_contract_relevant_relation_names() {
        assert_eq!(Relation::LabeledPer.number(), 2);
        assert_eq!(Relation::MemberOf.number(), 5);
        assert_eq!(Relation::ChildLogicalOf.number(), 7);
        assert_eq!(Relation::DescribedPer.number(), 18);
    }
}
