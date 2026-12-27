//! civil date and time of an instant, already shifted to the local zone (f20.029).

use crate::{Date, Hour};

const SECONDS_PER_DAY: i64 = 86_400;
/// days between 1 March of year 0 and 1 January 1970.
const EPOCH_SHIFT: i64 = 719_468;
const DAYS_PER_ERA: i64 = 146_097;

/// date, time and day of the week of an instant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CivilInstant {
    pub date: Date,
    pub hour: Hour,
    /// 0 is Monday and 6 is Sunday.
    pub weekday: u8,
}

impl CivilInstant {
    /// Builds the instant from the seconds since 1970 plus the zone offset.
    #[must_use]
    pub fn from_seconds(seconds: i64) -> Option<Self> {
        let days = seconds.div_euclid(SECONDS_PER_DAY);
        let of_day = seconds.rem_euclid(SECONDS_PER_DAY);
        let hour = Hour::new_instance(
            u8::try_from(of_day / 3600).ok()?,
            u8::try_from(of_day % 3600 / 60).ok()?,
            None,
        )?;
        // 1 January 1970 was a Thursday, the fourth day counting from Monday.
        let weekday = u8::try_from((days + 3).rem_euclid(7)).ok()?;
        Some(Self {
            date: date_from_days(days)?,
            hour,
            weekday,
        })
    }
}

/// the Gregorian date of a number of days since 1970, by 400-year eras.
fn date_from_days(days: i64) -> Option<Date> {
    let shifted = days + EPOCH_SHIFT;
    let era = shifted.div_euclid(DAYS_PER_ERA);
    let day_of_era = shifted - era * DAYS_PER_ERA;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    Date::new_instance(
        u8::try_from(day).ok()?,
        u8::try_from(month).ok()?,
        u16::try_from(year).ok()?,
    )
}

#[cfg(test)]
mod test_suite {
    use super::CivilInstant;
    use crate::{Date, Hour};

    fn civil(
        (day, month, year): (u8, u8, u16),
        (hour, minute): (u8, u8),
        weekday: u8,
    ) -> CivilInstant {
        CivilInstant {
            date: Date::new_instance(day, month, year).expect("fecha válida"),
            hour: Hour::new_instance(hour, minute, None).expect("hora válida"),
            weekday,
        }
    }

    #[test]
    fn converts_known_instants() {
        assert_eq!(
            CivilInstant::from_seconds(0),
            Some(civil((1, 1, 1970), (0, 0), 3))
        );
        assert_eq!(
            CivilInstant::from_seconds(1_797_003_720),
            Some(civil((11, 12, 2026), (15, 42), 4))
        );
        assert_eq!(
            CivilInstant::from_seconds(951_868_740),
            Some(civil((29, 2, 2000), (23, 59), 1))
        );
    }

    #[test]
    fn a_negative_offset_goes_back_a_day() {
        assert_eq!(
            CivilInstant::from_seconds(-3 * 3600),
            Some(civil((31, 12, 1969), (21, 0), 2))
        );
    }
}
