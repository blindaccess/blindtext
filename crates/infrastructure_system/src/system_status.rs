//! The battery charge from sysfs and the system usage from procfs, on request (f20.029).

use std::fs;
use std::io;
use std::path::Path;

use domain::{BatteryLevel, Charging, SystemUsage};

/// The batteries of the computer as one; `None` if it has none.
/// # Errors
/// Propagates read errors except the folder's absence.
pub fn read_battery_level() -> io::Result<Option<BatteryLevel>> {
    read_battery_level_in(Path::new("/sys/class/power_supply"))
}

/// Variant with an injectable path for tests.
/// # Errors
/// Propagates read errors except the folder's absence.
pub fn read_battery_level_in(file_path: &Path) -> io::Result<Option<BatteryLevel>> {
    let entries = match fs::read_dir(file_path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut packs = Vec::new();
    let mut failure = None;
    for entry in entries {
        match read_pack(&entry?.path()) {
            Ok(pack) => packs.extend(pack),
            Err(error) => failure = Some(error),
        }
    }
    match (join_packs(&packs), failure) {
        // A battery that tells nothing is not the same as none.
        (None, Some(error)) => Err(error),
        (Some(level), Some(_)) => Ok(Some(without_the_other(level))),
        (level, None) => Ok(level),
    }
}

// Mark the figure of some batteries when there may be another one. Nobody knows whether it is full too.
fn without_the_other(level: BatteryLevel) -> BatteryLevel {
    let charging = match level.charging {
        Charging::Full => Charging::Unknown,
        other => other,
    };
    BatteryLevel {
        charging,
        is_partial: true,
        ..level
    }
}

/// One battery of the computer. A driver tells its full energy, its full charge or both, and one
/// cannot be compared with the other.
struct Pack {
    percent: u8,
    energy: Option<u64>,
    charge: Option<u64>,
    charging: Charging,
}

// Read one power supply, unless it is not a battery that feeds the computer.
fn read_pack(directory: &Path) -> io::Result<Option<Pack>> {
    let field = |name: &str| read_line(&directory.join(name));
    if field("scope").as_deref() == Some("Device") {
        return Ok(None);
    }
    // Every supply tells its type, so one that does not may be the battery.
    if field("type").ok_or(io::ErrorKind::InvalidData)? != "Battery" {
        return Ok(None);
    }
    // The bay of a battery that was taken out may keep its last data.
    if field("present").as_deref() == Some("0") {
        return Ok(None);
    }
    let capacity = field("capacity").and_then(|text| text.parse().ok());
    let percent = capacity
        .filter(|percent| *percent <= 100)
        .ok_or(io::ErrorKind::InvalidData)?;
    let amount = |name| field(name)?.parse().ok().filter(|amount| *amount > 0);
    let charging = match field("status").as_deref() {
        Some("Charging") => Charging::Charging,
        Some("Discharging") => Charging::Discharging,
        Some("Full") => Charging::Full,
        Some("Not charging") => Charging::Held,
        _ => Charging::Unknown,
    };
    Ok(Some(Pack {
        percent,
        energy: amount("energy_full"),
        charge: amount("charge_full"),
        charging,
    }))
}

// Give the sizes of the batteries if all of them use the same unit, or else the same one for all.
fn weights(packs: &[Pack]) -> Vec<u128> {
    let energy = |pack: &Pack| pack.energy.map(u128::from);
    let charge = |pack: &Pack| pack.charge.map(u128::from);
    let sizes: Option<Vec<_>> = packs.iter().map(energy).collect();
    sizes
        .or_else(|| packs.iter().map(charge).collect())
        .unwrap_or_else(|| vec![1; packs.len()])
}

// Add up the batteries by their size; the state is the one that matters most to the user.
fn join_packs(packs: &[Pack]) -> Option<BatteryLevel> {
    let weights = weights(packs);
    let total: u128 = weights.iter().sum();
    let charge: u128 = packs
        .iter()
        .zip(&weights)
        .map(|(pack, weight)| weight * u128::from(pack.percent))
        .sum();
    let percent = u8::try_from((charge + total / 2).checked_div(total)?).ok()?;
    // The computer is only full when all of its batteries are.
    let charging = if packs.iter().all(|pack| pack.charging == Charging::Full) {
        Charging::Full
    } else {
        [Charging::Charging, Charging::Discharging, Charging::Held]
            .into_iter()
            .find(|state| packs.iter().any(|pack| pack.charging == *state))
            .unwrap_or(Charging::Unknown)
    };
    Some(BatteryLevel {
        percent,
        charging,
        is_partial: false,
    })
}

/// The last minute's load and the memory in use.
/// # Errors
/// Propagates read errors and rejects data that cannot be understood.
pub fn read_usage() -> io::Result<SystemUsage> {
    read_usage_in(Path::new("/proc"))
}

/// Variant with the procfs root injectable for tests.
/// # Errors
/// Propagates read errors and rejects data that cannot be understood.
pub fn read_usage_in(proc_root: &Path) -> io::Result<SystemUsage> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "uso.invalido");
    let load = fs::read_to_string(proc_root.join("loadavg"))?;
    let load_hundredths = load
        .split_whitespace()
        .next()
        .and_then(hundredths)
        .ok_or_else(invalid)?;
    let memory = fs::read_to_string(proc_root.join("meminfo"))?;
    let total = kilobytes(&memory, "MemTotal:").filter(|total| *total > 0);
    let available = kilobytes(&memory, "MemAvailable:");
    let (Some(total), Some(available)) = (total, available) else {
        return Err(invalid());
    };
    // more memory available than there is tells that the figures are wrong
    let used = total.checked_sub(available).ok_or_else(invalid)?;
    let used = u128::from(used) * 100 / u128::from(total);
    Ok(SystemUsage {
        load_hundredths,
        memory_percent: u8::try_from(used.min(100)).map_err(|_| invalid())?,
    })
}

/// A figure such as `0.42` in hundredths.
fn hundredths(number: &str) -> Option<u32> {
    let (whole, fraction) = number.split_once('.').unwrap_or((number, "0"));
    if !fraction.bytes().all(|digit| digit.is_ascii_digit()) {
        return None;
    }
    let fraction: String = fraction.chars().chain("00".chars()).take(2).collect();
    whole
        .parse::<u32>()
        .ok()?
        .checked_mul(100)?
        .checked_add(fraction.parse().ok()?)
}

/// The value in kB of a `meminfo` field.
fn kilobytes(memory: &str, field: &str) -> Option<u64> {
    memory
        .lines()
        .find_map(|line| line.strip_prefix(field))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// The first line of a small sysfs file, without spaces.
fn read_line(file_path: &Path) -> Option<String> {
    let text = fs::read_to_string(file_path).ok()?;
    Some(text.lines().next()?.trim().to_owned())
}

#[cfg(test)]
#[path = "system_status/test_suite.rs"]
mod test_suite;
