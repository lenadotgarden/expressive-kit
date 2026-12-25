//! Civil dates and wall-clock helpers. No time zone database: callers pass the
//! UTC offset in minutes that was in force when a fact was written, so DST is
//! handled by never recomputing it.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

/// Milliseconds since the Unix epoch (UTC).
pub type UtcMs = i64;

/// Milliseconds in a day.
pub const DAY_MS: i64 = 86_400_000;

/// A proleptic Gregorian calendar date, stored as days since 1970-01-01.
/// Serialised as `YYYY-MM-DD`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct CivilDate(i32);

impl CivilDate {
    /// Days since 1970-01-01 (may be negative).
    pub const fn epoch_days(self) -> i32 {
        self.0
    }

    /// Build from days since 1970-01-01.
    pub const fn from_epoch_days(d: i32) -> Self {
        CivilDate(d)
    }

    /// Build from year, month (1-12), day (1-31). `None` if the date does not exist.
    pub fn from_ymd(y: i32, m: u8, d: u8) -> Option<Self> {
        if !(1..=12).contains(&m) || d == 0 || d > days_in_month(y, m) {
            return None;
        }
        let y2 = i64::from(if m <= 2 { y - 1 } else { y });
        let era = y2.div_euclid(400);
        let yoe = y2.rem_euclid(400);
        let mp = (i64::from(m) + 9) % 12;
        let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        Some(CivilDate((era * 146_097 + doe - 719_468) as i32))
    }

    /// Year, month, day.
    pub fn ymd(self) -> (i32, u8, u8) {
        let z = i64::from(self.0) + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
        let m = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
        ((if m <= 2 { y + 1 } else { y }) as i32, m, d)
    }

    /// Weekday with Monday = 0 … Sunday = 6.
    pub fn weekday(self) -> u8 {
        (i64::from(self.0) + 3).rem_euclid(7) as u8
    }

    /// Add (or subtract) days (saturating: wire ops may carry any date).
    pub const fn add_days(self, n: i32) -> Self {
        CivilDate(self.0.saturating_add(n))
    }

    /// `self - other` in days.
    pub const fn days_since(self, other: CivilDate) -> i32 {
        self.0.saturating_sub(other.0)
    }

    /// First day of the week containing `self`; `week_start` is 0 = Monday … 6 = Sunday.
    pub fn week_start(self, week_start: u8) -> Self {
        let off = (i32::from(self.weekday()) - i32::from(week_start % 7)).rem_euclid(7);
        self.add_days(-off)
    }

    /// First day of the month.
    pub fn month_start(self) -> Self {
        let (y, m, _) = self.ymd();
        CivilDate::from_ymd(y, m, 1).unwrap_or(self)
    }

    /// Add calendar months, clamping the day to the end of the target month.
    pub fn add_months(self, n: i32) -> Self {
        let (y, m, d) = self.ymd();
        let total = y * 12 + i32::from(m) - 1 + n;
        let (ny, nm) = (total.div_euclid(12), (total.rem_euclid(12) + 1) as u8);
        CivilDate::from_ymd(ny, nm, d.min(days_in_month(ny, nm))).unwrap_or(self)
    }

    /// Iterate `self ..= end` (empty when `end < self`).
    pub fn range_to(self, end: CivilDate) -> impl Iterator<Item = CivilDate> {
        (self.0..=end.0).map(CivilDate)
    }
}

/// Number of days in a month.
pub fn days_in_month(y: i32, m: u8) -> u8 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
    }
}

impl fmt::Display for CivilDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (y, m, d) = self.ymd();
        write!(f, "{y:04}-{m:02}-{d:02}")
    }
}

impl fmt::Debug for CivilDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

/// Error for [`CivilDate::from_str`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a valid date (expected YYYY-MM-DD)")]
pub struct ParseDateError(pub String);

