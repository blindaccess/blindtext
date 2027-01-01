use domain::{BatteryLevel, Charging, CivilInstant, SystemUsage};

use super::{write_battery, write_calendar, write_clock, write_usage};
use crate::language::SessionLanguage::{English, Spanish};

fn friday() -> CivilInstant {
    CivilInstant::from_seconds(1_797_003_720 - 3 * 3600).expect("instante válido")
}

#[test]
fn says_the_clock_and_the_calendar() {
    let mut phrase = String::new();
    write_clock(&mut phrase, friday()).expect("escritor de cadena");
    assert_eq!(phrase, "12:42");
    phrase.clear();
    write_calendar(&mut phrase, friday(), Spanish).expect("escritor de cadena");
    assert_eq!(phrase, "viernes 11 de diciembre de 2026");
    phrase.clear();
    write_calendar(&mut phrase, friday(), English).expect("escritor de cadena");
    assert_eq!(phrase, "Friday, December 11, 2026");
}

#[test]
fn says_the_battery_or_its_absence() {
    let mut phrase = String::new();
    let battery = BatteryLevel {
        percent: 80,
        charging: Charging::Charging,
        is_partial: false,
    };
    write_battery(&mut phrase, Some(battery), Spanish).expect("escritor de cadena");
    assert_eq!(phrase, "Batería al 80 por ciento, cargando");
    for (charging, expected) in [
        (Charging::Held, "Batería al 80 por ciento, sin cargar"),
        (Charging::Unknown, "Batería al 80 por ciento"),
    ] {
        phrase.clear();
        let battery = BatteryLevel {
            charging,
            ..battery
        };
        write_battery(&mut phrase, Some(battery), Spanish).expect("escritor de cadena");
        assert_eq!(phrase, expected);
    }
    phrase.clear();
    // the state of the battery alone does not tell whether the computer is plugged in
    let held = BatteryLevel {
        charging: Charging::Held,
        ..battery
    };
    write_battery(&mut phrase, Some(held), English).expect("escritor de cadena");
    assert_eq!(phrase, "Battery at 80 percent, not charging");
    phrase.clear();
    let partial = BatteryLevel {
        is_partial: true,
        ..battery
    };
    write_battery(&mut phrase, Some(partial), Spanish).expect("escritor de cadena");
    assert_eq!(
        phrase,
        "Batería al 80 por ciento, cargando. Puede haber otra que no se pudo leer"
    );
    phrase.clear();
    write_battery(&mut phrase, None, English).expect("escritor de cadena");
    assert_eq!(phrase, "No battery");
}

#[test]
fn says_the_load_and_the_memory() {
    let mut phrase = String::new();
    let usage = SystemUsage {
        load_hundredths: 42,
        memory_percent: 45,
    };
    write_usage(&mut phrase, usage, Spanish).expect("escritor de cadena");
    assert_eq!(
        phrase,
        "Carga del procesador 0,42, memoria en uso 45 por ciento"
    );
    phrase.clear();
    write_usage(&mut phrase, usage, English).expect("escritor de cadena");
    assert_eq!(phrase, "Processor load 0.42, memory in use 45 percent");
}
