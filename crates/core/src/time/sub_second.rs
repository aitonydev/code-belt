//! One instant in UTC to the nanosecond, with the text that agent tools write for it.
use std::fmt;

use specta::Type;

use crate::time::Timestamp;

/// An instant in UTC: a whole second, and the nanoseconds past it.
///
/// Its text is RFC 3339 in one form, UTC, with at most nine digits after the second:
/// `2026-03-04T09:15:20.125Z`. It is written with the fewest digits that keep its value, so
/// `2026-03-04T09:15:20.125000Z` is read and is written as `2026-03-04T09:15:20.125Z`. An offset
/// such as `+01:00` is refused: a reader that meets one turns it into UTC first. It orders by time.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Type, serde::Deserialize, serde::Serialize)]
#[serde(try_from = "String", into = "String")]
#[specta(type = String)]
pub struct SubSecondTimestamp {
    /// The instant to the second, which orders first.
    second: Timestamp,
    nanoseconds: u32,
}

impl SubSecondTimestamp {
    /// Adds the portable lexical rule; native parsing also checks the actual calendar date.
    pub fn refine(contract: crate::ContractBuilder) -> crate::ContractBuilder {
        contract.refine::<Self>(&[crate::Refinement {
            path: &[],
            rules: &[crate::Rule::Pattern(
                r"^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]{1,9})?Z(?![\s\S])",
            )],
        }])
    }

    /// Reads `YYYY-MM-DDTHH:MM:SS`, then at most nine digits after a point, then `Z`.
    ///
    /// An offset such as `+01:00` is refused.
    pub fn parse(text: &str) -> Result<Self, String> {
        Self::read(text).ok_or_else(|| {
            format!(
                "{text:?} is not an instant in UTC of the form 2026-03-04T09:15:20.125Z, with at most nine digits after the second"
            )
        })
    }

    fn read(text: &str) -> Option<Self> {
        let rest = text.strip_suffix('Z')?;
        let (to_the_second, fraction) = rest.split_once('.').unwrap_or((rest, "0"));
        let second = Timestamp::parse(&format!("{to_the_second}Z")).ok()?;
        let digits = fraction.len();
        let valid = (1..=9).contains(&digits) && fraction.bytes().all(|b| b.is_ascii_digit());
        if !valid {
            return None;
        }
        let nanoseconds = fraction.parse::<u32>().ok()? * 10u32.pow(9 - u32::try_from(digits).ok()?);
        Some(Self { second, nanoseconds })
    }

    /// The nanoseconds from the start of 1970 in UTC to this instant. An instant before 1970
    /// gives a negative number.
    #[must_use]
    pub fn unix_nanoseconds(&self) -> i128 {
        i128::from(self.second.unix_seconds()) * 1_000_000_000 + i128::from(self.nanoseconds)
    }

    /// The instant `milliseconds` after the start of 1970 in UTC, as agent tools write it in a
    /// status file: the inverse of [`SubSecondTimestamp::unix_nanoseconds`] to the millisecond. A
    /// number before the year 0 or after 9999 has no form here.
    #[must_use]
    pub fn from_unix_milliseconds(milliseconds: i64) -> Option<Self> {
        Some(Self {
            second: Timestamp::from_unix_seconds(milliseconds.div_euclid(1_000))?,
            nanoseconds: u32::try_from(milliseconds.rem_euclid(1_000) * 1_000_000).ok()?,
        })
    }
}

impl fmt::Display for SubSecondTimestamp {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let whole = self.second.to_string();
        out.write_str(whole.strip_suffix('Z').unwrap_or(&whole))?;
        if self.nanoseconds > 0 {
            let fraction = format!("{:09}", self.nanoseconds);
            write!(out, ".{}", fraction.trim_end_matches('0'))?;
        }
        out.write_str("Z")
    }
}

impl TryFrom<String> for SubSecondTimestamp {
    type Error = String;
    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl From<SubSecondTimestamp> for String {
    fn from(instant: SubSecondTimestamp) -> Self {
        instant.to_string()
    }
}
