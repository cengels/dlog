use chrono::{DateTime, Duration, Local, NaiveDate, Utc};
use clap::Args;
use colored::Colorize;
use super::Subcommand;
use crate::{cli_error::CliError, entries::{Entry, EntryCore}, errors::Error, files, format, input::{TimeInput, parse_duration, parse_time}, operations::{self, FillRequest, Filled}};

/// Fills the time between the last time entry and now with a new time entry.
#[derive(Args, Debug)]
pub struct Fill {
    /// A date-time, time, or temporal expression when the entry started.
    #[arg(short = 'f', long, value_parser = parse_time)]
    from: Option<TimeInput>,
    /// A date-time, time, or temporal expression when the entry stopped.
    #[arg(short = 't', long, value_parser = parse_time)]
    to: Option<TimeInput>,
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

/// Adds to an error what the user can do about it.
fn explain(error: Error) -> CliError {
    match error {
        Error::IncompleteStart(from) => CliError::Other(format!(
            "The last entry was started at {} and is incomplete, so dlog fill can't have its own start. Complete it first, or remove it with dlog remove.",
            from.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S")
        ).into()),
        error => error.into()
    }
}

/// Gets the end of an entry with the given start. A time without a date is today, or yesterday
/// if the entry would otherwise last more than a day.
fn resolve_to(from: &DateTime<Utc>, to: TimeInput) -> Result<DateTime<Utc>, CliError> {
    let today = Local::today().naive_local();

    if let TimeInput::Bare(_) = to {
        if let Some(yesterday) = to.on(today - Duration::days(1)).ok().filter(|yesterday| from < yesterday) {
            return Ok(yesterday);
        }
    }

    resolve(to, today)
}

/// Gets the point in time, which is on the given date if it is a bare time.
fn resolve(time: TimeInput, date: NaiveDate) -> Result<DateTime<Utc>, CliError> {
    time.on(date).map_err(|error| CliError::Usage(error.to_string()))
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
            from: self.from.map(|from| resolve(from, Local::today().naive_local())).transpose()?,
            to: None,
            activity: entry_core.activity,
            project: entry_core.project,
            tags: entry_core.tags,
            comment: self.message.clone(),
            is_update: self.update,
            is_new: self.new
        };

        let from = request.start(entries).map_err(explain)?;
        request.to = self.to.map(|to| resolve_to(&from, to)).transpose()?;

        if let Some(duration) = self.duration {
            if let Some(to) = request.to {
                request.from = Some(to - duration);
            } else {
                request.to = Some(from + duration);
            }
        }

        operations::fill(entries, &request).map_err(explain)
    }
}

#[cfg(test)]
mod test {
    use chrono::{Timelike, TimeZone};
    use super::*;

    const HOUR: i64 = 3600;

    fn now() -> DateTime<Utc> {
        Utc::now().with_nanosecond(0).unwrap()
    }

    /// Gets the point in time given as an exact time.
    fn exact(input: Option<TimeInput>) -> DateTime<Utc> {
        match input {
            Some(TimeInput::Exact(datetime)) => datetime,
            input => panic!("{:?}", input)
        }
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
        fill.from = Some(TimeInput::Exact(now() - Duration::seconds(HOUR)));
        let entry = fill_after(&last_entry(), &fill).unwrap();

        assert_eq!(entry.from, exact(fill.from));
        assert_ends_now(&entry);
    }

    #[test]
    fn test_to() {
        let last = last_entry();
        let mut fill = new_fill("reading");
        fill.to = Some(TimeInput::Exact(now() - Duration::seconds(HOUR)));
        let entry = fill_after(&last, &fill).unwrap();

        assert_eq!(entry.from, last.to);
        assert_eq!(entry.to, exact(fill.to));
    }

    #[test]
    fn test_from_and_to() {
        let mut fill = new_fill("reading");
        fill.from = Some(TimeInput::Exact(now() - Duration::seconds(HOUR)));
        fill.to = Some(TimeInput::Exact(now() - Duration::seconds(60)));
        let entry = fill_after(&last_entry(), &fill).unwrap();

        assert_eq!(entry.from, exact(fill.from));
        assert_eq!(entry.to, exact(fill.to));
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
        fill.from = Some(TimeInput::Exact(now() - Duration::seconds(HOUR)));
        fill.duration = Some(Duration::minutes(10));
        let entry = fill_after(&last_entry(), &fill).unwrap();

        assert_eq!(entry.from, exact(fill.from));
        assert_eq!(entry.to, exact(fill.from) + Duration::minutes(10));
    }

