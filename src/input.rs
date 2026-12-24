use chrono::{DateTime, Duration, Local, NaiveTime, TimeZone, Timelike, Utc};

use crate::errors;

/// Attempts to parse a datetime string into a `DateTime<Utc>`.
pub fn parse_datetime(string: &str) -> Result<DateTime<Utc>, errors::InvalidFormatError> {
    let trimmed = string.trim().replace("  ", " ");

    DateTime::parse_from_rfc2822(&trimmed)
        .or_else(|_| DateTime::parse_from_rfc3339(&trimmed))
        .ok()
        .and_then(|x| { x.with_nanosecond(0) })
        .map(|x| { x.with_timezone(&Local) })
        .or_else(|| Local.datetime_from_str(&trimmed, "%Y-%m-%d %H:%M:%S").ok())
        .or_else(|| NaiveTime::parse_from_str(&trimmed, "%H:%M:%S").ok().and_then(|x| { Local::today().and_time(x) }))
        .map(|x| { x.with_timezone(&Utc)})
        .ok_or(())
        .or_else(|_| parse_temporal_expression(&trimmed))
        .map_err(|e| {
            if e.partial_match { e } else {
                errors::InvalidFormatError::datetime(&trimmed)
            }
        })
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
    // You can also say "now".
    if string == "now" {
        return Ok(Utc::now());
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

    let duration = Duration::seconds(number * factor);

    if future {
        Ok(Utc::now() + duration)
    } else {
        Ok(Utc::now() - duration)
    }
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
                    return Ok(Duration::seconds(number * factor));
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
                    seconds += if i == 0 { number } else { number * DURATION_SEGMENTS[0..i].iter().product::<i64>() };
                    i += 1;
                    continue;
                }
            }

            return Err(errors::InvalidFormatError::invalid_number_with_bounds(number, DURATION_SEGMENTS[i]));
        }

        return Err(errors::InvalidFormatError::duration(string));
    }

    Ok(Duration::seconds(seconds))
}

#[cfg(test)]
mod test {
    use super::*;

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
        Local.ymd(year, month, day).and_hms(hour, minute, second).with_timezone(&Utc)
    }

    /// Asserts that the string is parsed as a point in time the given
    /// number of seconds away from now.
    fn assert_relative(string: &str, seconds: i64) {
        let before = Utc::now() + Duration::seconds(seconds);
        let actual = parse_datetime(string).unwrap_or_else(|e| panic!("{}: {}", string, e));
        let after = Utc::now() + Duration::seconds(seconds);

        assert!(before <= actual && actual <= after, "{} was parsed as {}", string, actual);
    }

    #[test]
    fn test_datetime_rfc_2822() {
        assert_eq!(parse_datetime("Thu, 16 Jul 2020 16:05:32 +0100").unwrap(), Utc.ymd(2020, 7, 16).and_hms(15, 5, 32));
    }

    #[test]
    fn test_datetime_rfc_3339() {
        assert_eq!(parse_datetime("2020-06-16T16:05:32+01:00").unwrap(), Utc.ymd(2020, 6, 16).and_hms(15, 5, 32));
        assert_eq!(parse_datetime("2020-06-16T16:05:32Z").unwrap(), Utc.ymd(2020, 6, 16).and_hms(16, 5, 32));
    }

    #[test]
    fn test_datetime_drops_fractions_of_a_second() {
        assert_eq!(parse_datetime("2020-06-16T16:05:32.750Z").unwrap(), Utc.ymd(2020, 6, 16).and_hms(16, 5, 32));
    }

    #[test]
    fn test_datetime_date_and_time_is_local() {
        assert_eq!(parse_datetime("2020-06-16 16:05:32").unwrap(), local(2020, 6, 16, 16, 5, 32));
    }

    #[test]
    fn test_datetime_time_is_today() {
        let time = NaiveTime::from_hms(16, 5, 32);
        let before = Local::today().and_time(time).unwrap();
        let actual = parse_datetime("16:05:32").unwrap();
        let after = Local::today().and_time(time).unwrap();

        assert!(actual == before || actual == after);
    }

    #[test]
    fn test_datetime_surrounding_and_double_spaces() {
        assert_eq!(parse_datetime("  2020-06-16  16:05:32 ").unwrap(), local(2020, 6, 16, 16, 5, 32));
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
            let error = parse_datetime(string).unwrap_err();

            assert!(error.partial_match, "{}", string);
            assert!(error.to_string().contains("Value must be a valid positive number."), "{}", string);
        }
    }

    #[test]
    fn test_datetime_invalid() {
        for string in &["", " ", "yesterday", "2 weeks", "in 2", "ago", "2 weeks ago now", "2 fortnights ago", "2 weeks before",
                        "25:00:00", "16:60:00", "2020-13-01 00:00:00", "2020-02-30 00:00:00", "2020-06-16"] {
            let error = parse_datetime(string).unwrap_err();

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
        for string in &["00:-1", "-1:00", "a:00", "00:a", ":", "1::00", ":30", "1:0:0:0:0:0"] {
            assert!(parse_duration(string).is_err(), "{}", string);
        }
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
