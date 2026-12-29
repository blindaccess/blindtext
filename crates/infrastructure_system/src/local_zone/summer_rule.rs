//! The yearly rule of a zone with summer time, such as `CET-1CEST,M3.5.0,M10.5.0/3`.

use super::{after_name, posix_seconds};

const DAY: i64 = 86_400;
const HOUR: i32 = 3_600;
const MONTHS: [i64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

/// The offset that the rule gives at an instant.
pub(super) fn offset_at(rule: &str, now: i64) -> Option<i32> {
    let (names, changes) = rule.split_once(',')?;
    let (standard, summer) = offsets(names)?;
    let year = year_of(now.checked_add(i64::from(standard))?.div_euclid(DAY))?;
    // The change of a year may fall in the last hours of the one before, or in the first of the next.
    let mut last: Option<(i64, i32)> = None;
    for year in year - 1..=year + 1 {
        let changes = changes_in(changes, year, (standard, summer))?;
        for change in changes.into_iter().filter(|(when, _)| *when <= now) {
            last = last.filter(|(when, _)| *when > change.0).or(Some(change));
        }
    }
    last.map(|(_, offset)| offset)
}

// The two changes of a year, with the offset that each one starts.
fn changes_in(changes: &str, year: i64, (standard, summer): (i32, i32)) -> Option<[(i64, i32); 2]> {
    let (start, end) = changes.split_once(',')?;
    // each change is told in the time that ends with it
    let start = change_in(start, year)? - i64::from(standard);
    let end = change_in(end, year)? - i64::from(summer);
    Some([(start, summer), (end, standard)])
}

// The offsets of the two times. Without its own, summer is one hour ahead.
fn offsets(names: &str) -> Option<(i32, i32)> {
    let rest = after_name(names)?;
    let length =
        rest.find(|character: char| character.is_ascii_alphabetic() || character == '<')?;
    let standard = -posix_seconds(&rest[..length])?;
    let own = after_name(&rest[length..])?;
    let summer = if own.is_empty() {
        standard + HOUR
    } else {
        -posix_seconds(own)?
    };
    Some((standard, summer))
}

// The local second of a change in a year.
fn change_in(rule: &str, year: i64) -> Option<i64> {
    let (day, time) = match rule.split_once('/') {
        Some((day, time)) => (day, posix_seconds(time)?),
        None => (rule, 2 * HOUR),
    };
    let day = if let Some(date) = day.strip_prefix('M') {
        weekday_in(date, year)?
    } else if let Some(number) = day.strip_prefix('J') {
        // the last day of February has no number of its own
        let number = unsigned(number).filter(|day| (1..=365).contains(day))?;
        days_before(year) + number - 1 + i64::from(is_leap(year) && number >= 60)
    } else {
        days_before(year) + unsigned(day).filter(|day| (0..=365).contains(day))?
    };
    Some(day * DAY + i64::from(time))
}

// A part of a date is made of digits only, without a sign.
fn unsigned(part: &str) -> Option<i64> {
    let digits = part.bytes().all(|byte| byte.is_ascii_digit());
    part.parse().ok().filter(|_| digits)
}

// The day of a rule `month.week.weekday`, where the fifth week is the last one.
fn weekday_in(date: &str, year: i64) -> Option<i64> {
    let mut numbers = date.split('.').map(unsigned);
    let mut next = |least, most| {
        let number = numbers.next()??;
        (least..=most).contains(&number).then_some(number)
    };
    let (month, week, weekday) = (next(1, 12)?, next(1, 5)?, next(0, 6)?);
    if numbers.next().is_some() {
        return None;
    }
    let month = usize::try_from(month).ok()?;
    let leap = i64::from(is_leap(year));
    let length = MONTHS[month - 1] + if month == 2 { leap } else { 0 };
    let before: i64 = MONTHS[..month - 1].iter().sum();
    let first = days_before(year) + before + if month > 2 { leap } else { 0 };
    // the first day of 1970 was a Thursday
    let mut day = (weekday - first - 4).rem_euclid(7) + (week - 1) * 7;
    if day >= length {
        day -= 7;
    }
    Some(first + day)
}

const fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

// The days from 1970 to the first one of a year.
const fn days_before(year: i64) -> i64 {
    let past = year - 1;
    365 * (year - 1970) + (past / 4 - past / 100 + past / 400) - 477
}

// The year of a day counted from 1970. The rules do not go to other centuries before.
fn year_of(day: i64) -> Option<i64> {
    let close = 1970 + day / 366;
    (close..close.checked_add(400)?)
        .find(|&year| day < days_before(year + 1))
        .filter(|_| (0..=3_000_000).contains(&day))
}
