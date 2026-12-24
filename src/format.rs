use chrono::{DateTime, Duration, Local, NaiveDate, Utc};
use colored::{ColoredString, Colorize};
use ratatui::text::Span;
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
    datetime.with_timezone(&Local).date_naive()
}

pub fn date(date: NaiveDate) -> ColoredString {
    let today = Local::now().date_naive();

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

    let today = Local::now().date_naive();
    let datetime = datetime.with_timezone(&Local);

    let delayed_format = if datetime.date_naive() == today {
        datetime.format(FORMAT_DATETIME_TODAY)
    } else if datetime.date_naive() == (today - Duration::days(1)) {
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
    format!("{} {}", count, if *count == 1 { "entry" } else { "entries" }).bright_magenta()
}

/// Formats the entry for use in a sentence.
pub fn entry(entry: &Entry) -> String {
    let duration = duration(&entry.duration(), &TimePeriod::Days);

    format!("{} from {} to {} ({})",
        join(&names_and_tags(entry)),
        time(&entry.from),
        end(entry),
        duration
    )
}

/// Formats a complete or incomplete entry for use in a sentence.
pub fn any_entry(entry: &Entry) -> String {
    if entry.is_incomplete() {
        format!("incomplete entry started {}", datetime(&entry.from))
    } else {
        format!("entry {}", self::entry(entry))
    }
}

/// Formats a sentence that says how an entry was updated, and by how much its duration changed.
pub fn updated(entry: &Entry, previous: &Entry) -> String {
    let difference = entry.duration() - previous.duration();
    // When negative, we don't add a sign because duration() already adds one for us.
    let sign = if difference.num_seconds().is_negative() { "" } else { "+" };
    let difference = format!("[{}{}]", sign, duration(&difference, &TimePeriod::Days).clear()).bright_magenta();

    format!("Updated {} {}.", any_entry(entry), difference)
}

/// The width of the column with activity and project.
const ACTIVITY_WIDTH: usize = 38;
/// The width of a duration in brackets, as in "(00h 10m 00s)".
const DURATION_WIDTH: usize = 13;
/// The width of "00:00:00 to 00:00:00 ". It is wider if the end has a date.
const TIMES_WIDTH: usize = 21;

/// Formats the entry as a row of a list, as differently colored parts.
pub fn entry_row(entry: &Entry) -> Vec<ColoredString> {
    let names = names(entry);
    let names_width = parts_width(&names);
    // The activity and project end in the same column, even if the times or the duration are wider.
    let padding = |width: usize| {
        let end = TIMES_WIDTH + DURATION_WIDTH + 1 + ACTIVITY_WIDTH;
        plain(&" ".repeat(end.saturating_sub(width + names_width).max(1)))
    };
    let start = time(&entry.from);

    if entry.is_incomplete() {
        let gap = " ".repeat(TIMES_WIDTH - start.chars().count());
        let mut row = vec![start, plain(&gap), "incomplete".bright_magenta()];

        if names_width > 0 || !entry.tags.is_empty() {
            row.push(plain(&" ".repeat(DURATION_WIDTH - "incomplete".len())));
            row.push(padding(TIMES_WIDTH + DURATION_WIDTH));
            row.extend(names_and_tags(entry));
        }

        return row;
    }

    let duration = duration_full(&entry.duration(), &TimePeriod::Hours);
    let mut row = vec![start, plain(" to "), end(entry), plain(" ("), duration, plain(")")];
    row.push(padding(parts_width(&row)));
    row.extend(names_and_tags(entry));

    row
}

/// Formats the entries as a list with a heading for each day. The last day comes first,
/// but the entries of a day keep their order.
pub fn entry_list(entries: &[&Entry], has_comments: bool) -> String {
    let mut text = String::new();

    for (day, entries) in by_day(entries) {
        text += &format!("{}\n\n", date(day));

        for entry in entries {
            text += &format!("    {}\n", join(&entry_row(entry)));

            if has_comments && !entry.comment.is_empty() {
                for line in entry.comment.lines() {
                    text += &format!("      {}\n", line.bright_cyan());
                }
            }
        }

        text += "\n";
    }

    text
}

/// Groups the entries, which must be sorted by their start, by the date on which they start.
/// The last day comes first, but the entries of a day keep their order.
pub fn by_day<'a>(entries: &[&'a Entry]) -> Vec<(NaiveDate, Vec<&'a Entry>)> {
    let mut days: Vec<(NaiveDate, Vec<&Entry>)> = Vec::new();

    for entry in entries {
        let day = local_date(&entry.from);

        match days.last_mut() {
            Some((last, entries)) if *last == day => entries.push(entry),
            _ => days.push((day, vec![entry]))
        }
    }

    days.reverse();
    days
}

/// Formats the end of the entry, with the date only if it isn't that of the start.
fn end(entry: &Entry) -> ColoredString {
    if local_date(&entry.from) == local_date(&entry.to) { time(&entry.to) } else { datetime_short(&entry.to) }
}

fn names(entry: &Entry) -> Vec<ColoredString> {
    if entry.project.is_empty() {
        vec![entry.activity.cyan()]
    } else {
        vec![entry.activity.cyan(), plain(":"), entry.project.bright_red()]
    }
}

fn names_and_tags(entry: &Entry) -> Vec<ColoredString> {
    let mut parts = names(entry);

    for tag in &entry.tags {
        parts.push(plain(" "));
        parts.push((String::from("+") + tag).bright_yellow());
    }

    parts
}

