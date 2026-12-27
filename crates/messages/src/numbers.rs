//! Cardinal and ordinal expansion without reserving memory.

use std::fmt::{self, Write};

use domain::TextFixed;

mod ordinals;
mod sign;
pub(crate) use ordinals::write_ordinal_marked;
pub(crate) use sign::{MINUS_SIGN, Sign};

const MAXIMUM_ORDINAL: u16 = 9_999;

/// Writes a control value using the decimal separator of the session.
///
/// # Errors
/// Returns the destination writer's error.
pub fn write_control_value(
    output: &mut impl Write,
    value: f64,
    language: crate::language::SessionLanguage,
) -> fmt::Result {
    match language {
        crate::language::SessionLanguage::Spanish => write_value_control(output, value),
        crate::language::SessionLanguage::English => write!(output, "{value}"),
    }
}

/// Writes the numeric value of a control with the Spanish decimal comma.
///
/// # Errors
/// The destination cannot complete the write.
pub fn write_value_control(destination: &mut impl Write, input_value: f64) -> fmt::Result {
    // The longest f64 decimal is a negative subnormal.
    let mut number = TextFixed::<328>::new_item();
    write!(number, "{input_value}")?;
    match number.as_str().split_once('.') {
        Some((integer, fraction)) => write!(destination, "{integer},{fraction}"),
        None => destination.write_str(number.as_str()),
    }
}

/// Error writing an ordinal outside the supported range or to a failed writer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorOrdinal {
    OutsideOfRange(u16),
    ErrorOfWriting(fmt::Error),
}

impl From<fmt::Error> for ErrorOrdinal {
    fn from(error: fmt::Error) -> Self {
        Self::ErrorOfWriting(error)
    }
}

/// Writes a Spanish cardinal for any signed 64-bit integer.
///
/// Uses the long scale: million equals 10^6, billón 10^12 and trillón 10^18. The forms are
/// masculine for standalone use.
///
/// # Errors
///
/// Returns the writer's error if it cannot complete the output.
pub fn write_cardinal(number: i64, destination: &mut impl Write) -> fmt::Result {
    if number < 0 {
        destination.write_str("menos ")?;
    }

    let magnitude = number.unsigned_abs();
    if magnitude == 0 {
        return destination.write_str("cero");
    }

    write_cardinal_u64(magnitude, Form::Separated, destination)
}

/// Writes the agreed quantity before a masculine noun.
pub(crate) fn write_amount_masculine(number: u64, destination: &mut impl Write) -> fmt::Result {
    write_amount_nominal(number, Form::Masculine, destination)
}

/// Writes the quantity before a known feminine noun.
pub(crate) fn write_amount_feminine(number: u64, destination: &mut impl Write) -> fmt::Result {
    write_amount_nominal(number, Form::Feminine, destination)
}

/// Writes a count before its noun: digits, or words when a Spanish number agrees with the noun.
pub(crate) fn write_count(
    destination: &mut impl Write,
    count: usize,
    feminine: bool,
    language: crate::language::SessionLanguage,
) -> fmt::Result {
    let count = u64::try_from(count).map_err(|_| fmt::Error)?;
    let one = count % 10 == 1 && count % 100 != 11;
    let hundreds = feminine && (200..1_000).contains(&(count % 1_000));
    match language {
        crate::language::SessionLanguage::Spanish if feminine && (one || hundreds) => {
            write_amount_feminine(count, destination)
        }
        crate::language::SessionLanguage::Spanish if one => {
            write_amount_masculine(count, destination)
        }
        _ => write!(destination, "{count}"),
    }
}

