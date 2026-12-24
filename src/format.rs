use chrono::{DateTime, Duration, Local, NaiveDate, Utc};
use colored::{ColoredString, Colorize};
use crate::entries::Entry;

const FORMAT_DATE_TODAY: &str = "%A, %d %B %Y (today)";
const FORMAT_DATE_YESTERDAY: &str = "%A, %d %B %Y (yesterday)";
const FORMAT_DATE: &str = "%A, %d %B %Y";
const FORMAT_DATETIME_TODAY: &str = "today at %H:%M:%S";
const FORMAT_DATETIME_YESTERDAY: &str = "yesterday at %H:%M:%S";
const FORMAT_DATETIME: &str = "%A, %d %B %Y at %H:%M:%S";
const FORMAT_DATETIME_SHORT: &str = "%Y-%m-%d %H:%M:%S";
const FORMAT_TIME: &str = "%H:%M:%S";

pub fn time(date: &DateTime<Utc>) -> ColoredString {
    date.with_timezone(&Local).format(FORMAT_TIME).to_string().magenta()
}

pub fn datetime_short(date: &DateTime<Utc>) -> ColoredString {
    date.with_timezone(&Local).format(FORMAT_DATETIME_SHORT).to_string().magenta()
}

/// Gets the date in the user's time zone.
pub fn local_date(datetime: &DateTime<Utc>) -> NaiveDate {
    datetime.with_timezone(&Local).date().naive_local()
}

pub fn date(date: NaiveDate) -> ColoredString {
    let today = Local::today().naive_local();

    let delayed_format = if date == today {
        date.format(FORMAT_DATE_TODAY)
    } else if date == (today - Duration::days(1)) {
        date.format(FORMAT_DATE_YESTERDAY)
    } else {
        date.format(FORMAT_DATE)
    };

    delayed_format.to_string().replace(" 0", " ").green()
}

pub fn datetime(datetime: &DateTime<Utc>) -> ColoredString {
    if datetime.timestamp() == 0 {
        return "the beginning of time".magenta();
    }

    let today = Local::today();
    let datetime = datetime.with_timezone(&Local);

    let delayed_format = if datetime.date() == today {
        datetime.format(FORMAT_DATETIME_TODAY)
    } else if datetime.date() == (today - Duration::days(1)) {
        datetime.format(FORMAT_DATETIME_YESTERDAY)
    } else {
        datetime.format(FORMAT_DATETIME)
    };

    delayed_format.to_string().magenta()
}

#[derive(PartialEq, PartialOrd)]
pub enum TimePeriod {
    Days = 3,
    Hours = 2,
    Minutes = 1,
    Seconds = 0
}

/// Formats the duration into a ColoredString.
/// largest_period defines the last displayed duration unit.
/// For instance, if largest_period is `Hours` and the duration
/// encompasses 3 days, the string will be "72h 00m 00s".
pub fn duration(duration: &Duration, largest_period: &TimePeriod) -> ColoredString {
    base_duration(&duration, &largest_period, false)
}

/// Formats the duration into a ColoredString.
/// largest_period defines the last displayed duration unit,
/// regardless of whether or not it is empty. For instance,
/// if largest_period is `Hours` and the duration encompasses
/// only 27 minutes, the string will still be "00h 27m 00s".
pub fn duration_full(duration: &Duration, largest_period: &TimePeriod) -> ColoredString {
    base_duration(&duration, &largest_period, true)
}

fn base_duration(duration: &Duration, largest_period: &TimePeriod, print_empty: bool) -> ColoredString {
    let days = duration.num_days().abs();
    let hours = if largest_period == &TimePeriod::Hours { duration.num_hours().abs() } else { duration.num_hours().abs() % 24 };
    let minutes = if largest_period == &TimePeriod::Minutes { duration.num_minutes().abs() } else { duration.num_minutes().abs() % 60 };
    let seconds = if largest_period == &TimePeriod::Seconds { duration.num_seconds().abs() } else { duration.num_seconds().abs() % 60 };
    let sign = if duration.num_seconds().is_negative() { "-" } else { "" };

    let string = if (days != 0 || print_empty) && largest_period >= &TimePeriod::Days {
        format!("{}{:0>2}d {:0>2}h {:0>2}m {:0>2}s", sign, days, hours, minutes, seconds)
    } else if (hours != 0 || print_empty) && largest_period >= &TimePeriod::Hours {
        format!("{}{:0>2}h {:0>2}m {:0>2}s", sign, hours, minutes, seconds)
    } else if (minutes != 0 || print_empty) && largest_period >= &TimePeriod::Minutes {
        format!("{}{:0>2}m {:0>2}s", sign, minutes, seconds)
    } else {
        format!("{}{:0>2}s", sign, seconds)
    };

    string.bright_magenta()
}

/// Formats the u32 into a count string suffixed with "entries".
pub fn count(count: &u32) -> ColoredString {
    format!("{} entries", &count).bright_magenta()
}

/// Formats the entry for use in a sentence.
pub fn entry(entry: &Entry) -> String {
    let duration = duration(&entry.duration(), &TimePeriod::Days);

    let tags = if entry.tags.is_empty() {
        String::new()
    } else {
        format!(" {}", entry.tags.iter().map(|tag| (String::from("+") + tag).bright_yellow().to_string()).collect::<Vec<String>>().join(" "))
    };

    format!("{}{} from {} to {} ({})",
        activity_project(entry),
        tags,
        time(&entry.from),
        if local_date(&entry.from) == local_date(&entry.to) { time(&entry.to) } else { datetime_short(&entry.to) },
        duration
    )
}

