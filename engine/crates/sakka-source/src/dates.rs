//! Date and time text in the exact formats Sakka has always read and written.
//!
//! Sakka's stored and published dates were checked and printed by chrono
//! 0.4.45. This module reproduces that behaviour byte for byte on jiff's civil
//! types: [`parse_rfc3339`] accepts exactly the strings chrono's
//! `DateTime::parse_from_rfc3339` accepted, and every printer returns the text
//! chrono printed for the same value. The tests compare both against a table
//! recorded from chrono.
//!
//! jiff's own parser and printer are not used, because their grammar differs
//! (second 60, more than nine fraction digits). All arithmetic is on UTC with
//! fixed-length durations; only [`local_today`] reads the system time zone.

use std::fmt;

use jiff::civil::{Date, DateTime, Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ZonedDateTime};

#[cfg(any(test, feature = "chrono-cases"))]
#[doc(hidden)]
pub mod chrono_cases;
#[cfg(test)]
mod tests;

const NANOS_PER_SECOND: u32 = 1_000_000_000;
const UNIX_EPOCH: DateTime = jiff::civil::datetime(1970, 1, 1, 0, 0, 0, 0);
const MINUS_SIGN: &[u8] = "\u{2212}".as_bytes();

/// The text is not an RFC 3339 date-time that chrono 0.4.45 accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseError;

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid RFC 3339 date-time")
    }
}

impl std::error::Error for ParseError {}

/// An RFC 3339 date-time, kept in the offset it was written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rfc3339 {
    /// Date and time in the written offset. Second 60 is stored as 59.
    local: DateTime,
    /// The text had second 60.
    leap_second: bool,
    /// Offset east of UTC, under 24 hours either way.
    offset_seconds: i32,
}

/// Reads an RFC 3339 date-time with chrono 0.4.45's grammar.
///
/// `YYYY-MM-DD`, then `T`, `t` or a space, then `HH:MM:SS` with second 60
/// allowed at any minute; an optional `.` and at least one digit, of which
/// the first nine count; then `Z`, `z`, or `+`, `-` or U+2212 followed by
/// `HH:MM` under 24 hours. Nothing may follow.
pub fn parse_rfc3339(text: &str) -> Result<Rfc3339, ParseError> {
    let bytes = text.as_bytes();
    if bytes.len() < 19 {
        return Err(ParseError);
    }
    let year = four_digits(bytes, 0)?;
    expect_byte(bytes, 4, b'-')?;
    let month = two_digits(bytes, 5)?;
    expect_byte(bytes, 7, b'-')?;
    let day = two_digits(bytes, 8)?;
    let date = Date::new(year, month, day).map_err(|_| ParseError)?;
    if !matches!(bytes[10], b'T' | b't' | b' ') {
        return Err(ParseError);
    }
    let hour = two_digits(bytes, 11)?;
    expect_byte(bytes, 13, b':')?;
    let minute = two_digits(bytes, 14)?;
    expect_byte(bytes, 16, b':')?;
    let second = two_digits(bytes, 17)?;
    let leap_second = second == 60;
    let second = if leap_second { 59 } else { second };

    let (nanos, rest) = match bytes[19..].split_first() {
        Some((&b'.', fraction)) => parse_fraction(fraction)?,
        _ => (0, &bytes[19..]),
    };
    let time = Time::new(hour, minute, second, nanos).map_err(|_| ParseError)?;
    let offset_seconds = parse_offset(rest)?;
    Ok(Rfc3339 {
        local: date.to_datetime(time),
        leap_second,
        offset_seconds,
    })
}

fn digit(bytes: &[u8], at: usize) -> Result<i8, ParseError> {
    match bytes.get(at) {
        // A value of 0-9 always fits.
        Some(&byte) if byte.is_ascii_digit() => Ok((byte - b'0') as i8),
        _ => Err(ParseError),
    }
}

fn two_digits(bytes: &[u8], at: usize) -> Result<i8, ParseError> {
    Ok(digit(bytes, at)? * 10 + digit(bytes, at + 1)?)
}

