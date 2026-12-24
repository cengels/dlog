use std::error::Error;
use chrono::{DateTime, Duration, Timelike, Utc};
use clap::Clap;
use colored::Colorize;
use entries::Entry;
use super::Subcommand;
use crate::{entries::{self, EntryCore}, errors, format, input::parse_datetime, input::parse_duration};

/// Fills the time between the last time entry and now with a new time entry.
#[derive(Clap, Debug)]
pub struct Fill {
    /// A date-time, time, or temporal expression when the entry started.
    #[clap(short = 'f', long, parse(try_from_str = parse_datetime))]
    from: Option<DateTime<Utc>>,
    /// A date-time, time, or temporal expression when the entry stopped.
    #[clap(short = 't', long, parse(try_from_str = parse_datetime))]
    to: Option<DateTime<Utc>>,
    /// A duration to say how long the entry lasted from start.
    #[clap(short = 'd', long, parse(try_from_str = parse_duration))]
    duration: Option<Duration>,
    /// A comment to be added to the entry.
    #[clap(short = 'm', long)]
    message: Option<String>,
    /// Updates the last entry instead of adding a new one.
    #[clap(short = 'u', long)]
    update: bool,
    /// Adds a new entry regardless of whether the entry is identical
    /// to the last one.
    #[clap(short = 'n', long)]
    new: bool,
    /// A mandatory activity optionally followed by a project and tags
    /// in the format of <activity>[:<project>] [+<tag>...].
    ///
    /// All components (the activity, project, and tags) can have
    /// spaces in-between them.
    activity_project_tags: Vec<String>
}

impl Subcommand for Fill {
    fn run(&self) -> Result<(), Box<dyn Error>> {
        let mut entries = entries::read_all().unwrap_or_else(|_| Vec::<Entry>::new());
        let last: Entry = entries.last().ok_or(errors::NoEntryError)?.clone();
        let new_entry = self.parse_entry(&last)?;
        let should_update = {
            if self.new { false }
            else if self.update || !last.complete() { true }
            else if new_entry.from != last.from { false }
            else { new_entry.content_equals(&last) }
        };

        if should_update {
            entries.remove(entries.len() - 1);
        }

        entries.push(new_entry.clone());

        entries::rewrite(&entries)?;

        if should_update {
            let duration = new_entry.duration() - last.duration();
            // When negative, we don't add a sign because format::duration()
            // already adds one for us.
            let sign = if duration.num_seconds().is_negative() { "" } else { "+" };
            println!("Updated entry {} {}.", &new_entry, format!("[{}{}]", sign, format::duration(&duration, &format::TimePeriod::Days).clear()).bright_magenta());
        } else {
            println!("Filled entry {}.", &new_entry);
        }

        Ok(())
    }
}

fn get_canonical_to(from: &DateTime<Utc>, to: &Option<DateTime<Utc>>) -> DateTime<Utc> {
    if let Some(to) = to {
        if from.date() < to.date() {
            // Interprets the given `to` as belonging to the previous
            // day if it the time is past midnight
            let previous_day_time = *to - Duration::days(1);

            if *from < previous_day_time {
                return previous_day_time;
            }
        }

        *to
    } else { Utc::now().with_nanosecond(0).unwrap() }
}

impl Fill {
    fn parse_entry(&self, last: &Entry) -> Result<Entry, Box<dyn Error>> {
        if self.duration.is_some() && self.from.is_some() && self.to.is_some() {
            return Err(clap::Error::with_description(String::from("Only two of the three arguments duration, from, and to can be used."), clap::ErrorKind::ArgumentConflict).into());
        }

        let mut entry: Entry = if self.update || !last.complete() { last.clone() } else { Entry::new() };
        let entry_core = self.activity_project_tags.join(" ").parse::<EntryCore>().unwrap();
        
        if !entry_core.activity.is_empty() {
            entry.activity = entry_core.activity;
        }
        if !entry_core.project.is_empty() {
            entry.project = entry_core.project;
        }
        if !entry_core.tags.is_empty() {
            entry.tags = entry_core.tags;
        }

        if entry.activity.is_empty() {
            return Err(clap::Error::with_description(String::from("Please specify at least an activity."), clap::ErrorKind::MissingRequiredArgument).into());
        }

        if let Some(message) = &self.message {
            entry.comment = message.to_owned();
        }

        if let Some(from) = self.from {
            entry.from = from;
        } else if !self.update && last.complete() {
            entry.from = if !self.new && entry.content_equals(last) {
                last.from
            } else {
                last.to
            }
        }

        entry.to = get_canonical_to(&entry.from, &self.to);

        if let Some(duration) = self.duration {
            if self.to.is_some() {
                entry.from = entry.to - duration;
            } else {
                entry.to = entry.from + duration;
            }
        }

        if !entry.valid() {
            println!("{}", entry);
            return Err(errors::InvalidEntryError.into());
        }

        Ok(entry)
    }
}

#[cfg(test)]
mod test {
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
        let entry = new_fill("reading:book +fun").parse_entry(&last).unwrap();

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

