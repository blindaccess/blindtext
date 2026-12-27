//! Spoken normalization by complete tokens, with incremental output and no memory of its own.

mod emojis;
mod formats;
mod normalization_core;
mod route_fast;
mod spans;
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests_emojis;
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests_fast_route;

use crate::amounts::write_amount;
pub use crate::dictionary::DictionaryEntry;
use crate::dictionary::PronunciationDictionary;
use crate::language::SessionLanguage;
use crate::lexicon::{name_symbol, text_abbreviation, write_mail, write_path, write_url};
use crate::numbers::{write_amount_feminine, write_amount_masculine};
use crate::{write_cardinal, write_date, write_time};
use domain::{Date, Hour, NumberStyle, PunctuationLevel, partitions_identifier};
use emojis::write_with_emojis;
use normalization_core::{write_core, write_symbols};
use std::fmt::{self, Write};

/// Semantic context reported by the caller; an address is not inferred from the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ContentKind {
    #[default]
    TextContent,
    DirectoryPath,
    Mail,
    Url,
}

// The static empty value allows default options without building indices when speaking.
pub(crate) static DICTIONARY_EMPTY: PronunciationDictionary<'static> =
    PronunciationDictionary::EMPTY;

#[derive(Debug, Clone, Copy)]
pub struct NormalizationOptions<'a> {
    pub numbers: NumberStyle,
    /// Listed masculine nouns that shorten cardinals and ordinals. Matching ignores case.
    pub nouns_masculine: &'a [&'a str],
    /// Listed feminine nouns for agreement. Matching ignores case.
    pub nouns_feminine: &'a [&'a str],
    pub score: PunctuationLevel,
    pub separate_identifiers: bool,
    /// Zero or one disables the summary of repeated spans within the core.
    pub threshold_repetition: usize,
    pub contents_value: ContentKind,
    pub dictionary_global: &'a PronunciationDictionary<'a>,
    pub dictionary_application: &'a PronunciationDictionary<'a>,
}

// Desktop nouns that shorten masculine forms.
const NOUNS_MASCULINE: &[&str] = &[
    "archivo",
    "archivos",
    "informe",
    "informes",
    "piso",
    "pisos",
    "mensaje",
    "mensajes",
    "elemento",
    "elementos",
    "enlace",
    "enlaces",
    "documento",
    "documentos",
    "resultado",
    "resultados",
    "error",
    "errores",
    "botón",
    "botones",
    "carácter",
    "caracteres",
    "contacto",
    "contactos",
    "dispositivo",
    "dispositivos",
    "permiso",
    "permisos",
];

// Desktop nouns that take feminine cardinal forms.
const NOUNS_FEMININE: &[&str] = &[
    "casa",
    "casas",
    "ventana",
    "ventanas",
    "carpeta",
    "carpetas",
    "pestaña",
    "pestañas",
    "página",
    "páginas",
    "línea",
    "líneas",
    "fila",
    "filas",
    "columna",
    "columnas",
    "notificación",
    "notificaciones",
    "opción",
    "opciones",
    "acción",
    "acciones",
    "palabra",
    "palabras",
    "actualización",
    "actualizaciones",
    "descarga",
    "descargas",
];

impl Default for NormalizationOptions<'_> {
    fn default() -> Self {
        Self {
            numbers: NumberStyle::Words,
            nouns_masculine: NOUNS_MASCULINE,
            nouns_feminine: NOUNS_FEMININE,
            score: PunctuationLevel::NothingSelected,
            separate_identifiers: false,
            threshold_repetition: 0,
            contents_value: ContentKind::TextContent,
            dictionary_global: &DICTIONARY_EMPTY,
            dictionary_application: &DICTIONARY_EMPTY,
        }
    }
}

