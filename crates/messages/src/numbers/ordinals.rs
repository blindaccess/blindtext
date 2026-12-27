use std::fmt::{self, Write};

use super::{
    ErrorOrdinal, Form, FormOrdinal, MAXIMUM_ORDINAL, write_ordinal_form, write_ordinal_until_999,
    write_until_million, write_word_ordinal,
};

const SCALES: [(u64, &str); 4] = [
    (1_000_000_000_000_000_000, "trillonésimo"),
    (1_000_000_000_000, "billonésimo"),
    (1_000_000, "millonésimo"),
    (1_000, "milésimo"),
];

pub(crate) fn write_ordinal_marked(
    number: u64,
    form: FormOrdinal,
    destination: &mut impl Write,
) -> Option<fmt::Result> {
    if number == 0 || (form == FormOrdinal::Abbreviated && !matches!(number % 10, 1 | 3)) {
        return None;
    }
    if number <= u64::from(MAXIMUM_ORDINAL) {
        let number = u16::try_from(number).ok()?;
        return Some(write_ordinal_form(number, form, destination).map_err(error_of_output));
    }
    Some(write_scales(number, form, destination))
}

fn write_scales(mut number: u64, form: FormOrdinal, destination: &mut impl Write) -> fmt::Result {
    for (factor, lexical_item) in SCALES {
        let object_group = number / factor;
        if object_group == 0 {
            continue;
        }
        if object_group > 1 {
            write_until_million(
                object_group,
                Form::Masculine,
                &mut PrefixOrdinal(destination),
            )?;
        }
        write_word_ordinal(lexical_item, form, destination)?;
        number %= factor;
        if number == 0 {
            return Ok(());
        }
        destination.write_char(' ')?;
    }
    let remainder = u16::try_from(number).map_err(|_| fmt::Error)?;
    write_ordinal_until_999(remainder, form, destination).map_err(error_of_output)
}

struct PrefixOrdinal<'a, W>(&'a mut W);

impl<W: Write> Write for PrefixOrdinal<'_, W> {
    fn write_str(&mut self, piece: &str) -> fmt::Result {
        for letter in piece.chars().filter(|letter| *letter != ' ') {
            let without_accent = match letter {
                'á' => 'a',
                'é' => 'e',
                'í' | 'y' => 'i',
                'ó' => 'o',
                'ú' => 'u',
                another_item => another_item,
            };
            self.0.write_char(without_accent)?;
        }
        Ok(())
    }
}

fn error_of_output(error: ErrorOrdinal) -> fmt::Error {
    match error {
        ErrorOrdinal::ErrorOfWriting(error) => error,
        ErrorOrdinal::OutsideOfRange(_) => fmt::Error,
    }
}
