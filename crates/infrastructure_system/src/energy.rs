//! Reading outside the audio callback of the system's power source.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

use domain::SourceEnergy;

const MAXIMUM_DATA: usize = 128;

/// Inspects the Linux power source; call it outside audio callbacks.
/// # Errors
/// Propagates input/output errors and malformed or excessive sysfs data.
pub fn read_source_energy() -> io::Result<SourceEnergy> {
    read_source_energy_in(Path::new("/sys/class/power_supply"))
}

/// Variant with an injectable path for tests and other sysfs mounts.
/// # Errors
/// Propagates read errors except absence, and rejects invalid data.
pub fn read_source_energy_in(file_path: &Path) -> io::Result<SourceEnergy> {
    let entries = match fs::read_dir(file_path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(SourceEnergy::Unrecognized);
        }
        Err(error) => return Err(error),
    };
    let mut found = SourceEnergy::Unrecognized;
    for entry in entries {
        found = strongest(found, read_supply(&entry?.path())?);
    }
    Ok(found)
}

/// An external source counts more than a battery, and a battery more than nothing.
const fn strongest(one: SourceEnergy, other: SourceEnergy) -> SourceEnergy {
    match (one, other) {
        (SourceEnergy::External, _) | (_, SourceEnergy::External) => SourceEnergy::External,
        (SourceEnergy::Battery, _) | (_, SourceEnergy::Battery) => SourceEnergy::Battery,
        _ => SourceEnergy::Unrecognized,
    }
}

/// Reads what one supply gives to the system now; unrecognized if it gives nothing.
fn read_supply(directory: &Path) -> io::Result<SourceEnergy> {
    // Batteries built into peripherals (mouse, headphones) do not power the system. Reading
    // scope first keeps their broken attributes from hiding the main battery.
    if read_data(&directory.join("scope"))?.as_deref() == Some("Device") {
        return Ok(SourceEnergy::Unrecognized);
    }
    read_source(directory)
}

/// Reads the kind of a supply of the system and whether it works.
fn read_source(directory: &Path) -> io::Result<SourceEnergy> {
    let source = match read_data(&directory.join("type"))?.as_deref() {
        Some("Battery") if read_battery(directory)? => SourceEnergy::Battery,
        Some(supply) if is_source_external(supply) && is_online(directory)? => {
            SourceEnergy::External
        }
        _ => SourceEnergy::Unrecognized,
    };
    Ok(source)
}

/// Whether an external source is plugged in; without the attribute it is not.
fn is_online(directory: &Path) -> io::Result<bool> {
    match read_data(&directory.join("online"))?.as_deref() {
        Some("1") => Ok(true),
        Some("0") | None => Ok(false),
        Some(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "energia.online_invalido",
        )),
    }
}

fn is_source_external(value_type: &str) -> bool {
    matches!(
        value_type,
        "Mains"
            | "USB"
            | "USB_DCP"
            | "USB_CDP"
            | "USB_ACA"
            | "USB_C"
            | "USB_PD"
            | "USB_PD_DRP"
            | "BrickID"
            | "Wireless"
    )
}

fn read_battery(directory: &Path) -> io::Result<bool> {
    let is_present = read_data(&directory.join("present"))?;
    let Some(is_present) = is_present else {
        return Ok(false);
    };
    let is_present = is_present
        .parse::<u64>()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "energia.present_invalido"))?;
    if is_present == 0 {
        return Ok(false);
    }
    match read_data(&directory.join("status"))?.as_deref() {
        Some("Discharging") => Ok(true),
        Some("Charging" | "Full" | "Not charging" | "Unknown") | None => Ok(false),
        Some(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "energia.status_invalido",
        )),
    }
}