fn plain(string: &str) -> ColoredString {
    ColoredString::from(string)
}

/// Joins differently colored parts to one text.
pub fn join(parts: &[ColoredString]) -> String {
    parts.iter().map(ToString::to_string).collect()
}

/// Gets the number of columns that the parts take together, without the codes for their colors.
/// Some characters, such as Japanese ones, take two.
pub fn parts_width(parts: &[ColoredString]) -> usize {
    parts.iter().map(|part| Span::raw(&**part).width()).sum()
}

#[cfg(test)]
mod test {
    use chrono::TimeZone;
    use super::*;

    fn uncolored(string: &ColoredString) -> String {
        colored::control::set_override(false);
        string.to_string()
    }

    fn short(seconds: i64, period: &TimePeriod) -> String {
        uncolored(&duration(&Duration::seconds(seconds), period))
    }

    fn full(seconds: i64, period: &TimePeriod) -> String {
        uncolored(&duration_full(&Duration::seconds(seconds), period))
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
        assert_eq!(uncolored(&count(&0)), "0 entries");
        assert_eq!(uncolored(&count(&1)), "1 entry");
        assert_eq!(uncolored(&count(&3000)), "3000 entries");
    }

    #[test]
    fn test_datetime_unset() {
        assert_eq!(uncolored(&datetime(&DateTime::UNIX_EPOCH)), "the beginning of time");
    }

    #[test]
    fn test_datetime_is_local() {
        let date = Local.with_ymd_and_hms(2020, 6, 3, 9, 5, 7).unwrap().with_timezone(&Utc);

        assert_eq!(uncolored(&time(&date)), "09:05:07");
        assert_eq!(uncolored(&datetime_short(&date)), "2020-06-03 09:05:07");
        assert_eq!(uncolored(&datetime(&date)), "Wednesday, 03 June 2020 at 09:05:07");
    }

    fn new_entry(from: DateTime<Local>, seconds: i64, core: &str) -> Entry {
        let core: crate::entries::EntryCore = core.parse().unwrap();

        Entry {
            from: from.with_timezone(&Utc),
            to: (from + Duration::seconds(seconds)).with_timezone(&Utc),
            activity: core.activity,
            project: core.project,
            tags: core.tags,
            ..Entry::new()
        }
    }

    fn row(entry: &Entry) -> String {
        entry_row(entry).iter().map(|part| part.to_string()).collect()
    }

    #[test]
    fn test_entry_row() {
        colored::control::set_override(false);
        let from = Local.with_ymd_and_hms(2020, 6, 3, 8, 58, 12).unwrap();

        // As in the approved mockup
        for (seconds, core, expected) in &[
            (5608, "work:quarterly planning +meeting +remote", "08:58:12 to 10:31:40 (01h 33m 28s)                work:quarterly planning +meeting +remote"),
            (5608, "coding:dlog +rust +tests", "08:58:12 to 10:31:40 (01h 33m 28s)                            coding:dlog +rust +tests"),
            (5608, "lunch", "08:58:12 to 10:31:40 (01h 33m 28s)                                  lunch"),
            // Each of these characters takes two columns.
            (5608, "日本語:学 +tag", "08:58:12 to 10:31:40 (01h 33m 28s)                              日本語:学 +tag"),
            // The date takes its place from the gap.
            (60_000, "reading:book +tag", "08:58:12 to 2020-06-04 01:38:12 (16h 40m 00s)                reading:book +tag"),
            (60_000, "reading:the count of monte cristo", "08:58:12 to 2020-06-04 01:38:12 (16h 40m 00s) reading:the count of monte cristo"),
            (360_000, "lunch", "08:58:12 to 2020-06-07 12:58:12 (100h 00m 00s)                      lunch"),
            (5608, "an activity that is much longer than the column +tag", "08:58:12 to 10:31:40 (01h 33m 28s) an activity that is much longer than the column +tag")
        ] {
            assert_eq!(row(&new_entry(from, *seconds, core)), *expected);
        }
    }

    #[test]
    fn test_incomplete_entry_row() {
        colored::control::set_override(false);
        let from = Local.with_ymd_and_hms(2020, 6, 3, 17, 20, 3).unwrap();
        let mut entry = Entry { to: DateTime::UNIX_EPOCH, ..new_entry(from, 0, "") };
        assert_eq!(row(&entry), "17:20:03             incomplete");

        entry.activity = String::from("lunch");
        entry.tags = vec![String::from("tag")];
        assert_eq!(row(&entry), "17:20:03             incomplete                                     lunch +tag");
    }

    #[test]
    fn test_by_day() {
        let entry = |day, hour| new_entry(Local.with_ymd_and_hms(2020, 6, day, hour, 0, 0).unwrap(), 60, "a");
        let entries = [entry(1, 23), entry(2, 0), entry(2, 23), entry(4, 5)];
        let days = by_day(&entries.iter().collect::<Vec<_>>());

        assert_eq!(days, vec![
            (NaiveDate::from_ymd_opt(2020, 6, 4).unwrap(), vec![&entries[3]]),
            (NaiveDate::from_ymd_opt(2020, 6, 2).unwrap(), vec![&entries[1], &entries[2]]),
            (NaiveDate::from_ymd_opt(2020, 6, 1).unwrap(), vec![&entries[0]])
        ]);
        assert!(by_day(&[]).is_empty());
    }
}
