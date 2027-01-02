use std::path::Path;

use super::{footer_offset, local_offset_in, offset_of};

/// Builds a `TZif` file with its transitions, types and footer.
fn zone(version: u8, transitions: &[(i64, u8)], types: &[(i32, u8)], footer: &str) -> Vec<u8> {
    let header = |bytes: &mut Vec<u8>| {
        bytes.extend_from_slice(b"TZif");
        bytes.push(version);
        bytes.extend_from_slice(&[0; 15]);
        for count in [0, 0, 0, transitions.len(), types.len(), 1] {
            bytes.extend_from_slice(&u32::try_from(count).expect("recuento").to_be_bytes());
        }
    };
    let block = |bytes: &mut Vec<u8>, wide: bool| {
        for (when, _) in transitions {
            if wide {
                bytes.extend_from_slice(&when.to_be_bytes());
            } else {
                bytes.extend_from_slice(&i32::try_from(*when).expect("instante").to_be_bytes());
            }
        }
        bytes.extend(transitions.iter().map(|(_, index)| index));
        for (offset, summer) in types {
            bytes.extend_from_slice(&offset.to_be_bytes());
            bytes.extend_from_slice(&[*summer, 0]);
        }
        bytes.push(0);
    };
    let mut bytes = Vec::new();
    header(&mut bytes);
    block(&mut bytes, false);
    if version != 0 {
        header(&mut bytes);
        block(&mut bytes, true);
        bytes.extend_from_slice(format!("\n{footer}\n").as_bytes());
    }
    bytes
}

#[test]
fn argentina_uses_the_fixed_footer() {
    let bytes = zone(b'2', &[(1_237_000_000, 0)], &[(-2 * 3600, 0)], "<-03>3");
    // the table rules before its last transition, and the footer from then on
    assert_eq!(offset_of(&bytes, 0), Some(-2 * 3600));
    assert_eq!(offset_of(&bytes, 1_797_003_720), Some(-3 * 3600));
}

#[test]
fn the_type_of_the_last_transition_rules() {
    let types = [(3600, 0), (7200, 1)];
    let bytes = zone(
        b'2',
        &[(1_000, 1), (2_000, 0)],
        &types,
        "CET-1CEST,M3.5.0,M10.5.0/3",
    );
    assert_eq!(offset_of(&bytes, 1_500), Some(7200));
    assert_eq!(offset_of(&bytes, 2_500), Some(3600));
    assert_eq!(offset_of(&bytes, 500), Some(3600));
}

#[test]
fn version_one_reads_the_short_block() {
    let bytes = zone(0, &[(5_000, 1)], &[(0, 0), (-5 * 3600, 0)], "");
    assert_eq!(offset_of(&bytes, 6_000), Some(-5 * 3600));
    assert_eq!(offset_of(&bytes, 4_000), Some(0));
}

// A damaged offset would change the date, and the hour would be taken as a good one.
#[test]
fn an_offset_of_more_than_a_day_is_not_a_zone() {
    for version in [0, b'2'] {
        for damaged in [8_640_000, -8_640_000, i32::MIN] {
            assert_eq!(offset_of(&zone(version, &[], &[(damaged, 0)], ""), 0), None);
        }
        let farthest = zone(version, &[], &[(14 * 3600, 0)], "");
        assert_eq!(offset_of(&farthest, 0), Some(14 * 3600));
    }
    let folder = tempfile::tempdir().expect("carpeta");
    let file = folder.path().join("zone");
    std::fs::write(&file, zone(0, &[], &[(8_640_000, 0)], "")).expect("archivo");
    let error = local_offset_in(&file, 0).expect_err("zona dañada");
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    // a footer like that leaves the offset of the last type
    let footer = zone(b'2', &[], &[(3600, 0)], "<-99>99");
    assert_eq!(offset_of(&footer, 0), Some(3600));
}

// The counts of the second header look right, but it is no header of a zone.
#[test]
fn a_damaged_second_header_gives_no_hour() {
    let whole = zone(b'2', &[], &[(3600, 0)], "");
    assert_eq!(offset_of(&whole, 0), Some(3600));
    let second = (1..whole.len()).find(|&place| whole[place..].starts_with(b"TZif"));
    let second = second.expect("segunda cabecera");
    for place in [second, second + 4] {
        let mut damaged = whole.clone();
        damaged[place] = b'X';
        assert_eq!(offset_of(&damaged, 0), None, "{place}");
    }
}