impl FromStr for CivilDate {
    type Err = ParseDateError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = || ParseDateError(s.to_owned());
        let b = s.as_bytes();
        if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
            return Err(err());
        }
        let y = s[0..4].parse::<i32>().map_err(|_| err())?;
        let m = s[5..7].parse::<u8>().map_err(|_| err())?;
        let d = s[8..10].parse::<u8>().map_err(|_| err())?;
        CivilDate::from_ymd(y, m, d).ok_or_else(err)
    }
}

impl Serialize for CivilDate {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for CivilDate {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(feature = "schemars")]
impl schemars::JsonSchema for CivilDate {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "CivilDate".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({"type": "string", "format": "date", "description": "Local calendar date, YYYY-MM-DD"})
    }
}

/// The local civil date of an instant, honouring the user's day start hour
/// (with `day_start_hour = 4`, 02:30 still belongs to the previous day).
pub fn local_date(at: UtcMs, tz_offset_min: i16, day_start_hour: u8) -> CivilDate {
    let local = at + i64::from(tz_offset_min) * 60_000 - i64::from(day_start_hour) * 3_600_000;
    CivilDate::from_epoch_days(local.div_euclid(DAY_MS) as i32)
}

/// Minutes since local midnight (wall clock, ignoring the day start hour).
pub fn minute_of_day(at: UtcMs, tz_offset_min: i16) -> u32 {
    ((at + i64::from(tz_offset_min) * 60_000).rem_euclid(DAY_MS) / 60_000) as u32
}

/// UTC instant of local midnight at the start of `date` for a fixed offset.
pub fn start_of_day(date: CivilDate, tz_offset_min: i16) -> UtcMs {
    i64::from(date.epoch_days()) * DAY_MS - i64::from(tz_offset_min) * 60_000
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> CivilDate {
        s.parse().unwrap()
    }

    #[test]
    fn epoch_and_weekday() {
        assert_eq!(d("1970-01-01").epoch_days(), 0);
        assert_eq!(d("1970-01-01").weekday(), 3, "Thursday");
        assert_eq!(d("2026-12-19").weekday(), 5, "Saturday");
        assert_eq!(d("2000-02-29").ymd(), (2000, 2, 29));
        assert!(CivilDate::from_ymd(2100, 2, 29).is_none());
    }

    #[test]
    fn roundtrip_many() {
        for n in (-800_000..800_000).step_by(997) {
            let c = CivilDate::from_epoch_days(n);
            let (y, m, dd) = c.ymd();
            assert_eq!(CivilDate::from_ymd(y, m, dd), Some(c));
            assert_eq!(c.to_string().parse::<CivilDate>().unwrap(), c);
        }
    }

    #[test]
    fn week_and_month_math() {
        let sat = d("2026-12-19");
        assert_eq!(sat.week_start(0), d("2026-12-14"));
        assert_eq!(sat.week_start(6), d("2026-12-13"));
        assert_eq!(d("2026-01-31").add_months(1), d("2026-02-28"));
        assert_eq!(d("2026-12-19").add_months(2), d("2027-02-19"));
        assert_eq!(sat.month_start(), d("2026-12-01"));
    }

    #[test]
    fn local_date_honours_day_start() {
        // 2026-12-19 02:30 UTC+1 == 01:30 UTC
        let t = start_of_day(d("2026-12-19"), 60) + 2 * 3_600_000 + 30 * 60_000;
        assert_eq!(local_date(t, 60, 0), d("2026-12-19"));
        assert_eq!(local_date(t, 60, 4), d("2026-12-18"));
        assert_eq!(minute_of_day(t, 60), 150);
    }

    #[test]
    fn parse_rejects_invalid() {
        assert!("2026-13-01".parse::<CivilDate>().is_err());
        assert!("2026-02-30".parse::<CivilDate>().is_err());
        assert!("26-02-01".parse::<CivilDate>().is_err());
    }
}

#[cfg(feature = "openapi")]
string_schema!(
    CivilDate,
    "CivilDate",
    "Local calendar date, YYYY-MM-DD",
    Some(utoipa::openapi::schema::SchemaFormat::KnownFormat(
        utoipa::openapi::schema::KnownFormat::Date
    ))
);
