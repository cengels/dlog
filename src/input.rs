use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Timelike, Utc};

use crate::{cli_error::CliError, errors, format::local_date};

/// The largest number of seconds (100,000 years) that a time can be away from now, and that a
/// duration can last. Sums of times and durations within it never overflow.
const MAX_SECONDS: i64 = 100_000 * 31_536_000;

/// A point in time as given by the user.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TimeInput {
    /// Only a time, without saying on which day.
    Bare(NaiveTime),
    Exact(DateTime<Utc>)
}

impl TimeInput {
    /// Gets the point in time, which is on the given local date if it is a bare time.
    pub fn on(self, date: NaiveDate) -> Result<DateTime<Utc>, errors::InvalidFormatError> {
        match self {
            Self::Bare(time) => from_local(date.and_time(time)),
            Self::Exact(datetime) => Ok(datetime)
        }
    }
}

/// Converts a local time. If it exists twice because the clock was set back, uses the earlier one.
fn from_local(local: NaiveDateTime) -> Result<DateTime<Utc>, errors::InvalidFormatError> {
    let result = Local.from_local_datetime(&local);

    // If the time exists twice, chrono's `earliest` isn't always the earlier one.
    result.earliest().min(result.latest())
        .map(|datetime| datetime.with_timezone(&Utc))
        .ok_or_else(|| errors::InvalidFormatError::nonexistent_time(&local.format("%Y-%m-%d %H:%M:%S").to_string()))
}

/// Gets the start of the local day that was the given number of days ago.
pub fn start_of_day(days_ago: i64) -> DateTime<Utc> {
    let midnight = (Local::now().date_naive() - Duration::days(days_ago)).and_time(NaiveTime::MIN);

    // Some time zones set the clock forward at midnight, so the day starts an hour later.
    from_local(midnight)
        .or_else(|_| from_local(midnight + Duration::hours(1)))
        .unwrap_or_else(|_| midnight.and_utc())
}

/// Gets the new start of an entry. A bare time is on the day on which the entry started before.
pub fn resolve_start(from: TimeInput, previous: &DateTime<Utc>) -> Result<DateTime<Utc>, errors::InvalidFormatError> {
    from.on(local_date(previous))
}

/// Gets the new end of an entry. A bare time is on the day on which the entry starts,
/// or on the next day if it would be before the start.
pub fn resolve_end(to: TimeInput, from: &DateTime<Utc>) -> Result<DateTime<Utc>, errors::InvalidFormatError> {
    let day = local_date(from);
    let resolved = to.on(day)?;

    if matches!(to, TimeInput::Bare(_)) && resolved < *from { to.on(day + Duration::days(1)) } else { Ok(resolved) }
}

/// Parses an index that counts from the end: -1 is the last entry. Returns the number
/// without its sign, or `None` if the word isn't an integer.
pub fn parse_index(word: &str, command: &str) -> Option<Result<usize, CliError>> {
    let digits = word.strip_prefix('-').unwrap_or(word);

    if digits.is_empty() || !digits.chars().all(|digit| digit.is_ascii_digit()) {
        return None;
    }

    let digits = digits.trim_start_matches('0');

    if digits.is_empty() || !word.starts_with('-') {
        let example = if digits.is_empty() { "1" } else { digits };
        return Some(Err(CliError::Usage(format!("Use a negative number: dlog {} -{}", command, example))));
    }

    // A number that is too large for the type is beyond any list as well.
    Some(Ok(digits.parse().unwrap_or(usize::MAX)))
}

/// Converts an index that counts from the end into a position in a list of the given length.
pub fn resolve_index(index_from_end: usize, length: usize) -> Result<usize, CliError> {
    length.checked_sub(index_from_end).ok_or_else(|| CliError::usage("No entry with the specified index found."))
}

