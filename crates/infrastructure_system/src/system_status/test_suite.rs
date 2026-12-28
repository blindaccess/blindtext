use std::fs;
use std::path::Path;

use domain::{BatteryLevel, Charging, SystemUsage};
use tempfile::TempDir;

use super::{hundredths, read_battery_level_in, read_usage_in};

/// A folder of its own for each test, which goes away with it.
fn scratch() -> TempDir {
    tempfile::tempdir().expect("carpeta temporal")
}

fn supply(root: &Path, name: &str, files: &[(&str, &str)]) {
    let folder = root.join(name);
    fs::create_dir_all(&folder).expect("carpeta de la fuente");
    for (file, content) in files {
        fs::write(folder.join(file), format!("{content}\n")).expect("archivo de la fuente");
    }
}

#[test]
fn reads_the_main_battery_and_skips_devices() {
    let folder = scratch();
    let root = folder.path();
    supply(
        root,
        "mouse",
        &[("type", "Battery"), ("scope", "Device"), ("capacity", "5")],
    );
    supply(root, "AC", &[("type", "Mains"), ("online", "1")]);
    supply(
        root,
        "BAT0",
        &[
            ("type", "Battery"),
            ("capacity", "80"),
            ("status", "Charging"),
        ],
    );
    let level = read_battery_level_in(root).expect("lectura");
    assert_eq!(
        level,
        Some(BatteryLevel {
            percent: 80,
            charging: Charging::Charging,
            is_partial: false
        })
    );
}

// Read a computer whose batteries have these charges, sizes and states.
fn joined(packs: &[(&str, &str, &str)]) -> Option<BatteryLevel> {
    let folder = scratch();
    let root = folder.path();
    for (index, (capacity, energy, status)) in packs.iter().enumerate() {
        let mut files = vec![("type", "Battery"), ("capacity", capacity)];
        files.push(("status", status));
        if !energy.is_empty() {
            files.push(("energy_full", energy));
        }
        supply(root, &format!("BAT{index}"), &files);
    }
    read_battery_level_in(root).expect("lectura")
}

#[test]
fn a_charge_limit_is_not_a_full_battery() {
    let level = |percent, charging| {
        Some(BatteryLevel {
            percent,
            charging,
            is_partial: false,
        })
    };
    assert_eq!(
        joined(&[("80", "", "Not charging")]),
        level(80, Charging::Held)
    );
    assert_eq!(
        joined(&[("64", "", "Unknown")]),
        level(64, Charging::Unknown)
    );
}

#[test]
fn two_batteries_are_told_as_one() {
    let level = |percent, charging| {
        Some(BatteryLevel {
            percent,
            charging,
            is_partial: false,
        })
    };
    assert_eq!(
        joined(&[
            ("100", "20000000", "Full"),
            ("20", "60000000", "Discharging")
        ]),
        level(40, Charging::Discharging)
    );
    assert_eq!(
        joined(&[("100", "", "Full"), ("50", "60000000", "Charging")]),
        level(75, Charging::Charging)
    );
}

// A driver that tells the charge cannot be weighed against one that tells the energy.
#[test]
fn batteries_with_different_units_weigh_the_same() {
    let battery = |capacity, size: (&'static str, &'static str)| {
        vec![
            ("type", "Battery"),
            ("capacity", capacity),
            ("status", "Discharging"),
            size,
        ]
    };
    let full = battery("100", ("energy_full", "40000000"));
    let empty = battery("0", ("charge_full", "4000000"));
    for packs in [[&full, &empty], [&empty, &full]] {
        let folder = scratch();
        let root = folder.path();
        for (index, files) in packs.iter().enumerate() {
            supply(root, &format!("BAT{index}"), files);
        }
        let level = read_battery_level_in(root).expect("lectura");
        assert_eq!(level.map(|level| level.percent), Some(50));
    }
}

// One battery tells both sizes and the other one only its charge, which is what they share.
#[test]
fn batteries_are_added_in_the_unit_that_all_of_them_tell() {
    let folder = scratch();
    let root = folder.path();
    let both = [
        ("type", "Battery"),
        ("capacity", "100"),
        ("energy_full", "1000"),
        ("charge_full", "1000"),
    ];
    supply(root, "BAT0", &both);
    let other = [
        ("type", "Battery"),
        ("capacity", "0"),
        ("charge_full", "3000"),
    ];
    supply(root, "BAT1", &other);
    let level = read_battery_level_in(root).expect("lectura");
    assert_eq!(level.map(|level| level.percent), Some(25));
}

