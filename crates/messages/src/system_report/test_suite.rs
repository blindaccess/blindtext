use domain::{BatteryLevel, Charging, CivilInstant, SystemUsage};

use super::{write_battery, write_calendar, write_clock, write_usage};
use crate::language::SessionLanguage::{English, Spanish};

fn friday() -> CivilInstant {
    CivilInstant::from_seconds(1_797_003_720 - 3 * 3600).expect("instante válido")
}

#[test]
fn says_the_clock_and_the_calendar() {
    let mut spoken_text = String::new();
    write_clock(&mut spoken_text, friday()).expect("escritor de cadena");
    assert_eq!(spoken_text, "12:42");
    spoken_text.clear();
    write_calendar(&mut spoken_text, friday(), Spanish).expect("escritor de cadena");
    assert_eq!(spoken_text, "viernes 11 de diciembre de 2026");
    spoken_text.clear();
    write_calendar(&mut spoken_text, friday(), English).expect("escritor de cadena");
    assert_eq!(spoken_text, "Friday, December 11, 2026");
}

#[test]
fn says_the_battery_or_its_absence() {
    let mut spoken_text = String::new();
    let battery = BatteryLevel {
        percent: 80,
        charging: Charging::Charging,
        is_partial: false,
    };
    write_battery(&mut spoken_text, Some(battery), Spanish).expect("escritor de cadena");
    assert_eq!(spoken_text, "Batería al 80 por ciento, cargando");
    for (charging, expected) in [
        (Charging::Held, "Batería al 80 por ciento, sin cargar"),
        (Charging::Unknown, "Batería al 80 por ciento"),
    ] {
        spoken_text.clear();
        let battery = BatteryLevel {
            charging,
            ..battery
        };
        write_battery(&mut spoken_text, Some(battery), Spanish).expect("escritor de cadena");
        assert_eq!(spoken_text, expected);
    }
    spoken_text.clear();
    // the state of the battery alone does not tell whether the computer is plugged in
    let held = BatteryLevel {
        charging: Charging::Held,
        ..battery
    };
    write_battery(&mut spoken_text, Some(held), English).expect("escritor de cadena");
    assert_eq!(spoken_text, "Battery at 80 percent, not charging");
    spoken_text.clear();
    let partial = BatteryLevel {
        is_partial: true,
        ..battery
    };
    write_battery(&mut spoken_text, Some(partial), Spanish).expect("escritor de cadena");
    assert_eq!(
        spoken_text,
        "Batería al 80 por ciento, cargando. Puede haber otra que no se pudo leer"
    );
    spoken_text.clear();
    write_battery(&mut spoken_text, None, English).expect("escritor de cadena");
    assert_eq!(spoken_text, "No battery");
}

#[test]
fn says_the_load_and_the_memory() {
    let mut spoken_text = String::new();
    let usage = SystemUsage {
        load_hundredths: 42,
        memory_percent: 45,
    };
    write_usage(&mut spoken_text, usage, Spanish).expect("escritor de cadena");
    assert_eq!(
        spoken_text,
        "Carga del procesador 0,42, memoria en uso 45 por ciento"
    );
    spoken_text.clear();
    write_usage(&mut spoken_text, usage, English).expect("escritor de cadena");
    assert_eq!(spoken_text, "Processor load 0.42, memory in use 45 percent");
}