fn read_data(file_path: &Path) -> io::Result<Option<String>> {
    let file_item = match File::open(file_path) {
        Ok(file_item) => file_item,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::with_capacity(MAXIMUM_DATA + 1);
    file_item
        .take((MAXIMUM_DATA + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAXIMUM_DATA {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "energia.dato_excedido",
        ));
    }
    let spoken_text = std::str::from_utf8(&bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "energia.codificacion_invalida"))?;
    let input_value = spoken_text.trim();
    if input_value.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "energia.dato_vacio",
        ));
    }
    Ok(Some(input_value.to_owned()))
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]
    use super::{SourceEnergy, read_source_energy_in};
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    struct TreeTemporary(PathBuf);

    impl TreeTemporary {
        fn new() -> Self {
            let file_path = std::env::temp_dir().join(format!(
                "blindtext-energia-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&file_path).unwrap();
            Self(file_path)
        }

        fn supply(&self, object_name: &str, value_type: &str, input_values: &[(&str, &str)]) {
            let directory = self.0.join(object_name);
            fs::create_dir(&directory).unwrap();
            fs::write(directory.join("type"), value_type).unwrap();
            for (keycode, input_value) in input_values {
                fs::write(directory.join(keycode), input_value).unwrap();
            }
        }

        fn file_path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TreeTemporary {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn recognizes_online_external_power() {
        let tree = TreeTemporary::new();
        tree.supply("ac", "Mains", &[("online", "1\n")]);
        assert_eq!(
            read_source_energy_in(tree.file_path()).unwrap(),
            SourceEnergy::External
        );
    }

    #[test]
    fn device_battery_is_not_classified_as_system_battery() {
        let tree = TreeTemporary::new();
        tree.supply(
            "bateria_periferico",
            "Battery",
            &[
                ("scope", "Device"),
                ("present", "1"),
                ("status", "Discharging"),
            ],
        );
        assert_eq!(
            read_source_energy_in(tree.file_path()).unwrap(),
            SourceEnergy::Unrecognized
        );
    }

    #[test]
    fn peripheral_metadata_error_does_not_hide_real_battery() {
        let tree = TreeTemporary::new();
        tree.supply(
            "bateria",
            "Battery",
            &[
                ("scope", "System"),
                ("present", "1"),
                ("status", "Discharging"),
            ],
        );
        let peripheral = tree.file_path().join("usb");
        fs::create_dir(&peripheral).unwrap();
        fs::write(peripheral.join("scope"), "Device").unwrap();
        fs::write(peripheral.join("type"), "USB").unwrap();
        // A directory in place of online simulates metadata that fails to read (EISDIR).
        fs::create_dir(peripheral.join("online")).unwrap();

        assert_eq!(
            read_source_energy_in(tree.file_path()).unwrap(),
            SourceEnergy::Battery
        );
    }

    #[test]
    fn system_power_source_errors_propagate_without_false_online_status() {
        let tree = TreeTemporary::new();
        let operating_system = tree.file_path().join("usb");
        fs::create_dir(&operating_system).unwrap();
        fs::write(operating_system.join("scope"), "System").unwrap();
        fs::write(operating_system.join("type"), "USB").unwrap();
        fs::create_dir(operating_system.join("online")).unwrap();

        let error = read_source_energy_in(tree.file_path()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::IsADirectory);
    }

    #[test]
    fn recognizes_battery_only_when_present_and_discharging() {
        let tree = TreeTemporary::new();
        tree.supply(
            "bat",
            "Battery",
            &[("present", "1\n"), ("status", "Discharging\n")],
        );
        assert_eq!(
            read_source_energy_in(tree.file_path()).unwrap(),
            SourceEnergy::Battery
        );
    }

    #[test]
    fn returns_unknown_for_missing_empty_or_offline_only_path() {
        let tree = TreeTemporary::new();
        assert_eq!(
            read_source_energy_in(&tree.file_path().join("no-existe")).unwrap(),
            SourceEnergy::Unrecognized
        );
        assert_eq!(
            read_source_energy_in(tree.file_path()).unwrap(),
            SourceEnergy::Unrecognized
        );
        tree.supply("usb", "USB", &[("online", "0")]);
        tree.supply("bat", "Battery", &[("present", "1"), ("status", "Unknown")]);
        assert_eq!(
            read_source_energy_in(tree.file_path()).unwrap(),
            SourceEnergy::Unrecognized
        );
    }

    #[test]
    fn external_power_takes_precedence_over_discharging_battery() {
        let tree = TreeTemporary::new();
        tree.supply(
            "bat",
            "Battery",
            &[("present", "1"), ("status", "Discharging")],
        );
        tree.supply("mains", "Mains", &[("online", "1")]);
        assert_eq!(
            read_source_energy_in(tree.file_path()).unwrap(),
            SourceEnergy::External
        );
    }

    #[test]
    fn unknown_type_or_online_ups_is_not_misreported_as_external_power() {
        for value_type in ["Unknown", "UPS", "no-soportado"] {
            let tree = TreeTemporary::new();
            tree.supply("fuente", value_type, &[("online", "1")]);
            assert_eq!(
                read_source_energy_in(tree.file_path()).unwrap(),
                SourceEnergy::Unrecognized
            );
        }
        let tree = TreeTemporary::new();
        tree.supply("usb", "USB_PD", &[("online", "1")]);
        assert_eq!(
            read_source_energy_in(tree.file_path()).unwrap(),
            SourceEnergy::External
        );
    }

    #[test]
    fn read_limit_and_malformed_value_return_invalid_data() {
        let tree = TreeTemporary::new();
        tree.supply("usb", "USB", &[("online", "1".repeat(129).as_str())]);
        let error = read_source_energy_in(tree.file_path()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);

        fs::remove_dir_all(tree.file_path()).unwrap();
        let tree = TreeTemporary::new();
        tree.supply("usb", "USB", &[("online", "2")]);
        let error = read_source_energy_in(tree.file_path()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }
}
