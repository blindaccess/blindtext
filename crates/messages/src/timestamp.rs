//! spoken expansion of dates and times in Spanish.

use crate::write_cardinal;
use domain::{Date, Hour};
use std::fmt::{self, Write};

/// writes a date as day, month and year in Spanish.
///
/// # Errors
///
/// returns the error produced by the writer.
pub fn write_date(calendar_date: Date, destination: &mut impl Write) -> fmt::Result {
    write_cardinal(i64::from(calendar_date.day()), destination)?;
    destination.write_str(" de ")?;
    destination.write_str(name_month(calendar_date.month()))?;
    destination.write_str(" de ")?;
    write_cardinal(i64::from(calendar_date.year()), destination)
}

/// writes the 24-hour time with its units and keeps the seconds when present.
///
/// # Errors
///
/// returns the error produced by the writer.
pub fn write_time(hour: Hour, destination: &mut impl Write) -> fmt::Result {
    write_unit_temporary(hour.hour(), true, "hora", "horas", destination)?;
    destination.write_str(", ")?;
    write_unit_temporary(hour.minute(), false, "minuto", "minutos", destination)?;

    if let Some(second_item) = hour.second_item() {
        destination.write_str(", ")?;
        write_unit_temporary(second_item, false, "segundo", "segundos", destination)?;
    }

    Ok(())
}

fn write_unit_temporary(
    quantity: u8,
    woman: bool,
    singular: &str,
    plural: &str,
    destination: &mut impl Write,
) -> fmt::Result {
    write_cardinal_nominal(quantity, woman, destination)?;
    destination.write_char(' ')?;
    destination.write_str(if quantity == 1 { singular } else { plural })
}

fn write_cardinal_nominal(quantity: u8, woman: bool, destination: &mut impl Write) -> fmt::Result {
    if woman {
        crate::numbers::write_amount_feminine(u64::from(quantity), destination)
    } else {
        crate::numbers::write_amount_masculine(u64::from(quantity), destination)
    }
}

const fn name_month(month: u8) -> &'static str {
    match month {
        1 => "enero",
        2 => "febrero",
        3 => "marzo",
        4 => "abril",
        5 => "mayo",
        6 => "junio",
        7 => "julio",
        8 => "agosto",
        9 => "septiembre",
        10 => "octubre",
        11 => "noviembre",
        12 => "diciembre",
        _ => "",
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod test_suite {
    use super::{write_date, write_time};
    use domain::{Date, Hour};
    use std::fmt::{self, Write};

    #[test]
    fn writes_leap_day_and_iso_date_as_words() {
        let calendar_date = Date::new_instance(29, 2, 2000).expect("fecha validada");
        let mut spoken_text = String::new();
        write_date(calendar_date, &mut spoken_text).expect("escritor de cadena");
        assert_eq!(spoken_text, "veintinueve de febrero de dos mil");

        let calendar_date = Date::new_instance(2, 11, 2026).expect("fecha validada");
        spoken_text.clear();
        write_date(calendar_date, &mut spoken_text).expect("escritor de cadena");
        assert_eq!(spoken_text, "dos de noviembre de dos mil veintiséis");
    }

    #[test]
    fn formats_time_with_zero_one_and_present_seconds() {
        let mut spoken_text = String::new();

        write_time(
            Hour::new_instance(0, 0, None).expect("hora válida"),
            &mut spoken_text,
        )
        .expect("escritor de cadena");
        assert_eq!(spoken_text, "cero horas, cero minutos");

        spoken_text.clear();
        write_time(
            Hour::new_instance(1, 1, None).expect("hora válida"),
            &mut spoken_text,
        )
        .expect("escritor de cadena");
        assert_eq!(spoken_text, "una hora, un minuto");

        spoken_text.clear();
        write_time(
            Hour::new_instance(23, 59, Some(59)).expect("hora válida"),
            &mut spoken_text,
        )
        .expect("escritor de cadena");
        assert_eq!(
            spoken_text,
            "veintitrés horas, cincuenta y nueve minutos, cincuenta y nueve segundos"
        );

        spoken_text.clear();
        write_time(
            Hour::new_instance(0, 0, Some(0)).expect("hora válida"),
            &mut spoken_text,
        )
        .expect("escritor de cadena");
        assert_eq!(spoken_text, "cero horas, cero minutos, cero segundos");
    }

    #[test]
    fn apocopates_one_before_noun_units() {
        let mut spoken_text = String::new();
        write_time(
            Hour::new_instance(21, 21, Some(31)).expect("hora válida"),
            &mut spoken_text,
        )
        .expect("escritor de cadena");
        assert_eq!(
            spoken_text,
            "veintiuna horas, veintiún minutos, treinta y un segundos"
        );
    }

    #[test]
    fn propagates_error_of_writer() {
        struct WriterFailed;

        impl Write for WriterFailed {
            fn write_str(&mut self, _text: &str) -> fmt::Result {
                Err(fmt::Error)
            }
        }

        let calendar_date = Date::new_instance(29, 2, 2000).expect("fecha validada");
        let hour = Hour::new_instance(1, 1, Some(0)).expect("hora válida");
        assert_eq!(
            write_date(calendar_date, &mut WriterFailed),
            Err(fmt::Error)
        );
        assert_eq!(write_time(hour, &mut WriterFailed), Err(fmt::Error));
    }
}
