//! One instant in UTC, to the second, with its RFC 3339 text. It reads no clock: a host gives the
//! time of a call, and a tool takes it as a value.
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use specta::Type;

/// An instant in UTC, in whole seconds since the start of 1970, from the year 0 to 9999 of the
/// proleptic Gregorian calendar. An instant before 1970 is a negative count.
///
/// Its text is RFC 3339 in one form, UTC to the second: `2026-11-18T09:30:00Z`. Another form of
/// RFC 3339, such as an offset or a fraction, is not read. It orders by time.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Type)]
#[specta(type = String)]
pub struct Timestamp(i64);

/// Seconds in a day.
const DAY: i64 = 86_400;
/// The first and the last day that a timestamp holds, counted from 1970-01-01: 0000-01-01 and
/// 9999-12-31.
const DAYS: std::ops::RangeInclusive<i64> = -719_528..=2_932_896;

impl Timestamp {
    /// Adds the portable lexical rule; native parsing also checks the actual calendar date.
    pub fn refine(contract: crate::ContractBuilder) -> crate::ContractBuilder {
        contract.refine::<Self>(&[crate::Refinement {
            path: &[],
            rules: &[crate::Rule::Pattern(
                r"^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z(?![\s\S])",
            )],
        }])
    }

    /// The instant `seconds` after the start of 1970, when it lies from the year 0 to 9999.
    #[must_use]
    pub fn from_unix_seconds(seconds: i64) -> Option<Self> {
        DAYS.contains(&seconds.div_euclid(DAY))
            .then_some(Self(seconds))
    }

    /// Seconds since the start of 1970; negative before it.
    #[must_use]
    pub const fn unix_seconds(self) -> i64 {
        self.0
    }

    /// The instant `seconds` later, or `None` outside the years 0 to 9999.
    #[must_use]
    pub fn plus_seconds(self, seconds: i64) -> Option<Self> {
        self.0
            .checked_add(seconds)
            .and_then(Self::from_unix_seconds)
    }

    /// Seconds from `self` until `later`; negative when `later` is earlier.
    #[must_use]
    pub const fn seconds_until(self, later: Self) -> i64 {
        later.0 - self.0
    }

    /// Reads the one form `YYYY-MM-DDTHH:MM:SSZ`, of a real date and time. A text is read only
    /// when the instant that its numbers give is written back as the same text, so a day that its
    /// month lacks, an hour of 24, a sign or a wrong separator is refused.
    pub fn parse(text: &str) -> Result<Self, String> {
        let number = |from: usize, to: usize| {
            text.get(from..to)
                .and_then(|digits| digits.parse::<i64>().ok())
        };
        let fields = [
            number(0, 4),
            number(5, 7),
            number(8, 10),
            number(11, 13),
            number(14, 16),
            number(17, 19),
        ];
        let instant = match fields {
            [
                Some(year),
                Some(month),
                Some(day),
                Some(hour),
                Some(minute),
                Some(second),
            ] => Self::from_unix_seconds(days_from_civil(year, month, day) * DAY + hour * 3_600 + minute * 60 + second),
            _ => None,
        };
        instant
            .filter(|instant| instant.to_string() == text)
            .ok_or_else(|| format!("{text:?} is not a time in the form YYYY-MM-DDTHH:MM:SSZ"))
    }
}

/// The day count since 1970-01-01 of a date of the proleptic Gregorian calendar, by Howard
/// Hinnant's `days_from_civil` (<https://howardhinnant.github.io/date_algorithms.html>): a year
/// is counted from March, so a leap day is the last day of its year.
const fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The date of a day count since 1970-01-01, by Hinnant's `civil_from_days`.
const fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

impl fmt::Display for Timestamp {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (year, month, day) = civil_from_days(self.0.div_euclid(DAY));
        let second = self.0.rem_euclid(DAY);
        write!(
            out,
            "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
            second / 3_600,
            second % 3_600 / 60,
            second % 60
        )
    }
}

impl Serialize for Timestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}