/// Writes the normalization without building an intermediate string or retaining references.
///
/// Recognizes tokens separated by Unicode spaces, with optional outer punctuation. It first
/// searches the application for the complete token and then its core without outer punctuation;
/// only if it finds none does it repeat both searches in the global scope. Within each search the
/// first exact entry wins. Indices are built on configuration; each query uses binary search
/// without reservations. A core match keeps its outer signs. An empty pronunciation omits the
/// token. Substitutions are not normalized again. It keeps the input spaces, even those next to an
/// omitted token; it does not turn the original format into an implicit decision about speech
/// pauses. Explicit currency codes and the signs `US$`, `€` and `₲` apply only in word mode. A
/// currency and amount can share a token. Either order accepts ASCII spaces, NBSP and NNBSP between
/// the two parts. Amounts with thousands take a first group of one to three ASCII digits without a
/// leading zero, one or more groups of three digits, and exactly two cents. The group and decimal
/// separators are different. `USD1.234,50` and `USD1,234.50` are accepted. The amounts `USD1.234`
/// and `USD1,234` stay literal. Contiguous units of mass, length, temperature, volume, time and
/// frequency accept an ASCII integer part without leading zeros. Recognized are `kg`, `g`, `mg`,
/// `µg`, `μg`, `t`, `km`, `m`, `cm`, `mm`, `°C`, `L`, `l`, `mL`, `ml`, `h`, `min`, `s`, `ms`, `µs`,
/// `μs`, `Hz`, `kHz`, `MHz` and `GHz`. They accept an optional sign and an integer magnitude up to
/// `i64::MAX`. They accept a non-empty fraction after a comma: it is read digit by digit keeping
/// zeros, with an isolated cardinal before the comma, and the singular only for the full magnitude
/// one. For integers, gender agreement and apocope apply where appropriate. They are read only in
/// word style. Between quantity and symbol it accepts only non-empty sequences of ASCII space, NBSP
/// or NNBSP, kept in the output. It accepts the exact symbols `mm²`, `cm²`, `m²`, `km²`, `mm³`,
/// `cm³`, `m³`, `km³`, `m/s` and `km/h`, with the same rules for quantity, fraction and agreement.
/// It also recognizes `V`, `mV`, `A`, `mA`, `Ω`, `Ω`, `kΩ`, `kΩ`, `W`, `kW`, `J` and `kJ`. Data
/// sizes recognize decimal and binary byte units, data rates distinguish bits and bytes, and
/// temperature, time and energy also recognize `°F`, `ns`, `Wh` and `kWh`. Signed cardinals,
/// explicit currencies and units accept both hyphen-minus and Unicode minus. Marked ordinals accept
/// `º` or `ª` with an optional period from one through `u64::MAX`. Masculine forms shorten before a
/// listed noun without intervening punctuation. Cardinal agreement uses explicit noun lists
/// including desktop controls. Conflicting or unknown nouns and nouns on a separate line keep the
/// isolated form. Abbreviations with `.er` are expanded for ordinals ending in «primer» or «tercer»
/// before an explicit masculine noun; in another context they are kept. In exact multiples of a
/// million, «de» is added before a known noun. The caller may substitute both lists. Integers with
/// `+` or a leading zero are read digit by digit, even outside i64; the others are converted only
/// if they fit in i64. Literal versions, decimals without unit or currency code, unknown amount
/// formats, overflowing numbers and invalid dates or times are kept as they are; it does not try to
/// normalize numeric components of an address.
///
/// The explicit path, email and URL contexts delegate to the corresponding writer, without
/// dictionaries or numeric changes. In text, except for compound tokens kept literally, symbols are
/// named according to the level; unnamed signs are kept for the prosody and the meaning of the text
/// sent to voice. It does not infer the language automatically. Recognized emojis are named by
/// their exact sequence; unknown groups are kept as text. The optional identifier splitting keeps
/// its original letters and digits. A repetition threshold of at least two summarizes the spans of
/// the core, after the recognized formats and before identifying words; it does not transform
/// compound addresses. Each call receives complete tokens: it does not accumulate prefixes between
/// calls.
///
/// # Errors
///
/// Propagates the writer's first error. A written prefix may remain: the consumer should publish
/// the destination only after receiving `Ok(())`.
pub fn normalize(
    spoken_text: &str,
    options: NormalizationOptions<'_>,
    destination: &mut impl Write,
) -> fmt::Result {
    match options.contents_value {
        ContentKind::DirectoryPath => return write_path(spoken_text, destination),
        ContentKind::Mail => return write_mail(spoken_text, destination),
        ContentKind::Url => return write_url(spoken_text, destination),
        ContentKind::TextContent => {}
    }
    // Fast path: simple text is copied as is, without tokens or searches.
    if route_fast::is_text_simple(spoken_text, &options) {
        return destination.write_str(spoken_text);
    }
    normalize_text(spoken_text, options, destination)
}

