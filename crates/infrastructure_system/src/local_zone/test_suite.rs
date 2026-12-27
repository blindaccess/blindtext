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
    let bytes = zone(b'2', &[(1_237_000_000, 0)], &[(-3 * 3600, 0)], "<-03>3");
    assert_eq!(offset_of(&bytes, 1_797_003_720), Some(-3 * 3600));
    assert_eq!(offset_of(&bytes, 0), Some(-3 * 3600));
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

#[test]
fn footers_and_bad_files() {
    assert_eq!(footer_offset(b"UTC0"), Some(0));
    assert_eq!(footer_offset(b"<+0530>-5:30"), Some(5 * 3600 + 30 * 60));
    assert_eq!(footer_offset(b"CET-1CEST,M3.5.0,M10.5.0/3"), None);
    // a rule without sense leaves the offset of the last type
    let huge = zone(b'2', &[], &[(3600, 0)], "UTC2147483647");
    assert_eq!(offset_of(&huge, 0), Some(3600));
    assert_eq!(footer_offset(b"UTC-2147483648"), None);
    assert_eq!(offset_of(b"nada", 0), None);
    assert_eq!(
        local_offset_in(Path::new("/no/existe/localtime"), 0).expect("sin zona es UTC"),
        0
    );
}

#[test]
fn the_installed_cordoba_zone_is_three_hours_west() {
    let cordoba = Path::new("/usr/share/zoneinfo/America/Argentina/Cordoba");
    if !cordoba.exists() {
        return;
    }
    assert_eq!(
        local_offset_in(cordoba, 1_797_003_720).expect("zona instalada"),
        -3 * 3600
    );
}