/// Attempts to parse a point in time.
pub fn parse_time(string: &str) -> Result<TimeInput, errors::InvalidFormatError> {
    let trimmed = string.trim().replace("  ", " ");

    if let Some(time) = parse_naive_time(&trimmed) {
        return Ok(TimeInput::Bare(time));
    }

    if let Some(time) = trimmed.strip_prefix("yesterday at ").and_then(parse_naive_time) {
        return from_local((Local::now().date_naive() - Duration::days(1)).and_time(time)).map(TimeInput::Exact);
    }

    let with_offset = DateTime::parse_from_rfc2822(&trimmed)
        .or_else(|_| DateTime::parse_from_rfc3339(&trimmed))
        .ok()
        .and_then(|x| { x.with_nanosecond(0) });

    if let Some(datetime) = with_offset {
        return Ok(TimeInput::Exact(datetime.with_timezone(&Utc)));
    }

    let local = NaiveDateTime::parse_from_str(&trimmed, "%Y-%m-%d %H:%M:%S")
        .or_else(|_| NaiveDateTime::parse_from_str(&trimmed, "%Y-%m-%d %H:%M"))
        .ok()
        .filter(|x| x.year().abs() < 10_000);

    if let Some(local) = local {
        return from_local(local).map(TimeInput::Exact);
    }

    parse_temporal_expression(&trimmed)
        .map(TimeInput::Exact)
        .map_err(|e| {
            if e.partial_match { e } else {
                errors::InvalidFormatError::datetime(&trimmed)
            }
        })
}

/// Attempts to parse a point in time. A time without a date is today.
pub fn parse_time_today(string: &str) -> Result<DateTime<Utc>, errors::InvalidFormatError> {
    parse_time(string)?.on(Local::now().date_naive())
}

fn parse_naive_time(string: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(string, "%H:%M:%S").or_else(|_| NaiveTime::parse_from_str(string, "%H:%M")).ok()
}

/// Multiplies a number with the seconds of its unit, unless the result is too large.
fn to_seconds(number: i64, factor: i64) -> Option<i64> {
    number.checked_mul(factor).filter(|seconds| (-MAX_SECONDS..=MAX_SECONDS).contains(seconds))
}

/// Gets the factor necessary to convert the unit into seconds.
fn get_factor(s: &str) -> Option<i64> {
    match s {
        "seconds" | "second" => Some(1),
        "minutes" | "minute" => Some(60),
        "hours" | "hour" => Some(3600),
        "days" | "day" => Some(86_400),
        "weeks" | "week" => Some(604_800),
        "months" | "month" => Some(2_592_000),
        "years" | "year" => Some(31_536_000),
        _ => None
    }
}

/// Parses a temporal expression either in the format of
/// "in n seconds/minutes/hours/days/weeks/months/years" (future) or
/// "n seconds/minutes/hours/days/weeks/months/years ago" (past).
fn parse_temporal_expression(string: &str) -> Result<DateTime<Utc>, errors::InvalidFormatError> {
    // The file can't hold fractions of a second.
    let now = Utc::now();
    let now = now.with_nanosecond(0).unwrap_or(now);

    // You can also say "now".
    if string == "now" {
        return Ok(now);
    }

    // We could do this with regexes, but regexes tend to be slow
    // (even though they're actually fairly fast in Rust) so since
    // it's a simple parse, we just do it manually.

    // First we split the string by spaces. A valid temporal expression must always
    // have exactly two spaces, so that's our first check.
    let segments_vec: Vec<&str> = string.split(' ').collect();

    if segments_vec.len() != 3 {
        return Err(errors::InvalidFormatError::temporal_expression(string));
    }

    let segments: (&str, &str, &str) = (segments_vec[0], segments_vec[1], segments_vec[2]);
    let future = segments.0 == "in";

    if !future && segments.2 != "ago" {
        return Err(errors::InvalidFormatError::temporal_expression(string));
    }

    let factor_string = if future { segments.2 } else { segments.1 };
    let factor = get_factor(factor_string).ok_or_else(|| errors::InvalidFormatError::temporal_expression(string))?;
    let number_string = if future { segments.1 } else { segments.0 };
    let number: i64 = number_string.parse().map_err(|_| errors::InvalidFormatError::invalid_number(number_string))?;

    if number <= 0 {
        return Err(errors::InvalidFormatError::invalid_number(number_string));
    }

    let seconds = to_seconds(number, factor).ok_or_else(|| errors::InvalidFormatError::invalid_number(number_string))?;
    let duration = Duration::seconds(seconds);

    Ok(if future { now + duration } else { now - duration })
}

const DURATION_SEGMENTS: &[i64] = &[
    60, // seconds
    60, // minutes
    24, // hours
    7  // days
];