fn write_amount_nominal(number: u64, form: Form, destination: &mut impl Write) -> fmt::Result {
    if number == 0 {
        return destination.write_str("cero");
    }
    write_cardinal_u64(number, form, destination)?;
    if number.is_multiple_of(1_000_000) {
        destination.write_str(" de")?;
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    Separated,
    Masculine,
    Feminine,
}

fn write_cardinal_u64(mut number: u64, form: Form, destination: &mut impl Write) -> fmt::Result {
    let scales = [
        (
            1_000_000_000_000_000_000,
            ScaleRange::Name("trillón", "trillones"),
        ),
        (1_000_000_000_000, ScaleRange::Name("billón", "billones")),
        (1_000_000, ScaleRange::Name("millón", "millones")),
        (1, ScaleRange::Units),
    ];
    let mut there_is_text = false;

    for (factor, scale_extent) in scales {
        let object_group = number / factor;
        number %= factor;
        if object_group == 0 {
            continue;
        }

        if there_is_text {
            destination.write_char(' ')?;
        }
        write_group(object_group, scale_extent, form, destination)?;
        there_is_text = true;
    }

    Ok(())
}

#[derive(Clone, Copy)]
enum ScaleRange {
    Name(&'static str, &'static str),
    Units,
}

fn write_group(
    object_group: u64,
    scale_extent: ScaleRange,
    form: Form,
    destination: &mut impl Write,
) -> fmt::Result {
    match scale_extent {
        ScaleRange::Name(singular, plural) => {
            write_until_million(object_group, Form::Masculine, destination)?;
            destination.write_char(' ')?;
            destination.write_str(if object_group == 1 { singular } else { plural })
        }
        ScaleRange::Units => write_until_million(object_group, form, destination),
    }
}

fn write_until_million(number: u64, form: Form, destination: &mut impl Write) -> fmt::Result {
    if number == 0 {
        return destination.write_str("cero");
    }

    let thousands = number / 1_000;
    let remainder = number % 1_000;
    if thousands > 0 {
        if thousands == 1 {
            destination.write_str("mil")?;
        } else {
            write_until_thousand(
                thousands,
                if form == Form::Feminine {
                    Form::Feminine
                } else {
                    Form::Masculine
                },
                destination,
            )?;
            destination.write_str(" mil")?;
        }
    }
    if remainder > 0 {
        if thousands > 0 {
            destination.write_char(' ')?;
        }
        write_until_thousand(remainder, form, destination)?;
    }
    Ok(())
}

fn write_until_thousand(number: u64, form: Form, destination: &mut impl Write) -> fmt::Result {
    if number == 0 {
        return destination.write_str("cero");
    }

    let hundreds = number / 100;
    let remainder = number % 100;
    if hundreds > 0 {
        let lexical_item = match hundreds {
            1 if remainder == 0 => "cien",
            1 => "ciento",
            2 if form == Form::Feminine => "doscientas",
            2 => "doscientos",
            3 if form == Form::Feminine => "trescientas",
            3 => "trescientos",
            4 if form == Form::Feminine => "cuatrocientas",
            4 => "cuatrocientos",
            5 if form == Form::Feminine => "quinientas",
            5 => "quinientos",
            6 if form == Form::Feminine => "seiscientas",
            6 => "seiscientos",
            7 if form == Form::Feminine => "setecientas",
            7 => "setecientos",
            8 if form == Form::Feminine => "ochocientas",
            8 => "ochocientos",
            9 if form == Form::Feminine => "novecientas",
            9 => "novecientos",
            _ => return Ok(()),
        };
        destination.write_str(lexical_item)?;
        if remainder == 0 {
            return Ok(());
        }
        destination.write_char(' ')?;
    }

    write_until_one_hundred(
        remainder.max(if hundreds == 0 { number } else { 0 }),
        form,
        destination,
    )
}

fn write_until_one_hundred(number: u64, form: Form, destination: &mut impl Write) -> fmt::Result {
    let lexical_item = match number {
        0 => "cero",
        1 => match form {
            Form::Masculine => "un",
            Form::Feminine => "una",
            Form::Separated => "uno",
        },
        2 => "dos",
        3 => "tres",
        4 => "cuatro",
        5 => "cinco",
        6 => "seis",
        7 => "siete",
        8 => "ocho",
        9 => "nueve",
        10 => "diez",
        11 => "once",
        12 => "doce",
        13 => "trece",
        14 => "catorce",
        15 => "quince",
        16 => "dieciséis",
        17 => "diecisiete",
        18 => "dieciocho",
        19 => "diecinueve",
        20 => "veinte",
        21 => match form {
            Form::Masculine => "veintiún",
            Form::Feminine => "veintiuna",
            Form::Separated => "veintiuno",
        },
        22 => "veintidós",
        23 => "veintitrés",
        24 => "veinticuatro",
        25 => "veinticinco",
        26 => "veintiséis",
        27 => "veintisiete",
        28 => "veintiocho",
        29 => "veintinueve",
        _ => "",
    };
    if !lexical_item.is_empty() {
        return destination.write_str(lexical_item);
    }

    let ten = number / 10;
    let unit = number % 10;
    let word_ten = match ten {
        3 => "treinta",
        4 => "cuarenta",
        5 => "cincuenta",
        6 => "sesenta",
        7 => "setenta",
        8 => "ochenta",
        9 => "noventa",
        _ => return Ok(()),
    };
    destination.write_str(word_ten)?;
    if unit > 0 {
        destination.write_str(if unit == 1 {
            match form {
                Form::Masculine => " y un",
                Form::Feminine => " y una",
                Form::Separated => " y uno",
            }
        } else {
            " y "
        })?;
        if unit != 1 {
            let word_unit = match unit {
                2 => "dos",
                3 => "tres",
                4 => "cuatro",
                5 => "cinco",
                6 => "seis",
                7 => "siete",
                8 => "ocho",
                9 => "nueve",
                _ => return Ok(()),
            };
            destination.write_str(word_unit)?;
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FormOrdinal {
    Separated,
    Masculine,
    Feminine,
    Abbreviated,
}

impl FormOrdinal {
    const fn apocopated(self) -> bool {
        matches!(self, Self::Masculine | Self::Abbreviated)
    }
}

/// Writes a masculine ordinal from 1 to 9999.
///
/// # Errors
/// Returns [`ErrorOrdinal::FueraDeRango`] outside the supported range and
/// [`ErrorOrdinal::ErrorDeEscritura`] if the destination fails.
pub fn write_ordinal(number: u16, destination: &mut impl Write) -> Result<(), ErrorOrdinal> {
    write_ordinal_form(number, FormOrdinal::Separated, destination)
}

/// Writes the explicit feminine form of an ordinal between 1 and 9999.
///
/// # Errors
/// Returns [`ErrorOrdinal::FueraDeRango`] outside the supported range and
/// [`ErrorOrdinal::ErrorDeEscritura`] if the destination fails.
pub fn write_ordinal_feminine(
    number: u16,
    destination: &mut impl Write,
) -> Result<(), ErrorOrdinal> {
    write_ordinal_form(number, FormOrdinal::Feminine, destination)
}

fn write_ordinal_form(
    number: u16,
    form: FormOrdinal,
    destination: &mut impl Write,
) -> Result<(), ErrorOrdinal> {
    if !(1..=MAXIMUM_ORDINAL).contains(&number) {
        return Err(ErrorOrdinal::OutsideOfRange(number));
    }
    let many_thousands = number / 1_000;
    let remainder = number % 1_000;
    if many_thousands > 0 {
        if many_thousands > 1 {
            write_until_one_hundred(u64::from(many_thousands), Form::Separated, destination)?;
        }
        write_word_ordinal("milésimo", form, destination)?;
        if remainder == 0 {
            return Ok(());
        }
        destination.write_char(' ')?;
    }
    write_ordinal_until_999(remainder, form, destination)
}

fn write_ordinal_until_999(
    number: u16,
    form: FormOrdinal,
    destination: &mut impl Write,
) -> Result<(), ErrorOrdinal> {
    const HUNDREDS: [&str; 9] = [
        "centésimo",
        "ducentésimo",
        "tricentésimo",
        "cuadringentésimo",
        "quingentésimo",
        "sexcentésimo",
        "septingentésimo",
        "octingentésimo",
        "noningentésimo",
    ];

    let hundreds = number / 100;
    let remainder = number % 100;
    if hundreds > 0 {
        let lexical_item = HUNDREDS
            .get(usize::from(hundreds - 1))
            .ok_or(ErrorOrdinal::OutsideOfRange(number))?;
        write_word_ordinal(lexical_item, form, destination)?;
        if remainder == 0 {
            return Ok(());
        }
        destination.write_char(' ')?;
    }

    write_ordinal_lesser_of_one_hundred(remainder, form, destination)?;
    Ok(())
}

// The only entries are static ordinal forms of the masculine table, all ending in «o». The
// conversion affects only that ending; it does not transform arbitrary text nor the output. The
// apocopes chosen by the caller are written before reaching this function.
fn write_word_ordinal(
    lexical_item: &'static str,
    form: FormOrdinal,
    destination: &mut impl Write,
) -> fmt::Result {
    if form == FormOrdinal::Feminine {
        let root = lexical_item.strip_suffix('o').ok_or(fmt::Error)?;
        destination.write_str(root)?;
        destination.write_char('a')
    } else {
        destination.write_str(lexical_item)
    }
}

const ORDINALS_LESSER_OF_TWENTY: [&str; 20] = [
    "",
    "primero",
    "segundo",
    "tercero",
    "cuarto",
    "quinto",
    "sexto",
    "séptimo",
    "octavo",
    "noveno",
    "décimo",
    "undécimo",
    "duodécimo",
    "decimotercero",
    "decimocuarto",
    "decimoquinto",
    "decimosexto",
    "decimoséptimo",
    "decimoctavo",
    "decimonoveno",
];
const TENS_ORDINALS: [&str; 10] = [
    "",
    "",
    "vigésimo",
    "trigésimo",
    "cuadragésimo",
    "quincuagésimo",
    "sexagésimo",
    "septuagésimo",
    "octogésimo",
    "nonagésimo",
];

fn write_ordinal_lesser_of_one_hundred(
    number: u16,
    form: FormOrdinal,
    destination: &mut impl Write,
) -> fmt::Result {
    if number == 0 {
        return Ok(());
    }
    if let Some(apocope) = apocope_ordinal(number, form) {
        return destination.write_str(apocope);
    }
    if let Some(lexical_item) = ORDINALS_LESSER_OF_TWENTY.get(usize::from(number)) {
        return write_word_ordinal(lexical_item, form, destination);
    }
    let ten = TENS_ORDINALS
        .get(usize::from(number / 10))
        .ok_or(fmt::Error)?;
    write_word_ordinal(ten, form, destination)?;
    let unit = number % 10;
    if unit == 0 {
        return Ok(());
    }
    destination.write_char(' ')?;
    write_ordinal_lesser_of_one_hundred(unit, form, destination)
}

fn apocope_ordinal(number: u16, form: FormOrdinal) -> Option<&'static str> {
    if !form.apocopated() {
        return None;
    }
    match number {
        1 => Some("primer"),
        3 => Some("tercer"),
        11 if form == FormOrdinal::Abbreviated => Some("decimoprimer"),
        13 => Some("decimotercer"),
        _ => None,
    }
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]

    use super::{ErrorOrdinal, write_cardinal, write_ordinal, write_ordinal_feminine};
    use std::fmt::{self, Write};

    fn cardinal(number: i64) -> String {
        let mut spoken_text = String::new();
        write_cardinal(number, &mut spoken_text).unwrap();
        spoken_text
    }

    fn ordinal(number: u16) -> String {
        let mut spoken_text = String::new();
        write_ordinal(number, &mut spoken_text).unwrap();
        spoken_text
    }

    fn ordinal_feminine(number: u16) -> String {
        let mut spoken_text = String::new();
        write_ordinal_feminine(number, &mut spoken_text).unwrap();
        spoken_text
    }

    struct WriterLimited<'a> {
        buffer: &'a mut [u8],
        written_items: usize,
    }

    impl Write for WriterLimited<'_> {
        fn write_str(&mut self, spoken_text: &str) -> fmt::Result {
            let Some(end_point) = self.written_items.checked_add(spoken_text.len()) else {
                return Err(fmt::Error);
            };
            if end_point > self.buffer.len() {
                return Err(fmt::Error);
            }
            self.buffer[self.written_items..end_point].copy_from_slice(spoken_text.as_bytes());
            self.written_items = end_point;
            Ok(())
        }
    }

    #[test]
    fn common_cardinals_and_irregular_forms() {
        for (number, anticipated) in [
            (0, "cero"),
            (1, "uno"),
            (16, "dieciséis"),
            (21, "veintiuno"),
            (31, "treinta y uno"),
            (100, "cien"),
            (101, "ciento uno"),
            (500, "quinientos"),
            (700, "setecientos"),
            (900, "novecientos"),
            (1_000, "mil"),
            (21_000, "veintiún mil"),
            (31_000_000, "treinta y un millones"),
            (1_000_000, "un millón"),
            (1_000_000_000, "mil millones"),
            (1_000_000_000_000, "un billón"),
            (1_000_000_000_000_000, "mil billones"),
            (1_000_000_000_000_000_000, "un trillón"),
            (
                i64::MAX,
                "nueve trillones doscientos veintitrés mil trescientos setenta y dos billones treinta y seis mil ochocientos cincuenta y cuatro millones setecientos setenta y cinco mil ochocientos siete",
            ),
            (
                i64::MIN,
                "menos nueve trillones doscientos veintitrés mil trescientos setenta y dos billones treinta y seis mil ochocientos cincuenta y cuatro millones setecientos setenta y cinco mil ochocientos ocho",
            ),
        ] {
            assert_eq!(cardinal(number), anticipated, "{number}");
        }
    }

    #[test]
    fn apocopates_uno_before_thousands_and_millions() {
        assert_eq!(cardinal(21_000), "veintiún mil");
        assert_eq!(cardinal(31_000), "treinta y un mil");
        assert_eq!(cardinal(101_000), "ciento un mil");
        assert_eq!(cardinal(21_000_000), "veintiún millones");
        assert_eq!(cardinal(101_000_000), "ciento un millones");
    }

    #[test]
    fn formats_1001_million_cardinal_with_thousands_and_remainder() {
        assert_eq!(cardinal(1_001_000_000), "mil un millones");
        assert_eq!(cardinal(21_001_000_000), "veintiún mil un millones");
    }

    #[test]
    fn formats_1001_billion_cardinal_with_thousands_and_remainder() {
        assert_eq!(cardinal(1_001_000_000_000_000), "mil un billones");
    }

    #[test]
    fn compound_masculine_ordinals_through_9999() {
        for (number, anticipated) in [
            (1, "primero"),
            (11, "undécimo"),
            (12, "duodécimo"),
            (13, "decimotercero"),
            (20, "vigésimo"),
            (21, "vigésimo primero"),
            (31, "trigésimo primero"),
            (99, "nonagésimo noveno"),
            (100, "centésimo"),
            (101, "centésimo primero"),
            (200, "ducentésimo"),
            (500, "quingentésimo"),
            (700, "septingentésimo"),
            (900, "noningentésimo"),
            (999, "noningentésimo nonagésimo noveno"),
            (1_000, "milésimo"),
            (1_248, "milésimo ducentésimo cuadragésimo octavo"),
            (2_000, "dosmilésimo"),
            (3_345, "tresmilésimo tricentésimo cuadragésimo quinto"),
            (9_999, "nuevemilésimo noningentésimo nonagésimo noveno"),
        ] {
            assert_eq!(ordinal(number), anticipated, "{number}");
        }
    }

    #[test]
    fn compound_feminine_ordinals_through_9999() {
        for (number, anticipated) in [
            (1, "primera"),
            (3, "tercera"),
            (11, "undécima"),
            (13, "decimotercera"),
            (20, "vigésima"),
            (21, "vigésima primera"),
            (31, "trigésima primera"),
            (99, "nonagésima novena"),
            (100, "centésima"),
            (101, "centésima primera"),
            (200, "ducentésima"),
            (500, "quingentésima"),
            (999, "noningentésima nonagésima novena"),
            (1_001, "milésima primera"),
            (2_100, "dosmilésima centésima"),
            (9_999, "nuevemilésima noningentésima nonagésima novena"),
        ] {
            assert_eq!(ordinal_feminine(number), anticipated, "{number}");
        }
    }

    #[test]
    fn out_of_range_feminine_ordinal_is_not_written() {
        for number in [0, 10_000] {
            let mut spoken_text = String::new();
            assert_eq!(
                write_ordinal_feminine(number, &mut spoken_text),
                Err(ErrorOrdinal::OutsideOfRange(number)),
            );
            assert_eq!(spoken_text, "");
        }
    }

    #[test]
    fn out_of_range_ordinal_does_not_emit_false_translation() {
        let mut spoken_text = String::new();
        assert_eq!(
            write_ordinal(0, &mut spoken_text),
            Err(ErrorOrdinal::OutsideOfRange(0)),
        );
        assert_eq!(
            write_ordinal(10_000, &mut spoken_text),
            Err(ErrorOrdinal::OutsideOfRange(10_000)),
        );
        assert_eq!(spoken_text, "");
    }

    #[test]
    fn undersized_writers_propagate_format_error() {
        let mut buffer = [];
        let mut output_writer = WriterLimited {
            buffer: &mut buffer,
            written_items: 0,
        };
        assert_eq!(write_cardinal(21, &mut output_writer), Err(fmt::Error));
        assert_eq!(
            write_ordinal(21, &mut output_writer),
            Err(ErrorOrdinal::ErrorOfWriting(fmt::Error)),
        );
        assert_eq!(
            write_ordinal_feminine(21, &mut output_writer),
            Err(ErrorOrdinal::ErrorOfWriting(fmt::Error)),
        );
    }
}