fn four_digits(bytes: &[u8], at: usize) -> Result<i16, ParseError> {
    Ok(i16::from(two_digits(bytes, at)?) * 100 + i16::from(two_digits(bytes, at + 2)?))
}

fn expect_byte(bytes: &[u8], at: usize, expected: u8) -> Result<(), ParseError> {
    if bytes.get(at) == Some(&expected) {
        Ok(())
    } else {
        Err(ParseError)
    }
}

/// The digits after `.`: at least one, the first nine count, the rest are skipped.
fn parse_fraction(bytes: &[u8]) -> Result<(i32, &[u8]), ParseError> {
    let count = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if count == 0 {
        return Err(ParseError);
    }
    let nanos = bytes[..count]
        .iter()
        .map(|byte| byte - b'0')
        .chain(std::iter::repeat(0))
        .take(9)
        .fold(0, |nanos, digit| nanos * 10 + i32::from(digit));
    Ok((nanos, &bytes[count..]))
}

/// `Z`, `z`, or a sign, two hour digits, `:` and minutes 00-59, ending the text.
fn parse_offset(bytes: &[u8]) -> Result<i32, ParseError> {
    let (negative, rest) = match bytes {
        [b'Z' | b'z'] => return Ok(0),
        [b'+', rest @ ..] => (false, rest),
        [b'-', rest @ ..] => (true, rest),
        _ => match bytes.strip_prefix(MINUS_SIGN) {
            Some(rest) => (true, rest),
            None => return Err(ParseError),
        },
    };
    let [h1, h2, b':', m1, m2] = *rest else {
        return Err(ParseError);
    };
    if !(h1.is_ascii_digit()
        && h2.is_ascii_digit()
        && (b'0'..=b'5').contains(&m1)
        && m2.is_ascii_digit())
    {
        return Err(ParseError);
    }
    let hours = i32::from(h1 - b'0') * 10 + i32::from(h2 - b'0');
    let minutes = i32::from(m1 - b'0') * 10 + i32::from(m2 - b'0');
    let seconds = hours * 3600 + minutes * 60;
    if seconds >= 86_400 {
        return Err(ParseError);
    }
    Ok(if negative { -seconds } else { seconds })
}

impl Rfc3339 {
    /// Midnight UTC on `date`, the value a date-only publication date has.
    pub fn midnight_utc(date: Date) -> Rfc3339 {
        Rfc3339 {
            local: date.to_datetime(Time::midnight()),
            leap_second: false,
            offset_seconds: 0,
        }
    }

    /// Offset east of UTC in seconds, as written.
    pub fn offset_seconds(&self) -> i32 {
        self.offset_seconds
    }

    /// chrono's `(timestamp(), timestamp_subsec_nanos())`: Unix seconds
    /// rounded down and the nanoseconds past them, plus 1,000,000,000 for
    /// second 60.
    pub fn unix_parts(&self) -> (i64, u32) {
        let since = self.local.duration_since(UNIX_EPOCH)
            - SignedDuration::from_secs(i64::from(self.offset_seconds));
        let (seconds, nanos) = floor_parts(since.as_secs(), since.subsec_nanos());
        let leap = if self.leap_second {
            NANOS_PER_SECOND
        } else {
            0
        };
        (seconds, nanos + leap)
    }

    /// Whether this instant is later than `now`, comparing as chrono did.
    pub fn is_after(&self, now: Timestamp) -> bool {
        self.unix_parts() > timestamp_parts(now)
    }

    /// The year of this instant in UTC, from -1 to 10000.
    pub fn utc_year(&self) -> i32 {
        self.utc().year
    }

    /// chrono's `to_utc().to_rfc3339_opts(SecondsFormat::Nanos, true)`.
    pub fn to_utc_nanos(&self) -> String {
        self.utc().nanos_z()
    }

    /// chrono's `to_utc().format("%a, %d %b %Y %H:%M:%S GMT")`, the RSS date.
    pub fn to_rss(&self) -> String {
        let utc = self.utc();
        format!(
            "{}, {:02} {} {} {:02}:{:02}:{:02} GMT",
            weekday_name(utc.weekday),
            utc.day,
            month_name(utc.month),
            year_text(utc.year),
            utc.hour,
            utc.minute,
            utc.second,
        )
    }