    #[test]
    fn test_duration_and_to() {
        let mut fill = new_fill("reading");
        fill.to = Some(TimeInput::Exact(now() - Duration::seconds(HOUR)));
        fill.duration = Some(Duration::minutes(10));
        let entry = fill_after(&last_entry(), &fill).unwrap();

        assert_eq!(entry.from, exact(fill.to) - Duration::minutes(10));
        assert_eq!(entry.to, exact(fill.to));
    }

    #[test]
    fn test_duration_from_and_to() {
        let mut fill = new_fill("reading");
        fill.from = Some(TimeInput::Exact(now() - Duration::seconds(HOUR)));
        fill.to = Some(TimeInput::Exact(now()));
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
    fn test_incomplete_entry_keeps_its_start() {
        let mut fill = new_fill("reading");
        fill.from = Some(TimeInput::Exact(now() - Duration::minutes(10)));

        assert!(fill_after(&incomplete_entry(), &fill).unwrap_err().to_string().contains("so dlog fill can't have its own start."));
    }

    #[test]
    fn test_invalid_times() {
        let last = last_entry();

        let mut ends_before_start = new_fill("reading");
        ends_before_start.from = Some(TimeInput::Exact(now() - Duration::minutes(10)));
        ends_before_start.to = Some(TimeInput::Exact(now() - Duration::minutes(20)));
        assert!(fill_after(&last, &ends_before_start).unwrap_err().to_string().contains("The end must not be before the start."));

        let mut starts_in_future = new_fill("reading");
        starts_in_future.from = Some(TimeInput::Exact(now() + Duration::minutes(10)));
        assert!(fill_after(&last, &starts_in_future).unwrap_err().to_string().contains("The start must not be in the future."));

        let mut ends_in_future = new_fill("reading");
        ends_in_future.duration = Some(Duration::hours(3));
        assert!(fill_after(&last, &ends_in_future).unwrap_err().to_string().contains("The end must not be in the future."));
    }

    #[test]
    fn test_bare_to_is_moved_back_a_day() {
        let mut last = last_entry();
        let expected = now() - Duration::seconds(HOUR);
        let mut fill = new_fill("reading");
        fill.to = Some(TimeInput::Bare(expected.with_timezone(&Local).time()));

        // Also right if this is yesterday, that is, in the first hour of the day.
        assert_eq!(fill_after(&last, &fill).unwrap().to, expected);

        // The entry would last more than a day
        last.from = now() - Duration::days(3);
        last.to = last.from + Duration::seconds(HOUR);
        let to = fill_after(&last, &fill).unwrap().to.with_timezone(&Local);
        assert_eq!(to.time(), expected.with_timezone(&Local).time());
        assert_eq!(to.date(), Local::today() - Duration::days(1));
    }

    #[test]
    fn test_exact_to_is_never_moved() {
        let mut last = last_entry();
        last.from = now() - Duration::days(3);
        last.to = last.from + Duration::seconds(HOUR);
        let mut fill = new_fill("reading");
        fill.to = Some(TimeInput::Exact(now() - Duration::seconds(HOUR)));

        assert_eq!(fill_after(&last, &fill).unwrap().to, exact(fill.to));
    }

    #[test]
    fn test_resolve_to() {
        let today = Local::today().naive_local();
        let noon = |days| TimeInput::Bare(chrono::NaiveTime::from_hms(12, 0, 0)).on(today - Duration::days(days)).unwrap();
        let bare = TimeInput::Bare(chrono::NaiveTime::from_hms(12, 0, 0));

        assert_eq!(resolve_to(&(noon(1) - Duration::seconds(1)), bare).unwrap(), noon(1));
        assert_eq!(resolve_to(&noon(1), bare).unwrap(), noon(0));
        assert_eq!(resolve_to(&Utc.timestamp(1, 0), TimeInput::Exact(noon(0))).unwrap(), noon(0));
    }
}