#[test]
fn footers_and_bad_files() {
    assert_eq!(footer_offset(b"UTC0", 0), Some(0));
    assert_eq!(footer_offset(b"<+0530>-5:30", 0), Some(5 * 3600 + 30 * 60));
    // a rule without sense leaves the offset of the last type
    let huge = zone(b'2', &[], &[(3600, 0)], "UTC2147483647");
    assert_eq!(offset_of(&huge, 0), Some(3600));
    assert_eq!(footer_offset(b"UTC-2147483648", 0), None);
    assert_eq!(offset_of(b"nada", 0), None);
    assert_eq!(
        local_offset_in(Path::new("/no/existe/localtime"), 0).expect("sin zona es UTC"),
        0
    );
}

// The rule goes on after the last change that the file has, in both halves of the world.
#[test]
fn a_summer_rule_goes_on_every_year() {
    let madrid = "CET-1CEST,M3.5.0,M10.5.0/3";
    let bytes = zone(b'2', &[(1_000, 0)], &[(3600, 0), (7200, 1)], madrid);
    // the first of January and of July of 2040
    assert_eq!(offset_of(&bytes, 2_208_988_800), Some(3600));
    assert_eq!(offset_of(&bytes, 2_224_713_600), Some(7200));
    // the two changes of 2026, on 29 March and 25 October at one in UTC
    for (rule, change, before, after) in [
        (madrid, 1_774_746_000, 3600, 7200),
        (madrid, 1_792_890_000, 7200, 3600),
        (
            "<-04>4<-03>,M9.1.6/24,M4.1.6/24",
            1_788_667_200,
            -14_400,
            -10_800,
        ),
        (
            "<-02>2<-01>,M3.5.0/-1,M10.5.0/0",
            1_774_746_000,
            -7200,
            -3600,
        ),
        ("AAA0BBB-2,J60/0,300/0", 1_772_323_200, 0, 7200),
        // the summer of 2027 starts on the last day of 2026
        ("ABC0DEF,J1/-2,J180/0", 1_798_754_400, 0, 3600),
    ] {
        assert_eq!(footer_offset(rule.as_bytes(), change - 1), Some(before));
        assert_eq!(
            footer_offset(rule.as_bytes(), change),
            Some(after),
            "{rule}"
        );
    }
    for wrong in [
        "CET-1CEST,M3.5.0",
        "CET-1CEST,M13.5.0,M10.5.0",
        "CET-1,M3.5.0,J0",
    ] {
        assert_eq!(footer_offset(wrong.as_bytes(), 0), None, "{wrong}");
    }
}

#[test]
fn the_installed_cordoba_zone_is_three_hours_west() {
    let cordoba = Path::new("/usr/share/zoneinfo/America/Argentina/Cordoba");
    assert_eq!(
        local_offset_in(cordoba, 1_797_003_720).expect("zona instalada"),
        -3 * 3600
    );
}

// A computer without a zone is in UTC, and one whose zone is lost does not know the time.
#[test]
#[cfg(unix)]
fn a_link_that_leads_nowhere_is_not_utc() {
    let folder = std::env::temp_dir().join(format!("lost-zone-{}", std::process::id()));
    std::fs::create_dir(&folder).expect("a new folder");
    let link = folder.join("localtime");
    assert_eq!(local_offset_in(&link, 0).expect("no zone"), 0);
    std::os::unix::fs::symlink(folder.join("missing"), &link).expect("a link");
    let error = local_offset_in(&link, 0).expect_err("a broken link");
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    std::fs::remove_dir_all(&folder).expect("the folder goes away");
}

// A footer with a part out of range, or with more after it, does not replace the table.
#[test]
fn a_footer_is_taken_whole_or_not_at_all() {
    for footer in [
        "UTC0:90",
        "UTC1:00:00:7",
        "UTC1:00:60",
        "UTC1:+5",
        "3",
        "<>3",
        "Z3",
    ] {
        let bytes = zone(b'2', &[], &[(0, 0)], footer);
        assert_eq!(offset_of(&bytes, 0), Some(0), "{footer}");
    }
    // a date with one more number is not a date, and the last type of the table holds in July
    for (date, expected) in [
        ("M3.5.0", 7_200),
        ("M3.5.0.9", 3_600),
        ("M3.5.-0", 3_600),
        ("M+3.5.0", 3_600),
        ("J+60", 3_600),
        ("+59", 3_600),
    ] {
        let footer = format!("CET-1CEST,{date},M10.5.0/3");
        let bytes = zone(b'2', &[], &[(3_600, 0)], &footer);
        assert_eq!(offset_of(&bytes, 2_224_713_600), Some(expected), "{date}");
    }
}
