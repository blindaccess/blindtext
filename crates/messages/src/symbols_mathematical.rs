//! spoken names of Unicode mathematical symbols that are explicitly allowed.

use crate::language::SessionLanguage;

/// Catalog sorted by code point; the Spanish texts adapt the TTS of CLDR 49.
pub(super) const CATALOG: [(char, &str, &str); 12] = [
    ('±', "más o menos", "plus or minus"),
    ('×', "multiplicación", "times"),
    ('÷', "división", "division sign"),
    ('∑', "sumatoria", "summation"),
    ('−', "menos", "minus"),
    ('√', "raíz cuadrada", "square root"),
    ('∞', "infinito", "infinity"),
    ('∫', "integral", "integral"),
    ('≈', "aproximadamente igual", "approximately equal"),
    ('≠', "distinto de", "not equal"),
    ('≤', "menor o igual que", "less than or equal"),
    ('≥', "mayor o igual que", "greater than or equal"),
];

/// Names a symbol from this catalog, or else from the generated Unicode symbol catalog.
#[must_use]
pub(super) fn name(symbol: char, language: SessionLanguage) -> Option<&'static str> {
    lookup(&CATALOG, symbol, language)
        .or_else(|| lookup(&crate::symbols_unicode::CATALOG, symbol, language))
}

// Binary search over a catalog sorted by code point, without allocating.
fn lookup(
    catalog: &[(char, &'static str, &'static str)],
    symbol: char,
    language: SessionLanguage,
) -> Option<&'static str> {
    catalog
        .binary_search_by_key(&symbol, |(character, _, _)| *character)
        .ok()
        .map(|item_index| {
            let (_, spanish, english) = catalog[item_index];
            language.text(spanish, english)
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::CATALOG;

    #[test]
    fn catalog_is_sorted_and_covers_agreed_names() {
        assert!(CATALOG.windows(2).all(|couple| couple[0].0 < couple[1].0));
        assert_eq!(CATALOG.len(), 12);
    }

    // Every symbol of this file has a name in the generated catalog too, and the one of this file is said.
    #[test]
    fn the_names_of_this_catalog_win() {
        use crate::language::SessionLanguage::{English, Spanish};
        let is_generated = |symbol: &char| {
            let generated = &crate::symbols_unicode::CATALOG;
            generated.iter().any(|(other, _, _)| other == symbol)
        };
        for (symbol, spanish, english) in CATALOG {
            assert!(is_generated(&symbol), "{symbol} is only in this catalog");
            assert_eq!(super::name(symbol, Spanish), Some(spanish));
            assert_eq!(super::name(symbol, English), Some(english));
        }
    }

    // The generated catalog is sorted and skips ASCII.
    #[test]
    fn unicode_catalog_is_sorted_and_names_arrows_and_currency() {
        let generated = &crate::symbols_unicode::CATALOG;
        assert!(generated.windows(2).all(|couple| couple[0].0 < couple[1].0));
        assert!(
            generated
                .iter()
                .all(|(character, _, _)| !character.is_ascii())
        );
        let spanish = crate::language::SessionLanguage::Spanish;
        let english = crate::language::SessionLanguage::English;
        assert_eq!(
            super::name('\u{2192}', spanish),
            Some("flecha apuntando hacia la derecha")
        );
        assert_eq!(super::name('\u{20ac}', english), Some("euro sign"));
        assert_eq!(super::name('\u{2264}', spanish), Some("menor o igual que"));
        assert_eq!(super::name('a', spanish), None);
        // Character navigation speaks the catalog name instead of the bare symbol.
        let mut spoken = String::new();
        crate::write_character_in(&mut spoken, '\u{21d2}', spanish).unwrap();
        assert_eq!(spoken, "flecha doble hacia la derecha");
    }
}
