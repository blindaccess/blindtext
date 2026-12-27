//! Static names of the ICAO radiotelephony spelling alphabet.

use domain::NamePhonetic;

/// palabras A–Z de ICAO Annex 10, Volume II, Figura 5-1.
///
/// The table does not include Ñ, accented vowels or digits, and does not certify aeronautical use.
/// Primary reference:
/// <https://www.faa.gov/air_traffic/publications/atpubs/aip_html/chap4_section_2.html>.
pub const ALPHABET_PHONETIC_OACI: [NamePhonetic; 26] = [
    NamePhonetic {
        letter: 'A',
        object_name: "Alfa",
    },
    NamePhonetic {
        letter: 'B',
        object_name: "Bravo",
    },
    NamePhonetic {
        letter: 'C',
        object_name: "Charlie",
    },
    NamePhonetic {
        letter: 'D',
        object_name: "Delta",
    },
    NamePhonetic {
        letter: 'E',
        object_name: "Echo",
    },
    NamePhonetic {
        letter: 'F',
        object_name: "Foxtrot",
    },
    NamePhonetic {
        letter: 'G',
        object_name: "Golf",
    },
    NamePhonetic {
        letter: 'H',
        object_name: "Hotel",
    },
    NamePhonetic {
        letter: 'I',
        object_name: "India",
    },
    NamePhonetic {
        letter: 'J',
        object_name: "Juliett",
    },
    NamePhonetic {
        letter: 'K',
        object_name: "Kilo",
    },
    NamePhonetic {
        letter: 'L',
        object_name: "Lima",
    },
    NamePhonetic {
        letter: 'M',
        object_name: "Mike",
    },
    NamePhonetic {
        letter: 'N',
        object_name: "November",
    },
    NamePhonetic {
        letter: 'O',
        object_name: "Oscar",
    },
    NamePhonetic {
        letter: 'P',
        object_name: "Papa",
    },
    NamePhonetic {
        letter: 'Q',
        object_name: "Quebec",
    },
    NamePhonetic {
        letter: 'R',
        object_name: "Romeo",
    },
    NamePhonetic {
        letter: 'S',
        object_name: "Sierra",
    },
    NamePhonetic {
        letter: 'T',
        object_name: "Tango",
    },
    NamePhonetic {
        letter: 'U',
        object_name: "Uniform",
    },
    NamePhonetic {
        letter: 'V',
        object_name: "Victor",
    },
    NamePhonetic {
        letter: 'W',
        object_name: "Whiskey",
    },
    NamePhonetic {
        letter: 'X',
        object_name: "X-ray",
    },
    NamePhonetic {
        letter: 'Y',
        object_name: "Yankee",
    },
    NamePhonetic {
        letter: 'Z',
        object_name: "Zulu",
    },
];

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::ALPHABET_PHONETIC_OACI;
    use domain::AlphabetPhonetic;

    #[test]
    fn oaci_table_is_valid_and_does_not_invent_letters() {
        let alphabet = AlphabetPhonetic::new_item(&ALPHABET_PHONETIC_OACI).unwrap();
        assert_eq!(alphabet.object_name('a'), Some("Alfa"));
        assert_eq!(alphabet.object_name('j'), Some("Juliett"));
        assert_eq!(alphabet.object_name('ñ'), None);
        assert_eq!(alphabet.object_name('á'), None);
        assert_eq!(alphabet.object_name('1'), None);
    }
}