    /// chrono's `format("%Y-%m-%d")`: the date in the written offset.
    pub fn local_date(&self) -> String {
        date_text(self.local.date())
    }

    fn utc(&self) -> Fields {
        let offset = SignedDuration::from_secs(i64::from(self.offset_seconds));
        let mut fields = match self.local.checked_sub(offset) {
            Ok(utc) => Fields::from(utc),
            Err(_) => {
                // Offsets are under a day, so only a local 9999-12-31 with a
                // negative offset passes jiff's last civil day. Compute the
                // time one day earlier and carry the day by hand.
                let day_before = self
                    .local
                    .checked_sub(SignedDuration::from_hours(24))
                    .and_then(|local| local.checked_sub(offset))
                    .expect("one day before a time on 9999-12-31 plus under a day is in range");
                Fields {
                    year: 10_000,
                    month: 1,
                    day: 1,
                    weekday: day_before.weekday().next(),
                    ..Fields::from(day_before)
                }
            }
        };
        if self.leap_second {
            fields.second = 60;
        }
        fields
    }
}

/// The current time.
pub fn now() -> Timestamp {
    Timestamp::now()
}

/// chrono's `Utc::now().timestamp()`: Unix seconds, rounded down.
pub fn now_seconds() -> i64 {
    timestamp_parts(now()).0
}

/// chrono's `Utc::now().timestamp_millis()`: Unix milliseconds, rounded down.
pub fn now_millis() -> i64 {
    let (seconds, nanos) = timestamp_parts(now());
    seconds * 1000 + i64::from(nanos / 1_000_000)
}

/// chrono's `to_rfc3339_opts(SecondsFormat::Nanos, true)`:
/// `2026-10-09T07:00:53.120000000Z`.
pub fn utc_nanos(time: Timestamp) -> String {
    Fields::from(TimeZone::UTC.to_datetime(time)).nanos_z()
}

/// chrono's `DateTime<Utc>::to_rfc3339()`: `+00:00`, and a fraction of 3, 6
/// or 9 digits, or none when it is zero.
pub fn utc_rfc3339(time: Timestamp) -> String {
    let utc = Fields::from(TimeZone::UTC.to_datetime(time));
    let nanos = utc.nanos;
    let fraction = if nanos == 0 {
        String::new()
    } else if nanos % 1_000_000 == 0 {
        format!(".{:03}", nanos / 1_000_000)
    } else if nanos % 1_000 == 0 {
        format!(".{:06}", nanos / 1_000)
    } else {
        format!(".{nanos:09}")
    };
    format!("{}{fraction}+00:00", utc.date_time_text())
}

/// chrono's `DateTime::from_timestamp(seconds, 0)?.to_rfc3339_opts(SecondsFormat::Secs, true)`:
/// `2026-10-09T07:00:53Z`. `None` outside jiff's `Timestamp` range.
pub fn utc_seconds_z(seconds: i64) -> Option<String> {
    let time = Timestamp::from_second(seconds).ok()?;
    Some(format!(
        "{}Z",
        Fields::from(TimeZone::UTC.to_datetime(time)).date_time_text()
    ))
}

/// chrono's `DateTime::from_timestamp(seconds, 0)?.to_rfc3339()`:
/// `2026-10-09T07:00:53+00:00`. `None` outside jiff's `Timestamp` range.
pub fn utc_seconds_rfc3339(seconds: i64) -> Option<String> {
    Timestamp::from_second(seconds).ok().map(utc_rfc3339)
}

/// chrono's `Local::now().format("%Y-%m-%d")`: today in the system time zone.
pub fn local_today() -> String {
    date_text(ZonedDateTime::now().date())
}

