use chrono::{DateTime, Duration, Utc};
use clap::Args;
use colored::Colorize;
use super::Subcommand;
use crate::{cli_error::CliError, entries::{Entry, EntryCore}, files, format, input::parse_datetime, input::parse_duration, operations::{self, FillRequest, Filled}};

/// Fills the time between the last time entry and now with a new time entry.
#[derive(Args, Debug)]
pub struct Fill {
    /// A date-time, time, or temporal expression when the entry started.
    #[arg(short = 'f', long, value_parser = parse_datetime)]
    from: Option<DateTime<Utc>>,
    /// A date-time, time, or temporal expression when the entry stopped.
    #[arg(short = 't', long, value_parser = parse_datetime)]
    to: Option<DateTime<Utc>>,
    /// A duration to say how long the entry lasted from start.
    #[arg(short = 'd', long, value_parser = parse_duration)]
    duration: Option<Duration>,
    /// A comment to be added to the entry.
    #[arg(short = 'm', long)]
    message: Option<String>,
    /// Updates the last entry instead of adding a new one.
    #[arg(short = 'u', long)]
    update: bool,
    /// Adds a new entry regardless of whether the entry is identical
    /// to the last one.
    #[arg(short = 'n', long)]
    new: bool,
    /// A mandatory activity optionally followed by a project and tags
    /// in the format of <activity>[:<project>] [+<tag>...].
    ///
    /// All components (the activity, project, and tags) can have
    /// spaces in-between them.
    activity_project_tags: Vec<String>
}

impl Subcommand for Fill {
    fn run(&self) -> Result<(), CliError> {
        let mut filled = None;

        files::store()?.change(|entries| {
            filled = Some(self.fill(entries)?);
            Ok::<_, CliError>(())
        })?;

        if let Some(Filled { entry, previous }) = filled {
            if let Some(previous) = previous {
                let duration = entry.duration() - previous.duration();
                // When negative, we don't add a sign because format::duration()
                // already adds one for us.
                let sign = if duration.num_seconds().is_negative() { "" } else { "+" };
                println!("Updated entry {} {}.", format::entry(&entry), format!("[{}{}]", sign, format::duration(&duration, &format::TimePeriod::Days).clear()).bright_magenta());
            } else {
                println!("Filled entry {}.", format::entry(&entry));
            }
        }

        Ok(())
    }
}

fn get_canonical_to(from: &DateTime<Utc>, to: DateTime<Utc>) -> DateTime<Utc> {
    if from.date() < to.date() {
        // Interprets the given `to` as belonging to the previous
        // day if it the time is past midnight
        let previous_day_time = to - Duration::days(1);

        if *from < previous_day_time {
            return previous_day_time;
        }
    }

    to
}

impl Fill {
    fn fill(&self, entries: &mut Vec<Entry>) -> Result<Filled, CliError> {
        if self.duration.is_some() && self.from.is_some() && self.to.is_some() {
            return Err(CliError::usage("Only two of the three arguments duration, from, and to can be used."));
        }

        let entry_core = self.activity_project_tags.join(" ").parse::<EntryCore>().unwrap();
        let has_activity = self.update || entries.last().map_or(false, |last| last.is_incomplete() && !last.activity.is_empty());

        if entry_core.activity.is_empty() && !has_activity {
            return Err(CliError::usage("Please specify at least an activity."));
        }

        let mut request = FillRequest {
            from: self.from,
            to: None,
            activity: entry_core.activity,
            project: entry_core.project,
            tags: entry_core.tags,
            comment: self.message.clone(),
            is_update: self.update,
            is_new: self.new
        };

        let from = request.start(entries)?;
        request.to = self.to.map(|to| get_canonical_to(&from, to));

        if let Some(duration) = self.duration {
            if let Some(to) = request.to {
                request.from = Some(to - duration);
            } else {
                request.to = Some(from + duration);
            }
        }

        Ok(operations::fill(entries, &request)?)
    }
}

#[cfg(test)]
mod test {
    use chrono::Timelike;
    use super::*;

    const HOUR: i64 = 3600;

    fn now() -> DateTime<Utc> {
        Utc::now().with_nanosecond(0).unwrap()
    }

