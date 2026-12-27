//! Pure resolution of spoken sources and auxiliary text from AT-SPI relationships.
//!
//! implements the selection of sources for the points `f17.046`, `f17.047`, `f17.063`, `f17.066`
//! and `f17.067` without reserving memory.

use crate::Relation;

/// identifiers of the objects that provide spoken text to another object.
///
/// groups the first target found for label (`f17.047`), description (`f17.063`) and error message
/// (`f17.066`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourcesSpoken<I> {
    /// first target of `Relacion::EtiquetadoPor` (`f17.047`).
    pub object_name: Option<I>,
    /// first target of `Relacion::DescritoPor` (`f17.063`).
    pub details: Option<I>,
    /// first target of `Relacion::MensajeDeErrorEn` (`f17.066`).
    pub message_error: Option<I>,
}

impl<I> Default for SourcesSpoken<I> {
    fn default() -> Self {
        Self {
            object_name: None,
            details: None,
            message_error: None,
        }
    }
}

/// traverses the relationships only once and takes the first target of each spoken source.
///
/// selects the first object of `EtiquetadoPor` (`f17.047`), `DescritoPor` (`f17.063`) and
/// `MensajeDeErrorEn` (`f17.066`). It ignores the other relationships and repeated targets of an
/// already resolved source.
#[must_use]
pub fn sources_spoken<I: Copy>(relations: &[(Relation, I)]) -> SourcesSpoken<I> {
    sources_spoken_iter(relations.iter().copied())
}

/// Selects the same sources from a borrowed iterator, without gathering a list.
#[must_use]
pub fn sources_spoken_iter<I: Copy>(
    relations: impl IntoIterator<Item = (Relation, I)>,
) -> SourcesSpoken<I> {
    let mut source_items = SourcesSpoken::default();
    for (relation, destination) in relations {
        match relation {
            Relation::LabeledPer if source_items.object_name.is_none() => {
                source_items.object_name = Some(destination);
            }
            Relation::DescribedPer if source_items.details.is_none() => {
                source_items.details = Some(destination);
            }
            Relation::MessageOfErrorIn if source_items.message_error.is_none() => {
                source_items.message_error = Some(destination);
            }
            _ => {}
        }
    }
    source_items
}

/// indicates whether the object plays an auxiliary-text role for another, to avoid reading it
/// twice.
///
/// It is true if `EtiquetaDe` (`f17.046`), `DescripcionDe` (inverse of `f17.063`) or
/// `EsMensajeDeErrorDe` (`f17.067`) appears.
#[must_use]
pub fn is_text_auxiliary(relations: impl IntoIterator<Item = Relation>) -> bool {
    relations.into_iter().any(|relation| {
        matches!(
            relation,
            Relation::LabelOf | Relation::DescriptionOf | Relation::IsMessageOfErrorOf
        )
    })
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod test_suite {
    use super::{SourcesSpoken, is_text_auxiliary, sources_spoken};
    use crate::{ObjectId, Relation};

    fn id(input_value: u32) -> ObjectId {
        ObjectId::new_item(input_value).expect("identificador distinto de cero")
    }

    #[test]
    fn spoken_sources_returns_empty_for_empty_list() {
        let relations: [(Relation, ObjectId); 0] = [];
        assert_eq!(sources_spoken(&relations), SourcesSpoken::default());
    }

    #[test]
    fn spoken_sources_resolve_each_relation_separately() {
        assert_eq!(
            sources_spoken(&[(Relation::LabeledPer, id(1))]),
            SourcesSpoken {
                object_name: Some(id(1)),
                details: None,
                message_error: None,
            }
        );
        assert_eq!(
            sources_spoken(&[(Relation::DescribedPer, id(2))]),
            SourcesSpoken {
                object_name: None,
                details: Some(id(2)),
                message_error: None,
            }
        );
        assert_eq!(
            sources_spoken(&[(Relation::MessageOfErrorIn, id(3))]),
            SourcesSpoken {
                object_name: None,
                details: None,
                message_error: Some(id(3)),
            }
        );
    }

    #[test]
    fn spoken_sources_combine_multiple_relations() {
        let relations = [
            (Relation::MessageOfErrorIn, id(30)),
            (Relation::LabeledPer, id(10)),
            (Relation::DescribedPer, id(20)),
        ];
        assert_eq!(
            sources_spoken(&relations),
            SourcesSpoken {
                object_name: Some(id(10)),
                details: Some(id(20)),
                message_error: Some(id(30)),
            }
        );
    }

    #[test]
    fn spoken_sources_keep_first_destination_on_duplicates() {
        let relations = [
            (Relation::LabeledPer, id(1)),
            (Relation::LabeledPer, id(2)),
            (Relation::DescribedPer, id(3)),
            (Relation::DescribedPer, id(4)),
            (Relation::MessageOfErrorIn, id(5)),
            (Relation::MessageOfErrorIn, id(6)),
        ];
        assert_eq!(
            sources_spoken(&relations),
            SourcesSpoken {
                object_name: Some(id(1)),
                details: Some(id(3)),
                message_error: Some(id(5)),
            }
        );
    }

    #[test]
    fn spoken_sources_ignore_irrelevant_relations() {
        let relations = [
            (Relation::WithoutRelation, id(1)),
            (Relation::LabelOf, id(2)),
            (Relation::DescriptionOf, id(3)),
            (Relation::IsMessageOfErrorOf, id(4)),
            (Relation::ControlsTO, id(5)),
            (Relation::MemberOf, id(6)),
            (Relation::HasDetallesIn, id(7)),
        ];
        assert_eq!(sources_spoken(&relations), SourcesSpoken::default());
    }

    #[test]
    fn auxiliary_text_recognizes_empty_multiple_and_duplicate_relations() {
        assert!(!is_text_auxiliary([]));
        assert!(is_text_auxiliary([Relation::LabelOf]));
        assert!(is_text_auxiliary([Relation::DescriptionOf]));
        assert!(is_text_auxiliary([Relation::IsMessageOfErrorOf]));
        assert!(is_text_auxiliary([
            Relation::ControlsTO,
            Relation::LabelOf,
            Relation::DescriptionOf,
        ]));
        assert!(is_text_auxiliary([
            Relation::IsMessageOfErrorOf,
            Relation::IsMessageOfErrorOf,
        ]));
    }

    #[test]
    fn auxiliary_text_rejects_noncontributing_relations() {
        assert!(!is_text_auxiliary([
            Relation::WithoutRelation,
            Relation::LabeledPer,
            Relation::DescribedPer,
            Relation::MessageOfErrorIn,
            Relation::ControlsTO,
            Relation::ControlledPer,
            Relation::MemberOf,
            Relation::ProvidesDetallesTO,
        ]));
    }
}