/// Reads a date the way chrono's `NaiveDate::parse_from_str(text, "%Y-%m-%d")`
/// did and returns midnight UTC of it in Unix seconds.
///
/// Whitespace before each number is skipped. The year has 1-4 digits, or a
/// sign and any number of digits; month and day have 1-2 digits. Years
/// outside -9999..=9999 give `None`.
pub fn midnight_utc_lenient(text: &str) -> Option<i64> {
    let (year, rest) = lenient_year(text.trim_start())?;
    let (month, rest) = lenient_digits(rest.strip_prefix('-')?.trim_start(), 2)?;
    let (day, rest) = lenient_digits(rest.strip_prefix('-')?.trim_start(), 2)?;
    if !rest.is_empty() {
        return None;
    }
    let date = Date::new(
        i16::try_from(year).ok()?,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
    )
    .ok()?;
    Some(
        date.to_datetime(Time::midnight())
            .duration_since(UNIX_EPOCH)
            .as_secs(),
    )
}

fn lenient_year(text: &str) -> Option<(i64, &str)> {
    if let Some(rest) = text.strip_prefix('-') {
        lenient_digits(rest, usize::MAX).map(|(value, rest)| (-value, rest))
    } else if let Some(rest) = text.strip_prefix('+') {
        lenient_digits(rest, usize::MAX)
    } else {
        lenient_digits(text, 4)
    }
}

/// One to `max` ASCII digits at the start of `text`. `None` if they overflow.
fn lenient_digits(text: &str, max: usize) -> Option<(i64, &str)> {
    let count = text
        .bytes()
        .take(max)
        .take_while(u8::is_ascii_digit)
        .count();
    if count == 0 {
        return None;
    }
    let (digits, rest) = text.split_at(count);
    let mut value: i64 = 0;
    for byte in digits.bytes() {
        value = value.checked_mul(10)?.checked_add(i64::from(byte - b'0'))?;
    }
    Some((value, rest))
}

/// Seconds rounded down and the non-negative nanoseconds past them, as chrono
/// counts. jiff rounds seconds toward zero and gives negative nanoseconds
/// before 1970.
fn floor_parts(seconds: i64, nanos: i32) -> (i64, u32) {
    if nanos < 0 {
        (seconds - 1, NANOS_PER_SECOND - nanos.unsigned_abs())
    } else {
        (seconds, nanos.unsigned_abs())
    }
}

fn timestamp_parts(time: Timestamp) -> (i64, u32) {
    floor_parts(time.as_second(), time.subsec_nanosecond())
}

/// UTC calendar fields. The year reaches 10000, one past jiff's civil range.
struct Fields {
    year: i32,
    month: i8,
    day: i8,
    weekday: Weekday,
    hour: i8,
    minute: i8,
    /// 60 for a leap second.
    second: i8,
    nanos: i32,
}

impl From<DateTime> for Fields {
    fn from(time: DateTime) -> Fields {
        Fields {
            year: i32::from(time.year()),
            month: time.month(),
            day: time.day(),
            weekday: time.weekday(),
            hour: time.hour(),
            minute: time.minute(),
            second: time.second(),
            nanos: time.subsec_nanosecond(),
        }
    }
}

impl Fields {
    /// `YYYY-MM-DDTHH:MM:SS` with chrono's year text.
    fn date_time_text(&self) -> String {
        format!(
            "{}-{:02}-{:02}T{:02}:{:02}:{:02}",
            year_text(self.year),
            self.month,
            self.day,
            self.hour,
            self.minute,
            self.second,
        )
    }

    fn nanos_z(&self) -> String {
        format!("{}.{:09}Z", self.date_time_text(), self.nanos)
    }
}

fn date_text(date: Date) -> String {
    format!(
        "{}-{:02}-{:02}",
        year_text(i32::from(date.year())),
        date.month(),
        date.day()
    )
}

/// chrono's year text: four digits for 0-9999, otherwise a sign and at least
/// four digits (`-0001`, `+10000`).
fn year_text(year: i32) -> String {
    if (0..=9999).contains(&year) {
        format!("{year:04}")
    } else {
        format!("{year:+05}")
    }
}

fn weekday_name(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Monday => "Mon",
        Weekday::Tuesday => "Tue",
        Weekday::Wednesday => "Wed",
        Weekday::Thursday => "Thu",
        Weekday::Friday => "Fri",
        Weekday::Saturday => "Sat",
        Weekday::Sunday => "Sun",
    }
}

fn month_name(month: i8) -> &'static str {
    const NAMES: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    // jiff months are 1-12.
    NAMES[usize::from(month.unsigned_abs()) - 1]
}