/// Attempts to parse a duration string into a `Duration`.
pub fn parse_duration(string: &str) -> Result<Duration, errors::InvalidFormatError> {
    if !string.contains(':') {
        let fragments: Vec<&str> = string.split(' ').collect();

        if fragments.len() == 2 {
            if let Ok(number) = fragments[0].parse::<i64>() {
                if let Some(factor) = get_factor(fragments[1]) {
                    return to_seconds(number, factor).map(Duration::seconds)
                        .ok_or_else(|| errors::InvalidFormatError::invalid_number(fragments[0]));
                }
            }
        }

        return Err(errors::InvalidFormatError::duration(string));
    }

    let mut i = 0;
    let mut seconds: i64 = 0;
    let duration_segment_count = DURATION_SEGMENTS.len();

    // The first can be anything depending on the number of elements, while the last is always seconds
    for number in string.split(':').rev() {
        if i <= duration_segment_count {
            if let Ok(number) = number.parse::<i64>() {
                if number >= 0 && (i >= duration_segment_count - 1 || number < DURATION_SEGMENTS[i]) {
                    seconds = to_seconds(number, DURATION_SEGMENTS[0..i].iter().product())
                        .and_then(|segment| to_seconds(seconds + segment, 1))
                        .ok_or_else(|| errors::InvalidFormatError::invalid_number(string))?;
                    i += 1;
                    continue;
                }
            }

            return Err(DURATION_SEGMENTS.get(i).map_or_else(
                || errors::InvalidFormatError::invalid_number(number),
                |bounds| errors::InvalidFormatError::invalid_number_with_bounds(number, *bounds)
            ));
        }

        return Err(errors::InvalidFormatError::duration(string));
    }

    Ok(Duration::seconds(seconds))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_parse_index() {
        for (word, expected) in &[("-1", 1), ("-5", 5), ("-007", 7), ("-99999999999999999999999", usize::MAX)] {
            assert_eq!(parse_index(word, "update").unwrap().unwrap(), *expected, "{}", word);
        }

        for (word, example) in &[("0", "-1"), ("-0", "-1"), ("5", "-5"), ("99999999999999999999999", "-99999999999999999999999")] {
            let error = parse_index(word, "update").unwrap().unwrap_err();
            assert_eq!(error.to_string(), format!("Use a negative number: dlog update {}", example));
        }

        for word in &["", "-", "+5", "a", "-a", "5a", "-1.5", "--5", "5 6"] {
            assert!(parse_index(word, "update").is_none(), "{}", word);
        }
    }

    #[test]
    fn test_resolve_index() {
        assert_eq!(resolve_index(1, 3).unwrap(), 2);
        assert_eq!(resolve_index(3, 3).unwrap(), 0);
        assert!(resolve_index(4, 3).is_err());
        assert!(resolve_index(usize::MAX, 3).is_err());
    }

    #[test]
    fn test_resolve_start_and_end() {
        let bare = |hour, minute| TimeInput::Bare(NaiveTime::from_hms_opt(hour, minute, 0).unwrap());
        let start = local(2020, 6, 16, 22, 30, 0);

        assert_eq!(resolve_start(bare(8, 0), &start).unwrap(), local(2020, 6, 16, 8, 0, 0));
        assert_eq!(resolve_end(bare(23, 0), &start).unwrap(), local(2020, 6, 16, 23, 0, 0));
        assert_eq!(resolve_end(bare(22, 30), &start).unwrap(), start);
        assert_eq!(resolve_end(bare(22, 29), &start).unwrap(), local(2020, 6, 17, 22, 29, 0));

        // An exact time is never moved.
        let exact = local(2020, 6, 16, 8, 0, 0);
        assert_eq!(resolve_start(TimeInput::Exact(exact), &start).unwrap(), exact);
        assert_eq!(resolve_end(TimeInput::Exact(exact), &start).unwrap(), exact);
    }

    const UNITS: &[(&str, &str, i64)] = &[
        ("second", "seconds", 1),
        ("minute", "minutes", 60),
        ("hour", "hours", 3600),
        ("day", "days", 86_400),
        ("week", "weeks", 604_800),
        ("month", "months", 2_592_000),
        ("year", "years", 31_536_000)
    ];

    fn local(year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> DateTime<Utc> {
        Local.with_ymd_and_hms(year, month, day, hour, minute, second).unwrap().with_timezone(&Utc)
    }

    /// Asserts that the string is parsed as a point in time the given
    /// number of seconds away from now.
    fn assert_relative(string: &str, seconds: i64) {
        let before = Utc::now().with_nanosecond(0).unwrap() + Duration::seconds(seconds);
        let actual = parse_time_today(string).unwrap_or_else(|e| panic!("{}: {}", string, e));
        let after = Utc::now() + Duration::seconds(seconds);

        assert!(before <= actual && actual <= after, "{} was parsed as {}", string, actual);
        assert_eq!(actual.nanosecond(), 0);
    }

    #[test]
    fn test_datetime_rfc_2822() {
        assert_eq!(parse_time_today("Thu, 16 Jul 2020 16:05:32 +0100").unwrap(), Utc.with_ymd_and_hms(2020, 7, 16, 15, 5, 32).unwrap());
    }

    #[test]
    fn test_datetime_rfc_3339() {
        assert_eq!(parse_time_today("2020-06-16T16:05:32+01:00").unwrap(), Utc.with_ymd_and_hms(2020, 6, 16, 15, 5, 32).unwrap());
        assert_eq!(parse_time_today("2020-06-16T16:05:32Z").unwrap(), Utc.with_ymd_and_hms(2020, 6, 16, 16, 5, 32).unwrap());
    }

    #[test]
    fn test_datetime_drops_fractions_of_a_second() {
        assert_eq!(parse_time_today("2020-06-16T16:05:32.750Z").unwrap(), Utc.with_ymd_and_hms(2020, 6, 16, 16, 5, 32).unwrap());
    }

    #[test]
    fn test_datetime_date_and_time_is_local() {
        assert_eq!(parse_time_today("2020-06-16 16:05:32").unwrap(), local(2020, 6, 16, 16, 5, 32));
    }

    #[test]
    fn test_datetime_time_is_today() {
        let time = NaiveTime::from_hms_opt(16, 5, 32).unwrap();
        let before = Local::now().date_naive().and_time(time).and_local_timezone(Local).unwrap();
        let actual = parse_time_today("16:05:32").unwrap();
        let after = Local::now().date_naive().and_time(time).and_local_timezone(Local).unwrap();

        assert!(actual == before || actual == after);
        assert_eq!(parse_time("16:05:32").unwrap(), TimeInput::Bare(time));
    }

    #[test]
    fn test_time_without_seconds() {
        assert_eq!(parse_time("10:30").unwrap(), TimeInput::Bare(NaiveTime::from_hms_opt(10, 30, 0).unwrap()));
        assert_eq!(parse_time(" 7:05 ").unwrap(), TimeInput::Bare(NaiveTime::from_hms_opt(7, 5, 0).unwrap()));
        assert_eq!(parse_time("2020-06-16 16:05").unwrap(), TimeInput::Exact(local(2020, 6, 16, 16, 5, 0)));
    }

    #[test]
    fn test_time_yesterday() {
        let yesterday = |time| (Local::now().date_naive() - Duration::days(1)).and_time(time).and_local_timezone(Local).unwrap().with_timezone(&Utc);

        for (string, time) in &[("yesterday at 12:30", NaiveTime::from_hms_opt(12, 30, 0).unwrap()), ("yesterday  at 09:05:07", NaiveTime::from_hms_opt(9, 5, 7).unwrap())] {
            let before = yesterday(*time);
            let actual = parse_time(string).unwrap();
            let after = yesterday(*time);

            assert!(actual == TimeInput::Exact(before) || actual == TimeInput::Exact(after), "{}", string);
        }
    }

    #[test]
    fn test_time_input_on() {
        let date = NaiveDate::from_ymd_opt(2020, 6, 16).unwrap();

        assert_eq!(parse_time("16:05").unwrap().on(date).unwrap(), local(2020, 6, 16, 16, 5, 0));
        assert_eq!(parse_time("2020-01-02 16:05").unwrap().on(date).unwrap(), local(2020, 1, 2, 16, 5, 0));
    }

    #[test]
    fn test_huge_numbers() {
        for string in &["999999 years ago", "in 999999 years", "9999999999999999 seconds ago", "9223372036854775807 weeks ago"] {
            let error = parse_time(string).unwrap_err().to_string();
            assert!(error.contains("Value must be a valid positive number."), "{}: {}", string, error);
        }

        for string in &["9999999999999:00:00:00", "9223372036854775807:0:0:0:0", "9223372036854775807:00:00", "999999 years", "9223372036854775807 weeks"] {
            assert!(parse_duration(string).is_err(), "{}", string);
        }

        assert!(parse_duration("9999999999999:00:00:00").unwrap_err().to_string().contains("Value must be a valid positive number."));
        assert!(parse_time("99999 years ago").is_ok());
        assert_eq!(duration("99999 years"), 99_999 * 31_536_000);
    }

    #[test]
    fn test_datetime_surrounding_and_double_spaces() {
        assert_eq!(parse_time_today("  2020-06-16  16:05:32 ").unwrap(), local(2020, 6, 16, 16, 5, 32));
        assert_relative("2  weeks  ago", -1_209_600);
    }

    #[test]
    fn test_datetime_now() {
        assert_relative("now", 0);
    }

    #[test]
    fn test_datetime_relative_units() {
        for (singular, plural, factor) in UNITS {
            assert_relative(&format!("1 {} ago", singular), -factor);
            assert_relative(&format!("3 {} ago", plural), -3 * factor);
            assert_relative(&format!("in 1 {}", singular), *factor);
            assert_relative(&format!("in 3 {}", plural), 3 * factor);
        }
    }

    #[test]
    fn test_datetime_number_must_be_positive() {
        for string in &["0 days ago", "-1 days ago", "in 0 days", "in -1 days", "x days ago", "in x days", "1.5 hours ago"] {
            let error = parse_time_today(string).unwrap_err();

            assert!(error.partial_match, "{}", string);
            assert!(error.to_string().contains("Value must be a valid positive number."), "{}", string);
        }
    }

    #[test]
    fn test_datetime_invalid() {
        for string in &["", " ", "yesterday", "yesterday at", "yesterday at 25:00", "yesterday at noon", "2 weeks", "in 2", "ago", "2 weeks ago now", "2 fortnights ago", "2 weeks before",
                        "25:00:00", "16:60:00", "24:00", "16:60", "16:", "16", "+99999-01-01 00:00", "2020-13-01 00:00:00", "2020-02-30 00:00:00", "2020-06-16"] {
            let error = parse_time_today(string).unwrap_err();

            assert!(error.to_string().contains("Valid formats include:"), "{}", string);
        }
    }

    fn duration(string: &str) -> i64 {
        parse_duration(string).unwrap_or_else(|e| panic!("{}: {}", string, e)).num_seconds()
    }

    #[test]
    fn test_duration_segments() {
        assert_eq!(duration("00:00"), 0);
        assert_eq!(duration("00:45"), 45);
        assert_eq!(duration("5:3"), 303);
        assert_eq!(duration("30:15"), 1815);
        assert_eq!(duration("02:30:15"), 9015);
        assert_eq!(duration("03:02:30:15"), 268_215);
        assert_eq!(duration("01:03:02:30:15"), 873_015);
    }

    #[test]
    fn test_duration_segment_limits() {
        assert_eq!(duration("59:59"), 3599);
        assert_eq!(duration("23:59:59"), 86_399);
        // There is no limit to the number of days and weeks.
        assert_eq!(duration("10:00:00:00"), 864_000);
        assert_eq!(duration("100:00:00:00:00"), 60_480_000);

        for (string, limit) in &[("00:60", 60), ("60:00", 60), ("24:00:00", 24)] {
            let error = parse_duration(string).unwrap_err();

            assert!(error.partial_match);
            assert!(error.to_string().contains(&format!("under {}.", limit)), "{}", error);
        }
    }

    #[test]
    fn test_duration_invalid_segments() {
        for string in &["00:-1", "-1:00", "a:00", "00:a", ":", "1::00", ":30", "1:0:0:0:0:0", "x:0:0:0:0", "-1:0:0:0:0"] {
            assert!(parse_duration(string).is_err(), "{}", string);
        }

        assert!(parse_duration("x:0:0:0:0").unwrap_err().to_string().contains("\"x\". Value must be a valid positive number."));
    }

    #[test]
    fn test_duration_units() {
        for (singular, plural, factor) in UNITS {
            assert_eq!(duration(&format!("1 {}", singular)), *factor);
            assert_eq!(duration(&format!("90 {}", plural)), 90 * factor);
        }
    }

    #[test]
    fn test_duration_invalid() {
        for string in &["", "30", "minutes", "x minutes", "5 fortnights", "5 minutes ago", "in 5 minutes", "1.5 hours"] {
            let error = parse_duration(string).unwrap_err();

            assert!(error.to_string().contains("Value must be a valid duration"), "{}", string);
        }
    }
}
