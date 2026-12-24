use chrono::{DateTime, Local, Utc};
use clap::Args;

use crate::{cli_error::CliError, entries::{Entry, EntryCore}, input::{TimeInput, parse_time}};

/// The options that select entries for a list.
#[derive(Args, Debug, Default)]
pub struct EntryFilter {
    /// Only list entries where this string can be found
    /// in its activity, project, tags, or comment.
    #[arg(short, long)]
    pub string: Option<String>,
    /// Only list entries containing this substring in its comment message.
    #[arg(short = 'm', long)]
    pub message: Option<String>,
    /// Only list entries after this date-time.
    #[arg(short = 'f', long, value_parser = parse_time)]
    pub from: Option<TimeInput>,
    /// Only list entries before this date-time.
    #[arg(short = 't', long, value_parser = parse_time)]
    pub to: Option<TimeInput>,
    /// Limits the listed entries to the last n entries.
    #[arg(short, long, default_value = "0")]
    pub limit: usize,
    /// An activity and optionally project and tags in the format of
    /// `<activity>[:<project>] [+<tag>...]` to filter the entries.
    ///
    /// Only whole names match.
    pub activity_project_tags: Vec<String>
}

impl EntryFilter {
    /// Gets the entries that match the filter, up to the limit. Keeps their order.
    pub fn select<'a>(&self, entries: &'a [Entry]) -> Result<Vec<&'a Entry>, CliError> {
        let mut selected = self.matching(entries)?;
        self.apply_limit(&mut selected);

        Ok(selected)
    }

    /// Gets all entries that match the filter, regardless of the limit.
    pub fn matching<'a>(&self, entries: &'a [Entry]) -> Result<Vec<&'a Entry>, CliError> {
        let entry_core = self.activity_project_tags.join(" ").parse::<EntryCore>().unwrap();
        let from = resolve(self.from)?;
        let to = resolve(self.to)?;

        Ok(entries.iter()
            .filter(|entry| from.map_or(true, |from| entry.from >= from) && to.map_or(true, |to| entry.from <= to))
            .filter(|entry| !entry.is_filtered(&entry_core, &self.string, &self.message))
            .collect())
    }

    /// Removes all but the last entries if there are more than the limit.
    pub fn apply_limit(&self, entries: &mut Vec<&Entry>) {
        if self.limit != 0 && entries.len() > self.limit {
            entries.drain(..entries.len() - self.limit);
        }
    }
}

/// Gets the point in time, which is today if it is a bare time.
fn resolve(time: Option<TimeInput>) -> Result<Option<DateTime<Utc>>, CliError> {
    time.map(|time| time.on(Local::today().naive_local()))
        .transpose()
        .map_err(|error| CliError::Usage(error.to_string()))
}

#[cfg(test)]
mod test {
    use chrono::{Duration, TimeZone};

    use super::*;

    /// Creates entries that start 5, 4, 3, 2, and 1 hours ago. The last one is incomplete.
    fn entries() -> Vec<Entry> {
        let ago = |minutes: i64| Utc::now() - Duration::minutes(minutes);
        let entry = |hours: i64, activity: &str| Entry {
            from: ago(hours * 60),
            to: ago(hours * 60 - 10),
            activity: String::from(activity),
            ..Entry::new()
        };

        vec![
            entry(5, "a"),
            entry(4, "c"),
            entry(3, "b"),
            entry(2, "a"),
            Entry { to: Utc.timestamp(0, 0), ..entry(1, "") }
        ]
    }

    fn assert_selected(filter: &EntryFilter, expected: &[usize]) {
        let entries = entries();
        let selected: Vec<usize> = filter.select(&entries).unwrap().into_iter()
            .map(|entry| entries.iter().position(|other| other == entry).unwrap())
            .collect();

        assert_eq!(selected, expected, "{:?}", filter);
    }

    fn hours_ago(hours: i64) -> Option<TimeInput> {
        Some(TimeInput::Exact(Utc::now() - Duration::hours(hours) - Duration::minutes(5)))
    }

    #[test]
    fn test_select_all() {
        assert_selected(&EntryFilter::default(), &[0, 1, 2, 3, 4]);
    }

    #[test]
    fn test_select_by_time() {
        assert_selected(&EntryFilter { from: hours_ago(3), ..EntryFilter::default() }, &[2, 3, 4]);
        assert_selected(&EntryFilter { to: hours_ago(2), ..EntryFilter::default() }, &[0, 1, 2]);
        assert_selected(&EntryFilter { from: hours_ago(3), to: hours_ago(1), ..EntryFilter::default() }, &[2, 3]);
    }

    #[test]
    fn test_select_by_name() {
        assert_selected(&EntryFilter { activity_project_tags: vec![String::from("a")], ..EntryFilter::default() }, &[0, 3]);
        assert_selected(&EntryFilter { string: Some(String::from("b")), ..EntryFilter::default() }, &[2]);
    }

    #[test]
    fn test_limit_counts_from_the_newest() {
        assert_selected(&EntryFilter { limit: 2, ..EntryFilter::default() }, &[3, 4]);
        assert_selected(&EntryFilter { limit: 10, ..EntryFilter::default() }, &[0, 1, 2, 3, 4]);
        // Only matching entries count
        assert_selected(&EntryFilter { limit: 1, activity_project_tags: vec![String::from("a")], ..EntryFilter::default() }, &[3]);
    }
}
