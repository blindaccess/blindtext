//! The time, the date, the battery and the system usage, spoken on request (f20.029).

use std::fmt::{self, Write};

use domain::{BatteryLevel, Charging, CivilInstant, SystemUsage};

use crate::language::SessionLanguage;

/// Says the time as «15:42».
///
/// # Errors
/// Propagates the buffer write error.
pub fn write_clock(destination: &mut impl Write, instant: CivilInstant) -> fmt::Result {
    write!(
        destination,
        "{}:{:02}",
        instant.hour.hour(),
        instant.hour.minute()
    )
}

/// Says the date with the day of the week.
///
/// # Errors
/// Propagates the buffer write error.
pub fn write_calendar(
    destination: &mut impl Write,
    instant: CivilInstant,
    language: SessionLanguage,
) -> fmt::Result {
    let (weekday, month) = names(instant, language);
    let date = instant.date;
    match language {
        SessionLanguage::Spanish => write!(
            destination,
            "{weekday} {} de {month} de {}",
            date.day(),
            date.year()
        ),
        SessionLanguage::English => write!(
            destination,
            "{weekday}, {month} {}, {}",
            date.day(),
            date.year()
        ),
    }
}

/// the name of the day of the week and of the month in the session's language.
fn names(instant: CivilInstant, language: SessionLanguage) -> (&'static str, &'static str) {
    const DAYS: [(&str, &str); 7] = [
        ("lunes", "Monday"),
        ("martes", "Tuesday"),
        ("miércoles", "Wednesday"),
        ("jueves", "Thursday"),
        ("viernes", "Friday"),
        ("sábado", "Saturday"),
        ("domingo", "Sunday"),
    ];
    const MONTHS: [(&str, &str); 12] = [
        ("enero", "January"),
        ("febrero", "February"),
        ("marzo", "March"),
        ("abril", "April"),
        ("mayo", "May"),
        ("junio", "June"),
        ("julio", "July"),
        ("agosto", "August"),
        ("septiembre", "September"),
        ("octubre", "October"),
        ("noviembre", "November"),
        ("diciembre", "December"),
    ];
    let day = DAYS[usize::from(instant.weekday % 7)];
    let month = MONTHS[usize::from(instant.date.month().saturating_sub(1) % 12)];
    (language.text(day.0, day.1), language.text(month.0, month.1))
}

/// Says the battery charge and whether it is charging, or that there is no battery.
///
/// # Errors
/// Propagates the buffer write error.
pub fn write_battery(
    destination: &mut impl Write,
    battery: Option<BatteryLevel>,
    language: SessionLanguage,
) -> fmt::Result {
    let Some(battery) = battery else {
        return destination.write_str(language.text("Sin batería", "No battery"));
    };
    let state = match battery.charging {
        Charging::Charging => language.text(", cargando", ", charging"),
        Charging::Discharging => language.text(", descargando", ", discharging"),
        Charging::Full => language.text(", llena", ", full"),
        Charging::Held => language.text(", sin cargar", ", not charging"),
        Charging::Unknown => "",
    };
    let heading = language.text("Batería al", "Battery at");
    let percent = language.text("por ciento", "percent");
    write!(
        destination,
        "{heading} {} {percent}{state}",
        battery.percent
    )?;
    if battery.is_partial {
        destination.write_str(language.text(
            ". Puede haber otra que no se pudo leer",
            ". There may be another one that could not be read",
        ))?;
    }
    Ok(())
}

/// Says the processor load and the memory in use.
///
/// # Errors
/// Propagates the buffer write error.
pub fn write_usage(
    destination: &mut impl Write,
    usage: SystemUsage,
    language: SessionLanguage,
) -> fmt::Result {
    let separator = language.text(",", ".");
    let whole = usage.load_hundredths / 100;
    let hundredths = usage.load_hundredths % 100;
    let (load, memory, percent) = (
        language.text("Carga del procesador", "Processor load"),
        language.text("memoria en uso", "memory in use"),
        language.text("por ciento", "percent"),
    );
    write!(
        destination,
        "{load} {whole}{separator}{hundredths:02}, {memory} {} {percent}",
        usage.memory_percent
    )
}

#[cfg(test)]
#[path = "system_report/test_suite.rs"]
mod test_suite;