/// Prepares application text for the reader's speech engine.
///
/// Spanish uses the reader's lexicon. English passes the source text to the engine.
///
/// # Errors
/// Returns the destination writer's error.
pub fn write_reader_text(
    destination: &mut impl Write,
    text: &str,
    language: SessionLanguage,
) -> fmt::Result {
    match language {
        SessionLanguage::Spanish => normalize(text, NormalizationOptions::default(), destination),
        SessionLanguage::English => destination.write_str(text),
    }
}

/// The full path walks tokens, formats, symbols and dictionaries. It is separate from the fast
/// path, and the tests call it directly to compare the two outputs.
pub(crate) fn normalize_text(
    spoken_text: &str,
    options: NormalizationOptions<'_>,
    destination: &mut impl Write,
) -> fmt::Result {
    let mut output_result = Output {
        destination,
        there_is_text: false,
        last_space: false,
        separate: false,
    };
    spans::author(spoken_text, options, &mut output_result)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ContextNominal {
    Isolated,
    Masculine,
    Feminine,
    Ambiguous,
}

fn look_up<'a>(
    token: &str,
    normalization_core: &str,
    options: NormalizationOptions<'a>,
) -> Option<(&'a str, bool)> {
    for dictionary in [options.dictionary_application, options.dictionary_global] {
        if let Some(pronunciation) = dictionary.look_up(token) {
            return Some((pronunciation, true));
        }
        if !normalization_core.is_empty()
            && token != normalization_core
            && let Some(pronunciation) = dictionary.look_up(normalization_core)
        {
            return Some((pronunciation, false));
        }
    }
    None
}

fn write_token(
    token: &str,
    options: NormalizationOptions<'_>,
    context: ContextNominal,
    output_result: &mut Output<'_, impl Write>,
) -> fmt::Result {
    if token.is_empty() {
        return Ok(());
    }
    let (startup_state, end_point) = limits_token(token);
    let substitution = look_up(token, &token[startup_state..end_point], options);
    if let Some((pronunciation, true)) = substitution {
        return output_result.write_str(pronunciation);
    }
    write_symbols(&token[..startup_state], options.score, output_result)?;
    if let Some((pronunciation, false)) = substitution {
        output_result.write_str(pronunciation)?;
    } else {
        // Only a sign after the number separates it from its noun.
        let context = if end_point == token.len() {
            context
        } else {
            ContextNominal::Isolated
        };
        write_core_with_emojis(
            &token[startup_state..end_point],
            options,
            context,
            output_result,
        )?;
    }
    write_symbols(&token[end_point..], options.score, output_result)
}

fn limits_token(token: &str) -> (usize, usize) {
    let normalization_core = token.trim_start_matches(is_opening);
    let startup_state = token.len() - normalization_core.len();
    let without_shutdown = normalization_core.trim_end_matches(is_shutdown);
    let mut end_point = startup_state + without_shutdown.len();
    if token[end_point..].starts_with('.')
        && text_abbreviation(&token[startup_state..=end_point]).is_some()
    {
        end_point += 1;
    }
    (startup_state, end_point)
}

fn write_core_with_emojis(
    normalization_core: &str,
    options: NormalizationOptions<'_>,
    context: ContextNominal,
    output_result: &mut Output<'_, impl Write>,
) -> fmt::Result {
    // Compound addresses keep the earlier walk through formats and text.
    if normalization_core.contains(['@', '/', '\\']) {
        return write_core(normalization_core, options, context, output_result);
    }
    if write_with_emojis(normalization_core, options, output_result)? {
        return Ok(());
    }
    write_core(normalization_core, options, context, output_result)
}