    fn new_fill(activity_project_tags: &str) -> Fill {
        Fill {
            from: None,
            to: None,
            duration: None,
            message: None,
            update: false,
            new: false,
            activity_project_tags: activity_project_tags.split_whitespace().map(ToOwned::to_owned).collect()
        }
    }

    /// A complete entry that lasted from three hours to two hours ago.
    fn last_entry() -> Entry {
        Entry {
            from: now() - Duration::seconds(3 * HOUR),
            to: now() - Duration::seconds(2 * HOUR),
            activity: String::from("coding"),
            project: String::from("dlog"),
            tags: vec![String::from("rust")],
            comment: String::from("comment")
        }
    }

    /// Fills an entry after the given one.
    fn fill_after(last: &Entry, fill: &Fill) -> Result<Entry, CliError> {
        fill.fill(&mut vec![last.clone()]).map(|filled| filled.entry)
    }

    fn incomplete_entry() -> Entry {
        let mut entry = Entry::new();
        entry.from = now() - Duration::seconds(HOUR);
        entry
    }

    /// Asserts that the entry ended when it was parsed.
    fn assert_ends_now(entry: &Entry) {
        assert!((now() - entry.to).num_seconds() <= 1, "{:?}", entry);
    }

    #[test]
    fn test_starts_at_end_of_last_entry() {
        let last = last_entry();
        let entry = fill_after(&last, &new_fill("reading:book +fun")).unwrap();

        assert_eq!(entry.from, last.to);
        assert_ends_now(&entry);
        assert_eq!(entry.activity, "reading");
        assert_eq!(entry.project, "book");
        assert_eq!(entry.tags, vec!["fun"]);
        assert_eq!(entry.comment, "");
    }

    #[test]
    fn test_message() {
        let mut fill = new_fill("reading");
        fill.message = Some(String::from("a comment"));

        assert_eq!(fill_after(&last_entry(), &fill).unwrap().comment, "a comment");
    }

    #[test]
    fn test_from() {
        let mut fill = new_fill("reading");
        fill.from = Some(now() - Duration::seconds(HOUR));
        let entry = fill_after(&last_entry(), &fill).unwrap();

        assert_eq!(entry.from, fill.from.unwrap());
        assert_ends_now(&entry);
    }

    #[test]
    fn test_to() {
        let last = last_entry();
        let mut fill = new_fill("reading");
        fill.to = Some(now() - Duration::seconds(HOUR));
        let entry = fill_after(&last, &fill).unwrap();

        assert_eq!(entry.from, last.to);
        assert_eq!(entry.to, fill.to.unwrap());
    }

    #[test]
    fn test_from_and_to() {
        let mut fill = new_fill("reading");
        fill.from = Some(now() - Duration::seconds(HOUR));
        fill.to = Some(now() - Duration::seconds(60));
        let entry = fill_after(&last_entry(), &fill).unwrap();

        assert_eq!(entry.from, fill.from.unwrap());
        assert_eq!(entry.to, fill.to.unwrap());
    }

    #[test]
    fn test_duration() {
        let last = last_entry();
        let mut fill = new_fill("reading");
        fill.duration = Some(Duration::minutes(10));
        let entry = fill_after(&last, &fill).unwrap();

        assert_eq!(entry.from, last.to);
        assert_eq!(entry.to, last.to + Duration::minutes(10));
    }

    #[test]
    fn test_duration_and_from() {
        let mut fill = new_fill("reading");
        fill.from = Some(now() - Duration::seconds(HOUR));
        fill.duration = Some(Duration::minutes(10));
        let entry = fill_after(&last_entry(), &fill).unwrap();

        assert_eq!(entry.from, fill.from.unwrap());
        assert_eq!(entry.to, fill.from.unwrap() + Duration::minutes(10));
    }

    #[test]
    fn test_duration_and_to() {
        let mut fill = new_fill("reading");
        fill.to = Some(now() - Duration::seconds(HOUR));
        fill.duration = Some(Duration::minutes(10));
        let entry = fill_after(&last_entry(), &fill).unwrap();

        assert_eq!(entry.from, fill.to.unwrap() - Duration::minutes(10));
        assert_eq!(entry.to, fill.to.unwrap());
    }

