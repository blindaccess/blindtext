//! validated types and exact parser for dates and times, without allocating memory.

/// Gregorian date in the year range 1 to 9999.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Date {
    day: u8,
    month: u8,
    year: u16,
}

impl Date {
    /// builds a valid date with day, month and year.
    #[must_use]
    pub const fn new_instance(day: u8, month: u8, year: u16) -> Option<Self> {
        if year == 0 || year > 9999 {
            return None;
        }
        let Some(greatest) = days_of_month(month, year) else {
            return None;
        };
        if day == 0 || day > greatest {
            return None;
        }
        Some(Self { day, month, year })
    }

    /// parses `dd/mm/aaaa` or `aaaa-mm-dd` without accepting prefixes or suffixes.
    #[must_use]
    pub fn parse_input(spoken_text: &str) -> Option<Self> {
        let bytes = spoken_text.as_bytes();
        if bytes.len() != 10 {
            return None;
        }

        match (bytes[2], bytes[5], bytes[4], bytes[7]) {
            (b'/', b'/', _, _) => {
                let day = two_digits(bytes, 0)?;
                let month = two_digits(bytes, 3)?;
                let year = four_digits(bytes, 6)?;
                Self::new_instance(day, month, year)
            }
            (_, _, b'-', b'-') => {
                let year = four_digits(bytes, 0)?;
                let month = two_digits(bytes, 5)?;
                let day = two_digits(bytes, 8)?;
                Self::new_instance(day, month, year)
            }
            _ => None,
        }
    }

    /// returns the day of the month.
    #[must_use]
    pub const fn day(self) -> u8 {
        self.day
    }

    /// returns the month of the year.
    #[must_use]
    pub const fn month(self) -> u8 {
        self.month
    }

    /// returns the Gregorian year.
    #[must_use]
    pub const fn year(self) -> u16 {
        self.year
    }
}

/// 24-hour clock time; seconds keep whether they came in the input.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Hour {
    component_schedule: u8,
    minute: u8,
    second_item: Option<u8>,
}

impl Hour {
    /// builds a valid time; `None` represents minute precision.
    #[must_use]
    pub const fn new_instance(hour: u8, minute: u8, second_item: Option<u8>) -> Option<Self> {
        if hour > 23 || minute > 59 {
            return None;
        }
        if let Some(second_item) = second_item
            && second_item > 59
        {
            return None;
        }
        Some(Self {
            component_schedule: hour,
            minute,
            second_item,
        })
    }

    /// analiza exactamente `hh:mm` o `hh:mm:ss`.
    #[must_use]
    pub fn parse_input(spoken_text: &str) -> Option<Self> {
        let bytes = spoken_text.as_bytes();
        let (hour, minute, second_item) = match bytes.len() {
            5 if bytes[2] == b':' => (two_digits(bytes, 0)?, two_digits(bytes, 3)?, None),
            8 if bytes[2] == b':' && bytes[5] == b':' => (
                two_digits(bytes, 0)?,
                two_digits(bytes, 3)?,
                Some(two_digits(bytes, 6)?),
            ),
            _ => return None,
        };
        Self::new_instance(hour, minute, second_item)
    }

    /// returns the hour, from 0 to 23.
    #[must_use]
    pub const fn hour(self) -> u8 {
        self.component_schedule
    }

    /// returns the minutes, from 0 to 59.
    #[must_use]
    pub const fn minute(self) -> u8 {
        self.minute
    }

    /// returns the seconds, from 0 to 59, or `None` if the input had only minutes.
    #[must_use]
    pub const fn second_item(self) -> Option<u8> {
        self.second_item
    }
}

const fn days_of_month(month: u8, year: u16) -> Option<u8> {
    Some(match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => return None,
    })
}

const fn is_leap_year(year: u16) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

fn two_digits(bytes: &[u8], startup_state: usize) -> Option<u8> {
    let ten = numeral(bytes, startup_state)?;
    let unit = numeral(bytes, startup_state + 1)?;
    Some(ten * 10 + unit)
}

fn four_digits(bytes: &[u8], startup_state: usize) -> Option<u16> {
    let thousands = numeral(bytes, startup_state)?;
    let hundreds = numeral(bytes, startup_state + 1)?;
    let tens = numeral(bytes, startup_state + 2)?;
    let units = numeral(bytes, startup_state + 3)?;
    Some(
        u16::from(thousands) * 1000
            + u16::from(hundreds) * 100
            + u16::from(tens) * 10
            + u16::from(units),
    )
}