// The charge of one battery is not told as the one of a computer whose other one cannot be read.
#[test]
fn a_battery_that_fails_makes_the_figure_partial() {
    let folder = scratch();
    let root = folder.path();
    let full = [("type", "Battery"), ("capacity", "100"), ("status", "Full")];
    supply(root, "BAT0", &full);
    supply(
        root,
        "BAT1",
        &[("type", "Battery"), ("status", "Discharging")],
    );
    let level = read_battery_level_in(root).expect("la primera");
    let expected = BatteryLevel {
        percent: 100,
        charging: Charging::Unknown,
        is_partial: true,
    };
    assert_eq!(level, Some(expected));
    let absent = [("present", "0"), ("capacity", "0")];
    supply(root, "BAT1", &absent);
    let level = read_battery_level_in(root).expect("la que queda");
    let charging = Charging::Full;
    assert_eq!(
        level,
        Some(BatteryLevel {
            percent: 100,
            charging,
            is_partial: false
        })
    );
}

#[test]
fn a_computer_is_full_when_all_its_batteries_are() {
    let level = |percent, charging| {
        Some(BatteryLevel {
            percent,
            charging,
            is_partial: false,
        })
    };
    assert_eq!(
        joined(&[("100", "", "Full"), ("0", "", "Unknown")]),
        level(50, Charging::Unknown)
    );
    assert_eq!(
        joined(&[("100", "", "Full"), ("100", "", "Full")]),
        level(100, Charging::Full)
    );
}

#[test]
fn without_battery_says_none() {
    let folder = scratch();
    let root = folder.path();
    supply(root, "AC", &[("type", "Mains"), ("online", "1")]);
    assert_eq!(read_battery_level_in(root).expect("lectura"), None);
    let missing = root.join("missing");
    assert_eq!(read_battery_level_in(&missing).expect("sin carpeta"), None);
    // a supply that cannot tell what it is may be the battery
    let unreadable = scratch();
    supply(unreadable.path(), "BAT0", &[("capacity", "50")]);
    std::fs::create_dir(unreadable.path().join("BAT0/type")).expect("una carpeta");
    assert!(read_battery_level_in(unreadable.path()).is_err());
    // a battery that does not tell its charge is there all the same
    supply(root, "BAT0", &[("type", "Battery"), ("capacity", "many")]);
    assert!(read_battery_level_in(root).is_err());
    supply(root, "BAT1", &[("type", "Battery"), ("capacity", "50")]);
    let level = read_battery_level_in(root).expect("la otra");
    assert!(level.is_some_and(|level| level.percent == 50 && level.is_partial));
}

#[test]
fn reads_load_and_memory() {
    let folder = scratch();
    let root = folder.path();
    fs::write(root.join("loadavg"), "1.5 0.80 0.70 2/300 4000\n").expect("loadavg");
    fs::write(
        root.join("meminfo"),
        "MemTotal:       16000000 kB\nMemFree:  1000 kB\nMemAvailable:    8800000 kB\n",
    )
    .expect("meminfo");
    assert_eq!(
        read_usage_in(root).expect("lectura"),
        SystemUsage {
            load_hundredths: 150,
            memory_percent: 45
        }
    );
}

#[test]
fn hundredths_of_a_load() {
    assert_eq!(hundredths("0.42"), Some(42));
    assert_eq!(hundredths("12.3"), Some(1230));
    assert_eq!(hundredths("2"), Some(200));
    for wrong in ["x", "1.23x", "1.x", "1.2.3", "1.+3"] {
        assert_eq!(hundredths(wrong), None, "{wrong}");
    }
}

// A computer with more memory available than it has gives an error, and not a nought.
#[test]
fn memory_that_does_not_add_up_is_refused() {
    let folder = scratch();
    let root = folder.path();
    fs::write(root.join("loadavg"), "1.00 0 0\n").expect("loadavg");
    for (available, is_right) in [(100, true), (101, false)] {
        let memory = format!("MemTotal: 100 kB\nMemAvailable: {available} kB\n");
        fs::write(root.join("meminfo"), memory).expect("meminfo");
        assert_eq!(read_usage_in(root).is_ok(), is_right, "{available}");
    }
}

// Figures too large to count are refused or counted right, without overflowing.
#[test]
fn huge_figures_do_not_overflow() {
    let folder = scratch();
    let root = folder.path();
    let memory = format!("MemTotal: {} kB\nMemAvailable: 0 kB\n", u64::MAX);
    fs::write(root.join("meminfo"), memory).expect("meminfo");
    fs::write(root.join("loadavg"), "1.00 0 0\n").expect("loadavg");
    assert_eq!(read_usage_in(root).expect("lectura").memory_percent, 100);
    fs::write(root.join("loadavg"), "42949673.00 0 0\n").expect("loadavg");
    assert!(read_usage_in(root).is_err());
}