fn is_opening(character: char) -> bool {
    matches!(
        character,
        '¿' | '¡' | '(' | '[' | '{' | '"' | '\'' | '“' | '‘' | '«'
    )
}

fn is_shutdown(character: char) -> bool {
    matches!(
        character,
        '.' | ',' | ';' | ':' | '?' | '!' | ')' | ']' | '}' | '"' | '\'' | '”' | '’' | '»' | '…'
    )
}

struct Output<'a, W> {
    destination: &'a mut W,
    there_is_text: bool,
    last_space: bool,
    separate: bool,
}

impl<W: Write> Write for Output<'_, W> {
    fn write_str(&mut self, spoken_text: &str) -> fmt::Result {
        if spoken_text.is_empty() {
            return Ok(());
        }
        if self.separate
            && self.there_is_text
            && !self.last_space
            && !spoken_text.starts_with(char::is_whitespace)
        {
            self.destination.write_char(' ')?;
        }
        self.destination.write_str(spoken_text)?;
        self.there_is_text = true;
        self.last_space = spoken_text.ends_with(char::is_whitespace);
        self.separate = false;
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    fn spoken_text(input_entry: &str, options: NormalizationOptions<'_>) -> String {
        let mut outcome = String::new();
        normalize(input_entry, options, &mut outcome).unwrap();
        outcome
    }

    #[test]
    fn sentence_corpus_covers_dates_times_numbers_and_abbreviations() {
        assert_eq!(
            spoken_text(
                "el dr. recibió 21 informes el 02/11/2026 a las 09:07.",
                NormalizationOptions::default()
            ),
            "el doctor recibió veintiún informes el dos de noviembre de dos mil veintiséis a las nueve horas, siete minutos."
        );
        assert_eq!(
            spoken_text(
                "el 21º llegó el 2024-02-29; aprox. 100 personas.",
                NormalizationOptions::default()
            ),
            "el vigésimo primero llegó el veintinueve de febrero de dos mil veinticuatro; aproximadamente cien personas."
        );
    }

    #[test]
    fn feminine_ordinal_respects_range_punctuation_and_dictionary() {
        assert_eq!(
            spoken_text(
                "1ª 3ª 21ª, 999ª 0ª 1000ª 10000ª 21º",
                NormalizationOptions::default()
            ),
            "primera tercera vigésima primera, noningentésima nonagésima novena 0ª milésima diezmilésima vigésimo primero"
        );
        let entries = [DictionaryEntry {
            original: "1ª",
            pronunciation: "primera personalizada",
        }];
        let dictionary = PronunciationDictionary::new_item(&entries);
        assert_eq!(
            spoken_text(
                "1ª (1ª)",
                NormalizationOptions {
                    dictionary_global: &dictionary,
                    ..NormalizationOptions::default()
                }
            ),
            "primera personalizada (primera personalizada)"
        );
    }

    #[test]
    fn abbreviated_ordinals_preserve_boundaries_and_context() {
        assert_eq!(
            spoken_text(
                "1.ª 3.º 21.ª 1248.º 2001.ª",
                NormalizationOptions::default()
            ),
            "primera tercero vigésima primera milésimo ducentésimo cuadragésimo octavo dosmilésima primera"
        );
        assert_eq!(
            spoken_text(
                "1.ª casa 3.º capítulo 3.º,",
                NormalizationOptions::default()
            ),
            "primera casa tercero capítulo tercero,"
        );
        assert_eq!(
            spoken_text("1000001.ª", NormalizationOptions::default()),
            "millonésima primera"
        );
        for input_entry in ["1.23", ".º", "a1.º", "18446744073709551616.ª", "1.5m"] {
            assert_eq!(
                spoken_text(input_entry, NormalizationOptions::default()),
                input_entry
            );
        }
        assert_eq!(
            spoken_text("1kg.", NormalizationOptions::default()),
            "un kilogramo."
        );
    }

    #[test]
    fn apocopated_ordinals_require_explicit_masculine_context() {
        let options = NormalizationOptions::default();
        assert_eq!(
            spoken_text("El 1.er piso y el 3.er informe.", options),
            "El primer piso y el tercer informe."
        );
        for input_entry in [
            "1.er",
            "3.er capítulo",
            "1.er casa",
            "1.er, piso",
            "2.er piso",
            "03.er piso",
            "1er piso",
            "1.ero piso",
            "1.er2 piso",
            "v1.er piso",
            "1.3.er piso",
        ] {
            assert_eq!(
                spoken_text(input_entry, options),
                input_entry,
                "{input_entry:?}"
            );
        }
        let options = NormalizationOptions {
            nouns_feminine: &["piso"],
            ..options
        };
        assert_eq!(spoken_text("1.er piso", options), "1.er piso");
    }

    #[test]
    fn normalizes_amounts_only_in_words_and_preserves_outer_signs() {
        assert_eq!(
            spoken_text(
                "USD21,50 ARS1 EUR1000000 (USD1,00)",
                NormalizationOptions::default()
            ),
            "veintiún dólares estadounidenses con cincuenta centavos un peso argentino un millón de euros (un dólar estadounidense con cero centavos)"
        );
        assert_eq!(
            spoken_text(
                "USD21,50",
                NormalizationOptions {
                    numbers: NumberStyle::Digits,
                    ..NormalizationOptions::default()
                }
            ),
            "USD21,50"
        );
    }

    #[test]
    fn amount_at_sentence_end_separates_period_from_cents() {
        let anticipated = "veintiún dólares estadounidenses con cincuenta centavos";
        for input_entry in ["USD21,50.", "USD21.50."] {
            assert_eq!(
                spoken_text(input_entry, NormalizationOptions::default()),
                format!("{anticipated}."),
                "entrada: {input_entry}"
            );
        }

        assert_eq!(
            spoken_text(
                "USD21,50.",
                NormalizationOptions {
                    score: PunctuationLevel::Several,
                    ..NormalizationOptions::default()
                }
            ),
            format!("{anticipated} punto")
        );
    }

    #[test]
    fn dictionary_and_explicit_contexts_precede_amounts() {
        let dictionary = PronunciationDictionary::new_item(&[DictionaryEntry {
            original: "USD1",
            pronunciation: "importe del usuario",
        }]);
        assert_eq!(
            spoken_text(
                "USD1",
                NormalizationOptions {
                    dictionary_global: &dictionary,
                    ..NormalizationOptions::default()
                }
            ),
            "importe del usuario"
        );
        assert_eq!(
            spoken_text(
                "USD1",
                NormalizationOptions {
                    contents_value: ContentKind::Url,
                    ..NormalizationOptions::default()
                }
            ),
            "USD1"
        );
        assert_eq!(
            spoken_text(
                "USD1",
                NormalizationOptions {
                    contents_value: ContentKind::DirectoryPath,
                    ..NormalizationOptions::default()
                }
            ),
            "USD1"
        );
        assert_eq!(
            spoken_text(
                "USD1",
                NormalizationOptions {
                    contents_value: ContentKind::Mail,
                    ..NormalizationOptions::default()
                }
            ),
            "USD1"
        );
    }

    #[test]
    fn preserves_ambiguous_or_noncanonical_amounts() {
        let input_entry = "$100,001USD USD01 USD1.234 USD1,2";
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            input_entry
        );
    }

    // Expand explicit ratios and preserve malformed or identifier-like tokens.
    #[test]
    fn expands_percentages_and_per_mille() {
        let input_entry = "Batería (21%). Volumen -1,05\u{202f}% y 1‰. 3.2% 05% /a%20";
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            "Batería (veintiuno por ciento). Volumen menos uno coma cero cinco\u{202f}por ciento y uno por mil. 3.2% 05% /a%20"
        );
    }

    #[test]
    fn preserves_unsupported_formats_and_overflows_without_expanding_prefixes() {
        let input_entry = "1.2.3 127.0.0.1 3,14 31/02/2026 25:70 18446744073709551616º 999999999999999999999999º 9223372036854775808 -9223372036854775809 foo2.3 a@b.org /tmp/v2.3";
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            input_entry
        );
    }

    // Keep the Unicode sign equivalent to the ASCII sign in all numeric forms.
    #[test]
    fn unicode_minus_reads_signed_numbers_and_amounts() {
        for options in [
            NormalizationOptions::default(),
            NormalizationOptions {
                numbers: NumberStyle::Digits,
                ..NormalizationOptions::default()
            },
        ] {
            assert_eq!(
                spoken_text("−21 ventanas (−007) −9223372036854775808", options),
                spoken_text("-21 ventanas (-007) -9223372036854775808", options)
            );
        }
        let options = NormalizationOptions::default();
        assert_eq!(
            spoken_text(
                "−21 ventanas; −1W y −3,50 W; −1EUR, EUR−1 y −1 EUR.",
                options
            ),
            "menos veintiuna ventanas; menos un vatio y menos tres coma cinco cero vatios; menos un euro, menos un euro y menos un euro."
        );
        for input in ["−9223372036854775809", "−−21", "−1.2.3", "−01W", "−1,2EUR"] {
            assert_eq!(spoken_text(input, options), input);
        }
    }

    #[test]
    fn explicit_path_email_and_url_context_reuses_writers() {
        for (contents_value, input_entry, anticipated) in [
            (
                ContentKind::DirectoryPath,
                "/tmp/archivo_2.txt",
                "barra tmp barra archivo guion bajo 2 punto txt",
            ),
            (
                ContentKind::Mail,
                "ana.perez@example.org",
                "ana punto perez arroba example punto org",
            ),
            (
                ContentKind::Url,
                "https://ejemplo.ar/v2",
                "https dos puntos barra barra ejemplo punto ar barra v2",
            ),
        ] {
            assert_eq!(
                spoken_text(
                    input_entry,
                    NormalizationOptions {
                        contents_value,
                        ..NormalizationOptions::default()
                    }
                ),
                anticipated
            );
        }
    }

    #[test]
    fn optional_identifiers_preserve_acronyms_unicode_and_digits() {
        let input_entry = "mañanaTarde_XMLParser_v2";
        assert_eq!(
            spoken_text(
                input_entry,
                NormalizationOptions {
                    separate_identifiers: true,
                    ..NormalizationOptions::default()
                }
            ),
            "mañana Tarde _ XML Parser _ v 2"
        );
        assert_eq!(
            spoken_text(
                input_entry,
                NormalizationOptions {
                    separate_identifiers: true,
                    score: PunctuationLevel::Everyone,
                    ..NormalizationOptions::default()
                }
            ),
            "mañana Tarde guion bajo XML Parser guion bajo v 2"
        );
    }

    #[test]
    fn application_dictionary_wins_without_reexpanding_replacement() {
        let global = [
            DictionaryEntry {
                original: "blindtext",
                pronunciation: "lector global",
            },
            DictionaryEntry {
                original: "21",
                pronunciation: "número especial",
            },
        ];
        let application_layer = [
            DictionaryEntry {
                original: "blindtext",
                pronunciation: "21 app",
            },
            DictionaryEntry {
                original: "blindtext",
                pronunciation: "otra",
            },
            DictionaryEntry {
                original: "silencio",
                pronunciation: "",
            },
        ];
        let global = PronunciationDictionary::new_item(&global);
        let application_layer = PronunciationDictionary::new_item(&application_layer);
        let options = NormalizationOptions {
            dictionary_global: &global,
            dictionary_application: &application_layer,
            ..NormalizationOptions::default()
        };
        assert_eq!(
            spoken_text("blindtext, 21 silencio BLINDTEXT", options),
            "21 app, número especial  BLINDTEXT"
        );
    }

    #[test]
    fn index_prefers_full_token_and_respects_explicit_silence() {
        let global = PronunciationDictionary::new_item(&[
            DictionaryEntry {
                original: "hola!",
                pronunciation: "global completo",
            },
            DictionaryEntry {
                original: "hola",
                pronunciation: "global núcleo",
            },
        ]);
        let application_layer = PronunciationDictionary::new_item(&[
            DictionaryEntry {
                original: "hola",
                pronunciation: "aplicación núcleo",
            },
            DictionaryEntry {
                original: "hola!",
                pronunciation: "aplicación completo",
            },
            DictionaryEntry {
                original: "hola!",
                pronunciation: "duplicado",
            },
            DictionaryEntry {
                original: "silencio!",
                pronunciation: "",
            },
            DictionaryEntry {
                original: "silencio",
                pronunciation: "no debe sonar",
            },
        ]);
        let options = NormalizationOptions {
            dictionary_global: &global,
            dictionary_application: &application_layer,
            score: PunctuationLevel::Everyone,
            ..NormalizationOptions::default()
        };
        assert_eq!(
            spoken_text("hola! silencio!", options),
            "aplicación completo "
        );
        assert_eq!(spoken_text("HOLA!", options), "HOLA exclamación");
    }

    #[test]
    fn names_or_preserves_symbols_using_catalog() {
        assert_eq!(
            spoken_text("hola,mundo; 🦀 λ §", NormalizationOptions::default()),
            "hola,mundo; cangrejo λ §"
        );
        assert_eq!(
            spoken_text(
                "hola,mundo; 🦀 λ §",
                NormalizationOptions {
                    score: PunctuationLevel::Several,
                    ..NormalizationOptions::default()
                }
            ),
            "hola coma mundo; cangrejo λ §"
        );
        assert_eq!(
            spoken_text(
                "¿sí?",
                NormalizationOptions {
                    score: PunctuationLevel::Everyone,
                    ..NormalizationOptions::default()
                }
            ),
            "interrogación de apertura sí interrogación"
        );
    }

    #[test]
    fn normalizes_math_symbols_only_when_complete_and_preserves_compound_decimals() {
        for (symbol, object_name, _) in crate::symbols_mathematical::CATALOG {
            let input_entry = symbol.to_string();
            assert_eq!(
                spoken_text(&input_entry, NormalizationOptions::default()),
                input_entry
            );
            for score in [PunctuationLevel::Several, PunctuationLevel::TheMajority] {
                assert_eq!(
                    spoken_text(
                        &input_entry,
                        NormalizationOptions {
                            score,
                            ..NormalizationOptions::default()
                        }
                    ),
                    input_entry
                );
            }
            assert_eq!(
                spoken_text(
                    &input_entry,
                    NormalizationOptions {
                        score: PunctuationLevel::Everyone,
                        ..NormalizationOptions::default()
                    }
                ),
                object_name
            );
        }
        let everyone = NormalizationOptions {
            score: PunctuationLevel::Everyone,
            ..NormalizationOptions::default()
        };
        assert_eq!(spoken_text("2×3", everyone), "2×3");
        assert_eq!(spoken_text("1,5", everyone), "1,5");
    }

    #[test]
    fn i64_digits_and_boundaries_follow_style() {
        assert_eq!(
            spoken_text(
                "-21 +07",
                NormalizationOptions {
                    numbers: NumberStyle::Digits,
                    ..NormalizationOptions::default()
                }
            ),
            "menos dos uno más cero siete"
        );
        for number in [i64::MIN, i64::MAX] {
            let mut anticipated = String::new();
            write_cardinal(number, &mut anticipated).unwrap();
            assert_eq!(
                spoken_text(&number.to_string(), NormalizationOptions::default()),
                anticipated
            );
        }
    }

    #[test]
    fn preserves_unicode_spaces_and_out_of_catalog_text() {
        assert_eq!(
            spoken_text("árbol\tλ\n🦀\u{2003}𐍈", NormalizationOptions::default()),
            "árbol\tλ\ncangrejo\u{2003}𐍈"
        );
        assert_eq!(spoken_text("", NormalizationOptions::default()), "");
    }

    #[test]
    fn writer_error_is_not_hidden_or_misreported_as_unknown_format() {
        struct Limited {
            calls: usize,
        }
        impl Write for Limited {
            fn write_str(&mut self, _: &str) -> fmt::Result {
                self.calls += 1;
                if self.calls < 3 {
                    Ok(())
                } else {
                    Err(fmt::Error)
                }
            }
        }
        let mut destination = Limited { calls: 0 };
        assert_eq!(
            normalize(
                "21º 02/11/2026",
                NormalizationOptions::default(),
                &mut destination
            ),
            Err(fmt::Error)
        );
        assert_eq!(destination.calls, 3);
    }
    #[test]
    fn no_context_hides_first_destination_failure() {
        struct Unsuccessful;
        impl Write for Unsuccessful {
            fn write_str(&mut self, _: &str) -> fmt::Result {
                Err(fmt::Error)
            }
        }
        for input_entry in ["21", "21º", "02/11/2026", "09:07", "dr.", "λ", "1.2.3", "¿"] {
            assert_eq!(
                normalize(
                    input_entry,
                    NormalizationOptions {
                        score: PunctuationLevel::Everyone,
                        ..NormalizationOptions::default()
                    },
                    &mut Unsuccessful
                ),
                Err(fmt::Error)
            );
        }
        for contents_value in [
            ContentKind::DirectoryPath,
            ContentKind::Mail,
            ContentKind::Url,
        ] {
            assert_eq!(
                normalize(
                    "/a@b.c",
                    NormalizationOptions {
                        contents_value,
                        ..NormalizationOptions::default()
                    },
                    &mut Unsuccessful
                ),
                Err(fmt::Error)
            );
        }
    }
    #[test]
    fn core_application_dictionary_overrides_global_complete_token_dictionary() {
        let global = [DictionaryEntry {
            original: "hola!",
            pronunciation: "global",
        }];
        let application_layer = [DictionaryEntry {
            original: "hola",
            pronunciation: "aplicación",
        }];
        let global = PronunciationDictionary::new_item(&global);
        let application_layer = PronunciationDictionary::new_item(&application_layer);
        let options = NormalizationOptions {
            dictionary_global: &global,
            dictionary_application: &application_layer,
            score: PunctuationLevel::Everyone,
            ..NormalizationOptions::default()
        };
        assert_eq!(spoken_text("hola!", options), "aplicación exclamación");
        assert_eq!(
            spoken_text(
                "hola!",
                NormalizationOptions {
                    score: PunctuationLevel::NothingSelected,
                    ..options
                }
            ),
            "aplicación!"
        );
    }

    #[test]
    fn optional_repetitions_follow_formats_and_dictionaries() {
        let options = NormalizationOptions {
            threshold_repetition: 3,
            ..NormalizationOptions::default()
        };
        assert_eq!(spoken_text("ñññ", NormalizationOptions::default()), "ñññ");
        assert_eq!(spoken_text("ñññX", options), "ñ repetido tres veces X");
        assert_eq!(spoken_text("111", options), "ciento once");
        assert_eq!(
            spoken_text(
                "/aaa/111 aaaa@b.org 999999999999999999999 999999999999999999999º",
                options
            ),
            "/aaa/111 aaaa@b.org 999999999999999999999 999999999999999999999º"
        );
        let dictionary = [DictionaryEntry {
            original: "ñññ",
            pronunciation: "especial",
        }];
        let dictionary = PronunciationDictionary::new_item(&dictionary);
        assert_eq!(
            spoken_text(
                "ñññ",
                NormalizationOptions {
                    dictionary_global: &dictionary,
                    ..options
                }
            ),
            "especial"
        );
    }
    #[test]
    fn repetition_preserves_punctuation_of_short_internal_symbols() {
        let options = NormalizationOptions {
            threshold_repetition: 3,
            ..NormalizationOptions::default()
        };
        assert_eq!(spoken_text("aaa?b", options), "a repetido tres veces?b");
        assert_eq!(
            spoken_text(
                "aaa?b",
                NormalizationOptions {
                    score: PunctuationLevel::Everyone,
                    ..options
                }
            ),
            "a repetido tres veces interrogación b"
        );
    }
    #[test]
    fn preserves_repeated_internal_punctuation_without_merging_words() {
        let options = NormalizationOptions {
            threshold_repetition: 3,
            ..NormalizationOptions::default()
        };
        assert_eq!(spoken_text("a!!!b", options), "a!!!b");
    }
}
