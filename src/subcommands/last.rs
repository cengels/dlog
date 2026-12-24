use std::collections::HashSet;
use clap::Args;
use super::Subcommand;
use crate::{cli_error::CliError, entries::Entry, files, filter::EntryFilter, format, json, pager};

/// Prints only the last entry of each activity and project.
///
/// The entries are filtered first, so an entry is listed if it is the last one
/// of its kind that matches the filter.
#[derive(Args, Debug)]
pub struct Last {
    #[command(flatten)]
    filter: EntryFilter,
    /// Only tells entries apart by their activity, not by their project.
    #[arg(long)]
    activity: bool,
    /// Also tells entries apart by their tags, regardless of the order of the tags.
    #[arg(long)]
    tags: bool,
    /// Shows comments as well. Comments are hidden by default to allow for more
    /// compact formatting.
    #[arg(short, long)]
    comments: bool,
    /// Prints the entries without a pager. Note that this may flood your terminal.
    #[arg(short = 'P', long)]
    no_pager: bool,
    /// Prints the entries as JSON, with the oldest one first.
    #[arg(long)]
    json: bool
}

impl Subcommand for Last {
    fn run(&self) -> Result<(), CliError> {
        let entries = files::store()?.read()?;
        let selected = self.select(&entries)?;

        if self.json {
            pager::print(&json::entries(&selected)?)?;
        } else if entries.is_empty() {
            println!("No entries yet!");
        } else {
            pager::page(&format::entry_list(&selected, self.comments), self.no_pager)?;
        }

        Ok(())
    }
}

impl Last {
    fn select<'a>(&self, entries: &'a [Entry]) -> Result<Vec<&'a Entry>, CliError> {
        let mut kinds = HashSet::new();
        let mut selected: Vec<&Entry> = self.filter.matching(entries)?.into_iter().rev()
            .filter(|entry| !entry.is_incomplete())
            .filter(|entry| {
                let mut tags = if self.tags { entry.tags.clone() } else { Vec::new() };
                tags.sort();
                let project = if self.activity { "" } else { &*entry.project };
                kinds.insert((&entry.activity, project, tags))
            })
            .collect();

        selected.reverse();
        self.filter.apply_limit(&mut selected);

        Ok(selected)
    }
}

#[cfg(test)]
mod test {
    use chrono::{DateTime, Duration, Utc};

    use super::*;

    /// Creates entries from the oldest to the newest, one per hour.
    fn entries(cores: &[&str]) -> Vec<Entry> {
        cores.iter().rev().enumerate().map(|(i, core)| {
            let core: crate::entries::EntryCore = core.parse().unwrap();
            let from = Utc::now() - Duration::hours(i as i64 + 1);

            Entry { from, to: from + Duration::minutes(5), activity: core.activity, project: core.project, tags: core.tags, ..Entry::new() }
        }).rev().collect()
    }

    fn assert_last(filter: EntryFilter, tags: bool, cores: &[&str], expected: &[usize]) {
        let entries = entries(cores);
        let last = Last { filter, activity: false, tags, comments: false, no_pager: false, json: false };
        let expected: Vec<&Entry> = expected.iter().map(|index| &entries[*index]).collect();

        assert_eq!(last.select(&entries).unwrap(), expected, "{:?}", last);
    }

    #[test]
    fn test_last_of_each_activity_and_project() {
        let cores = ["a", "a:b", "b", "a:b", "a", "a:c"];

        assert_last(EntryFilter::default(), false, &cores, &[2, 3, 4, 5]);
    }

    #[test]
    fn test_tags() {
        let cores = ["a:b +x +y", "a:b", "a:b +x", "a:b +y +x", "a:b +x"];

        assert_last(EntryFilter::default(), false, &cores, &[4]);
        assert_last(EntryFilter::default(), true, &cores, &[1, 3, 4]);
    }

    #[test]
    fn test_filters_first() {
        let cores = ["a:b +x", "c +x", "a:b", "c"];
        let filter = EntryFilter { activity_project_tags: vec![String::from("+x")], ..EntryFilter::default() };

        assert_last(filter, false, &cores, &[0, 1]);
    }

    #[test]
    fn test_limits_last() {
        let cores = ["a", "b", "c", "c", "c"];

        assert_last(EntryFilter { limit: 2, ..EntryFilter::default() }, false, &cores, &[1, 4]);
    }

    #[test]
    fn test_incomplete() {
        let mut entries = entries(&["a", "a"]);
        entries[1].to = DateTime::UNIX_EPOCH;
        let last = Last { filter: EntryFilter::default(), activity: false, tags: false, comments: false, no_pager: false, json: false };

        assert_eq!(last.select(&entries).unwrap(), [&entries[0]]);
        assert!(last.select(&[]).unwrap().is_empty());
    }
}
