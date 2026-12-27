# Spanish names for Unicode symbols

`scripts/generate-symbols.py` reads the CLDR 49 Spanish annotations
already pinned in `recursos/unicode/cldr-49/es.xml`. It keeps the 339
single non-ASCII symbols with a spoken (`tts`) name that are not emoji
in Emoji 18.0: arrows, mathematical operators, geometric shapes,
currency signs, quotation marks and dashes. English names come from the
Unicode character database. The generated file is
`crates/messages/src/symbols_unicode.rs`, and the gate runs
`generate-symbols.py --check` so the catalog cannot drift from its
source.

The punctuation level "todos" and character navigation fall back to this
catalog after the reader's own labels and the mathematical catalog. For
example, moving onto `⇒` says "flecha doble hacia la derecha" instead of
the bare symbol. The unit test in `symbols_mathematical.rs` checks the
order of the catalog, ASCII exclusion, both languages and the character
navigation path.

This credits `f15.011`.