    #[test]
    fn test_duration_from_and_to() {
        let mut fill = new_fill("reading");
        fill.from = Some(now() - Duration::seconds(HOUR));
        fill.to = Some(now());
        fill.duration = Some(Duration::minutes(10));

        assert!(fill_after(&last_entry(), &fill).unwrap_err().to_string().contains("Only two of the three arguments"));
    }

    #[test]
    fn test_no_activity() {
        for string in &["", ":project", "+tag", ":project +tag"] {
            let error = fill_after(&last_entry(), &new_fill(string)).unwrap_err();

            assert!(error.to_string().contains("Please specify at least an activity."), "{}", string);
        }
    }

    #[test]
    fn test_same_content_extends_last_entry() {
        let last = last_entry();
        let mut fill = new_fill("coding:dlog +rust");
        fill.message = Some(String::from("comment"));
        let entry = fill_after(&last, &fill).unwrap();

        assert!(entry.content_equals(&last));
        assert_eq!(entry.from, last.from);
        assert_ends_now(&entry);
    }

    #[test]
    fn test_different_content_does_not_extend_last_entry() {
        let last = last_entry();

        // Each of them lacks at least the comment.
        for string in &["coding:dlog +rust", "coding:dlog", "coding", "reading"] {
            assert_eq!(fill_after(&last, &new_fill(string)).unwrap().from, last.to, "{}", string);
        }
    }

    #[test]
    fn test_new_does_not_extend_last_entry() {
        let last = last_entry();
        let mut fill = new_fill("coding:dlog +rust");
        fill.message = Some(String::from("comment"));
        fill.new = true;

        assert_eq!(fill_after(&last, &fill).unwrap().from, last.to);
    }

    #[test]
    fn test_update_keeps_what_is_not_given() {
        let last = last_entry();
        let mut fill = new_fill("");
        fill.update = true;
        let entry = fill_after(&last, &fill).unwrap();

        assert!(entry.content_equals(&last));
        assert_eq!(entry.from, last.from);
        assert_ends_now(&entry);
    }

    #[test]
    fn test_update_replaces_what_is_given() {
        let last = last_entry();
        let mut fill = new_fill("reading +fun");
        fill.update = true;
        fill.message = Some(String::new());
        fill.duration = Some(Duration::minutes(10));
        let entry = fill_after(&last, &fill).unwrap();

        assert_eq!(entry.activity, "reading");
        assert_eq!(entry.project, "dlog");
        assert_eq!(entry.tags, vec!["fun"]);
        assert_eq!(entry.comment, "");
        assert_eq!(entry.from, last.from);
        assert_eq!(entry.to, last.from + Duration::minutes(10));
    }

    #[test]
    fn test_completes_incomplete_entry() {
        let last = incomplete_entry();
        let entry = fill_after(&last, &new_fill("reading")).unwrap();

        assert_eq!(entry.from, last.from);
        assert_ends_now(&entry);
        assert_eq!(entry.activity, "reading");
        assert!(!entry.is_incomplete());
    }

    #[test]
    fn test_completes_incomplete_entry_with_other_start() {
        let mut fill = new_fill("reading");
        fill.from = Some(now() - Duration::minutes(10));

        assert_eq!(fill_after(&incomplete_entry(), &fill).unwrap().from, fill.from.unwrap());
    }

    #[test]
    fn test_invalid_times() {
        let last = last_entry();

        let mut ends_before_start = new_fill("reading");
        ends_before_start.from = Some(now() - Duration::minutes(10));
        ends_before_start.to = Some(now() - Duration::minutes(20));
        assert!(fill_after(&last, &ends_before_start).unwrap_err().to_string().contains("The end must not be before the start."));

        let mut starts_in_future = new_fill("reading");
        starts_in_future.from = Some(now() + Duration::minutes(10));
        assert!(fill_after(&last, &starts_in_future).unwrap_err().to_string().contains("The start must not be in the future."));

        let mut ends_in_future = new_fill("reading");
        ends_in_future.duration = Some(Duration::hours(3));
        assert!(fill_after(&last, &ends_in_future).unwrap_err().to_string().contains("The end must not be in the future."));
    }
}