        assert_eq!(fill.parse_entry(&last_entry()).unwrap().comment, "a comment");
    }

    #[test]
    fn test_from() {
        let mut fill = new_fill("reading");
        fill.from = Some(now() - Duration::seconds(HOUR));
        let entry = fill.parse_entry(&last_entry()).unwrap();

        assert_eq!(entry.from, fill.from.unwrap());
        assert_ends_now(&entry);
    }

    #[test]
    fn test_to() {
        let last = last_entry();
        let mut fill = new_fill("reading");
        fill.to = Some(now() - Duration::seconds(HOUR));
        let entry = fill.parse_entry(&last).unwrap();

        assert_eq!(entry.from, last.to);
        assert_eq!(entry.to, fill.to.unwrap());
    }

    #[test]
    fn test_from_and_to() {
        let mut fill = new_fill("reading");
        fill.from = Some(now() - Duration::seconds(HOUR));
        fill.to = Some(now() - Duration::seconds(60));
        let entry = fill.parse_entry(&last_entry()).unwrap();

        assert_eq!(entry.from, fill.from.unwrap());
        assert_eq!(entry.to, fill.to.unwrap());
    }

    #[test]
    fn test_duration() {
        let last = last_entry();
        let mut fill = new_fill("reading");
        fill.duration = Some(Duration::minutes(10));
        let entry = fill.parse_entry(&last).unwrap();

        assert_eq!(entry.from, last.to);
        assert_eq!(entry.to, last.to + Duration::minutes(10));
    }

    #[test]
    fn test_duration_and_from() {
        let mut fill = new_fill("reading");
        fill.from = Some(now() - Duration::seconds(HOUR));
        fill.duration = Some(Duration::minutes(10));
        let entry = fill.parse_entry(&last_entry()).unwrap();

        assert_eq!(entry.from, fill.from.unwrap());
        assert_eq!(entry.to, fill.from.unwrap() + Duration::minutes(10));
    }

    #[test]
    fn test_duration_and_to() {
        let mut fill = new_fill("reading");
        fill.to = Some(now() - Duration::seconds(HOUR));
        fill.duration = Some(Duration::minutes(10));
        let entry = fill.parse_entry(&last_entry()).unwrap();

        assert_eq!(entry.from, fill.to.unwrap() - Duration::minutes(10));
        assert_eq!(entry.to, fill.to.unwrap());
    }

    #[test]
    fn test_duration_from_and_to() {
        let mut fill = new_fill("reading");
        fill.from = Some(now() - Duration::seconds(HOUR));
        fill.to = Some(now());
        fill.duration = Some(Duration::minutes(10));

        assert!(fill.parse_entry(&last_entry()).unwrap_err().to_string().contains("Only two of the three arguments"));
    }

    #[test]
    fn test_no_activity() {
        for string in &["", ":project", "+tag", ":project +tag"] {
            let error = new_fill(string).parse_entry(&last_entry()).unwrap_err();

            assert!(error.to_string().contains("Please specify at least an activity."), "{}", string);
        }
    }

    #[test]
    fn test_same_content_extends_last_entry() {
        let last = last_entry();
        let mut fill = new_fill("coding:dlog +rust");
        fill.message = Some(String::from("comment"));
        let entry = fill.parse_entry(&last).unwrap();

        assert!(entry.content_equals(&last));
        assert_eq!(entry.from, last.from);
        assert_ends_now(&entry);
    }

    #[test]
    fn test_different_content_does_not_extend_last_entry() {
        let last = last_entry();

        // Each of them lacks at least the comment.
        for string in &["coding:dlog +rust", "coding:dlog", "coding", "reading"] {
            assert_eq!(new_fill(string).parse_entry(&last).unwrap().from, last.to, "{}", string);
        }
    }

    #[test]
    fn test_new_does_not_extend_last_entry() {
        let last = last_entry();
        let mut fill = new_fill("coding:dlog +rust");
        fill.message = Some(String::from("comment"));
        fill.new = true;

        assert_eq!(fill.parse_entry(&last).unwrap().from, last.to);
    }

    #[test]
    fn test_update_keeps_what_is_not_given() {
        let last = last_entry();
        let mut fill = new_fill("");
        fill.update = true;
        let entry = fill.parse_entry(&last).unwrap();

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
        let entry = fill.parse_entry(&last).unwrap();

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
        let entry = new_fill("reading").parse_entry(&last).unwrap();

        assert_eq!(entry.from, last.from);
        assert_ends_now(&entry);
        assert_eq!(entry.activity, "reading");
        assert!(entry.complete());
    }

    #[test]
    fn test_completes_incomplete_entry_with_other_start() {
        let mut fill = new_fill("reading");
        fill.from = Some(now() - Duration::minutes(10));

        assert_eq!(fill.parse_entry(&incomplete_entry()).unwrap().from, fill.from.unwrap());
    }

    #[test]
    fn test_invalid_times() {
        let invalid = "Invalid entry.";
        let last = last_entry();

        let mut ends_before_start = new_fill("reading");
        ends_before_start.from = Some(now() - Duration::minutes(10));
        ends_before_start.to = Some(now() - Duration::minutes(20));
        assert!(ends_before_start.parse_entry(&last).unwrap_err().to_string().contains(invalid));

        let mut starts_in_future = new_fill("reading");
        starts_in_future.from = Some(now() + Duration::minutes(10));
        assert!(starts_in_future.parse_entry(&last).unwrap_err().to_string().contains(invalid));

        let mut ends_in_future = new_fill("reading");
        ends_in_future.duration = Some(Duration::hours(3));
        assert!(ends_in_future.parse_entry(&last).unwrap_err().to_string().contains(invalid));
    }
}