fn numeral(bytes: &[u8], item_index: usize) -> Option<u8> {
    let byte = *bytes.get(item_index)?;
    if byte.is_ascii_digit() {
        Some(byte - b'0')
    } else {
        None
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod test_suite {
    use super::{Date, Hour};

    #[test]
    fn parses_spanish_and_iso_date_formats() {
        let spanish_form = Date::parse_input("29/02/2024").expect("fecha española válida");
        assert_eq!(
            (
                spanish_form.day(),
                spanish_form.month(),
                spanish_form.year()
            ),
            (29, 2, 2024)
        );

        let iso = Date::parse_input("2026-11-02").expect("fecha iso válida");
        assert_eq!((iso.day(), iso.month(), iso.year()), (2, 11, 2026));
    }

    #[test]
    fn applies_gregorian_leap_year_rule() {
        assert!(Date::parse_input("29/02/1900").is_none());
        assert!(Date::parse_input("29/02/2000").is_some());
        assert!(Date::parse_input("2024-02-29").is_some());
        assert!(Date::parse_input("2023-02-29").is_none());
    }

    #[test]
    fn validates_days_per_month_and_year_boundaries() {
        assert!(Date::new_instance(31, 1, 2025).is_some());
        assert!(Date::new_instance(32, 1, 2025).is_none());
        assert!(Date::new_instance(30, 4, 2025).is_some());
        assert!(Date::new_instance(31, 4, 2025).is_none());
        assert!(Date::new_instance(1, 1, 1).is_some());
        assert!(Date::new_instance(31, 12, 9999).is_some());
        assert!(Date::new_instance(1, 1, 0).is_none());
        assert!(Date::new_instance(1, 1, 10000).is_none());

        for month in 1_u8..=12 {
            let days = match month {
                1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                4 | 6 | 9 | 11 => 30,
                2 => 28,
                _ => unreachable!(),
            };
            assert!(Date::new_instance(days, month, 2025).is_some());
            assert!(Date::new_instance(days + 1, month, 2025).is_none());
        }
    }

    #[test]
    fn rejects_ambiguous_incomplete_or_suffixed_formats() {
        for input_entry in [
            "01-02-2024",
            "2024/02/01",
            "1/02/2024",
            "01/2/2024",
            "2024-2-01",
            "2024-02-1",
            "01/02/2024x",
            "01/02/2024 ",
            " 01/02/2024",
            "-001-01-01",
            "99999-01-01",
            "01/02/10000",
            "2024-02-29x",
            "0000-01-01",
            "01/13/2024",
            "00/01/2024",
            "31/11/2024",
            "０１/０２/２０２４",
        ] {
            assert!(Date::parse_input(input_entry).is_none(), "{input_entry:?}");
        }
    }

    #[test]
    fn parses_spanish_time_with_or_without_seconds() {
        let minutes = Hour::parse_input("09:07").expect("hora válida");
        assert_eq!(
            (minutes.hour(), minutes.minute(), minutes.second_item()),
            (9, 7, None)
        );

        let seconds = Hour::parse_input("23:59:58").expect("hora con segundos válida");
        assert_eq!(
            (seconds.hour(), seconds.minute(), seconds.second_item()),
            (23, 59, Some(58))
        );
        assert_eq!(
            Hour::parse_input("00:00:00").and_then(Hour::second_item),
            Some(0)
        );
    }

    #[test]
    fn validates_hour_minute_and_second_limits() {
        assert!(Hour::new_instance(0, 0, Some(0)).is_some());
        assert!(Hour::new_instance(23, 59, Some(59)).is_some());
        assert!(Hour::new_instance(24, 0, None).is_none());
        assert!(Hour::new_instance(0, 60, None).is_none());
        assert!(Hour::new_instance(0, 0, Some(60)).is_none());
        assert!(Hour::new_instance(0, 0, None).is_some());
    }

    #[test]
    fn rejects_invalid_inexact_times_and_leap_seconds() {
        for input_entry in [
            "9:07", "09:7", "09:07:5", "09:07:60", "24:00", "23:60", "09:07x", "09:07 ", " 09:07",
            "09.07",
        ] {
            assert!(Hour::parse_input(input_entry).is_none(), "{input_entry:?}");
        }
    }
}