const ACTIVITY_LENGTH: usize = 56;

/// Formats the entry for use as part of a table.
pub fn entry_row(entry: &Entry) -> String {
    let duration = duration_full(&entry.duration(), &TimePeriod::Hours);

    let tags = if entry.tags.is_empty() {
        String::new()
    } else {
        format!("[{}]", entry.tags.iter().map(|tag| tag.bright_yellow().to_string()).collect::<Vec<String>>().join(", "))
    };

    let activity_length = if entry.project.is_empty() {
        // We have to subtract exactly 9 here for the output
        // to be properly aligned with rows that have empty projects.
        // There is probably a good reason why, but I don't know what it is.
        ACTIVITY_LENGTH - 9
    } else {
        ACTIVITY_LENGTH
    };

    format!("{} to {} ({}) {:>width$}  {}",
        time(&entry.from),
        if local_date(&entry.from) == local_date(&entry.to) { time(&entry.to) } else { datetime_short(&entry.to) },
        duration,
        activity_project(entry),
        tags,
        width = activity_length
    )
}

fn activity_project(entry: &Entry) -> String {
    if entry.project.is_empty() {
        entry.activity.cyan().to_string()
    } else {
        format!("{}:{}", entry.activity.cyan(), entry.project.bright_red())
    }
}

#[cfg(test)]
mod test {
    use chrono::TimeZone;
    use super::*;

    fn plain(string: &ColoredString) -> String {
        colored::control::set_override(false);
        string.to_string()
    }

    fn short(seconds: i64, period: &TimePeriod) -> String {
        plain(&duration(&Duration::seconds(seconds), period))
    }

    fn full(seconds: i64, period: &TimePeriod) -> String {
        plain(&duration_full(&Duration::seconds(seconds), period))
    }

    #[test]
    fn test_duration_days() {
        assert_eq!(short(0, &TimePeriod::Days), "00s");
        assert_eq!(short(59, &TimePeriod::Days), "59s");
        assert_eq!(short(60, &TimePeriod::Days), "01m 00s");
        assert_eq!(short(3599, &TimePeriod::Days), "59m 59s");
        assert_eq!(short(3600, &TimePeriod::Days), "01h 00m 00s");
        assert_eq!(short(86_399, &TimePeriod::Days), "23h 59m 59s");
        assert_eq!(short(86_400, &TimePeriod::Days), "01d 00h 00m 00s");
        assert_eq!(short(100 * 86_400 + 3661, &TimePeriod::Days), "100d 01h 01m 01s");
    }

    #[test]
    fn test_duration_hours() {
        assert_eq!(short(59, &TimePeriod::Hours), "59s");
        assert_eq!(short(60, &TimePeriod::Hours), "01m 00s");
        assert_eq!(short(86_400, &TimePeriod::Hours), "24h 00m 00s");
        assert_eq!(short(132 * 3600, &TimePeriod::Hours), "132h 00m 00s");
    }

    #[test]
    fn test_duration_minutes() {
        assert_eq!(short(59, &TimePeriod::Minutes), "59s");
        assert_eq!(short(7265, &TimePeriod::Minutes), "121m 05s");
    }

    #[test]
    fn test_duration_seconds() {
        assert_eq!(short(5, &TimePeriod::Seconds), "05s");
        assert_eq!(short(3600, &TimePeriod::Seconds), "3600s");
    }

    #[test]
    fn test_duration_negative() {
        assert_eq!(short(-5, &TimePeriod::Days), "-05s");
        assert_eq!(short(-90, &TimePeriod::Days), "-01m 30s");
        assert_eq!(short(-3600, &TimePeriod::Days), "-01h 00m 00s");
        assert_eq!(short(-90_061, &TimePeriod::Days), "-01d 01h 01m 01s");
        assert_eq!(short(-90_061, &TimePeriod::Hours), "-25h 01m 01s");
        assert_eq!(full(-90, &TimePeriod::Hours), "-00h 01m 30s");
    }

    #[test]
    fn test_duration_full() {
        assert_eq!(full(0, &TimePeriod::Days), "00d 00h 00m 00s");
        assert_eq!(full(86_400, &TimePeriod::Days), "01d 00h 00m 00s");
        assert_eq!(full(27 * 60, &TimePeriod::Hours), "00h 27m 00s");
        assert_eq!(full(86_400, &TimePeriod::Hours), "24h 00m 00s");
        assert_eq!(full(59, &TimePeriod::Minutes), "00m 59s");
        assert_eq!(full(59, &TimePeriod::Seconds), "59s");
    }

    #[test]
    fn test_count() {
        assert_eq!(plain(&count(&0)), "0 entries");
        assert_eq!(plain(&count(&3000)), "3000 entries");
    }

    #[test]
    fn test_datetime_unset() {
        assert_eq!(plain(&datetime(&Utc.timestamp(0, 0))), "the beginning of time");
    }

    #[test]
    fn test_datetime_is_local() {
        let date = Local.ymd(2020, 6, 3).and_hms(9, 5, 7).with_timezone(&Utc);

        assert_eq!(plain(&time(&date)), "09:05:07");
        assert_eq!(plain(&datetime_short(&date)), "2020-06-03 09:05:07");
        assert_eq!(plain(&datetime(&date)), "Wednesday, 03 June 2020 at 09:05:07");
    }
}
