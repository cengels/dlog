use std::{collections::HashMap, hash::Hash};
use chrono::{DateTime, Duration, Local, TimeZone, Timelike, Utc};
use clap::Args;
use super::Subcommand;
use crate::{cli_error::CliError, data::{DURATION_WIDTH, FIELD_WIDTH, Statistics}, entries::{Entry, EntryCore}, files, format, input::parse_time_today, json, pager};

/// Counts all entries within a given time frame.
/// You can specify multiple filters to further narrow down the result.
/// If no time frame is specified, shows the last thirty days.
#[derive(Args, Debug)]
pub struct Count {
    /// Only count entries where this string can be found
    /// in its activity, project, tags, or comment.
    #[arg(short, long)]
    string: Option<String>,
    /// Only count entries containing this substring in its message comment.
    #[arg(short = 'm', long)]
    message: Option<String>,
    /// Only count entries after this date-time.
    #[arg(short = 'f', long, value_parser = parse_time_today)]
    from: Option<DateTime<Utc>>,
    /// Only count entries before this date-time.
    #[arg(short = 't', long, value_parser = parse_time_today)]
    to: Option<DateTime<Utc>>,
    /// Only count entries from today.
    #[arg(short = 'd', long, conflicts_with_all = ["to", "from", "week", "year", "all"])]
    day: bool,
    /// Only count entries from the past seven days.
    #[arg(short = 'w', long, conflicts_with_all = ["to", "from", "day", "year", "all"])]
    week: bool,
    /// Only count entries from the past year.
    #[arg(short = 'y', long, conflicts_with_all = ["to", "from", "day", "week", "all"])]
    year: bool,
    /// Counts all entries.
    #[arg(short = 'a', long, conflicts_with_all = ["to", "from", "day", "week", "year"])]
    all: bool,
    /// Only counts the last n entries.
    #[arg(short, long, default_value = "0")]
    limit: u32,
    /// Prints the entries without a pager. Note that this may flood your terminal.
    #[arg(short = 'P', long)]
    no_pager: bool,
    /// Prints the result as JSON.
    #[arg(long)]
    json: bool,
    /// An activity and optionally project and tags in the format of
    /// `<activity>[:<project>] [+<tag>...]` to filter the entries.
    ///
    /// Activity and project are always fully matched while the tags
    /// allow partial matches.
    activity_project_tags: Vec<String>
}

impl Subcommand for Count {
    fn run(&self) -> Result<(), CliError> {
        let entries = files::store()?.read()?;

        if entries.is_empty() && !self.json {
            println!("No entries yet!");
            return Ok(());
        }

        if self.to() <= self.from() {
            return Err(CliError::usage("The start point must be smaller than the end point."));
        }

        let statistics = self.collect_statistics(&entries);

        if self.json {
            pager::print(&json::statistics(&self.from(), &self.to(), &statistics, |count| i64::from(*count))?)?;
        } else {
            pager::page(&self.format_results(&statistics), self.no_pager)?;
        }

        Ok(())
    }
}

type CountStatistics = Statistics<u32>;

fn add_one<K: Eq + Hash>(map: &mut HashMap<K, u32>, key: K) {
    if let Some(value) = map.get(&key) {
        if let Some(new_count) = value.checked_add(1) {
            map.insert(key, new_count);
        }
    } else {
        map.insert(key, 1);
    }
}

impl Count {
    fn from(&self) -> DateTime<Utc> {
        self.from.unwrap_or_else(|| {
            if self.all {
                return Utc.timestamp(0, 0);
            }

            let result = if self.day {
                Local::today().and_hms(0, 0, 0)
            } else if self.week {
                (Local::today() - Duration::weeks(1)).and_hms(0, 0, 0)
            } else if self.year {
                (Local::today() - Duration::days(365)).and_hms(0, 0, 0)
            } else {
                // Default is one month past
                // That's also why it's not one of the CLI flags
                (Local::today() - Duration::days(30)).and_hms(0, 0, 0)
            };

            result.with_timezone(&Utc)
        })
    }

    fn to(&self) -> DateTime<Utc> {
        self.to.unwrap_or_else(|| Utc::now().with_nanosecond(0).unwrap())
    }

    fn collect_statistics(&self, entries: &[Entry]) -> CountStatistics {
        let entry_core = self.activity_project_tags.join(" ").parse::<EntryCore>().unwrap();
        let to = self.to();
        let from = self.from();

        let mut stats = Statistics::<u32>::new();

        for entry in entries.iter().rev() {
            if entry.from < from {
                break;
            }

            if entry.is_incomplete() || to < entry.from || entry.is_filtered(&entry_core, &self.string, &self.message) {
                continue;
            }

            stats.total += 1;
            
            add_one(&mut stats.activities, entry.activity.to_owned());

            if !entry.project.is_empty() {
                add_one(&mut stats.activities_projects, (entry.activity.to_owned(), entry.project.to_owned()));
                add_one(&mut stats.projects, entry.project.to_owned());
            }

            for tag in entry.tags.iter().filter(|tag| !tag.is_empty()) {
                add_one(&mut stats.tags, tag.to_owned());
            }

            if self.limit != 0 && stats.total >= self.limit {
                break;
            }
        }

        stats
    }

    fn format_results(&self, statistics: &CountStatistics) -> String {
        format!("Count of entries between {} and {}:\n\n{:w$} {:>dw$}\n\n{}",
            format::datetime(&self.from()), format::datetime(&self.to()),
            "Total number of entries:", format::count(&statistics.total),
            statistics.to_text(format::count),
            w = FIELD_WIDTH, dw = DURATION_WIDTH)
    }
}


#[cfg(test)]
mod test {
    use super::*;
    use crate::test;

    fn new_count() -> Count {
        Count {
            // From May 1, 2012 to May 12, 2012
            from: Utc.timestamp_opt(1335826800, 0).earliest(),
            to: Utc.timestamp_opt(1336777199, 0).earliest(),
            all: false,
            week: false,
            year: false,
            day: false,
            string: None,
            message: None,
            limit: 0,
            no_pager: false,
            json: false,
            activity_project_tags: Vec::new()
        }
    }

    fn new_count_all() -> Count {
        Count { from: None, to: None, all: true, ..new_count() }
    }

    /// Creates a map in which each of the names was counted once.
    fn once(names: &[&str]) -> HashMap<String, u32> {
        names.iter().map(|name| (String::from(*name), 1)).collect()
    }

    /// Creates a map in which each pair of activity and project was counted once.
    fn pairs_once(pairs: &[(&str, &str)]) -> HashMap<(String, String), u32> {
        pairs.iter().map(|(activity, project)| ((String::from(*activity), String::from(*project)), 1)).collect()
    }

    #[test]
    fn test_empty_period() {
        let mut count = new_count();
        count.to = Some(Utc.timestamp(1322376000, 0));
        count.from = Some(count.to.unwrap() - Duration::days(4));

        assert_eq!(count.collect_statistics(&test::read_test_entries()), Statistics::<u32>::new());
    }

    #[test]
    fn test_default_args() {
        let expected = Statistics {
            total: 2,
            activities: once(&["orci vehicula", "erat tortor"]),
            activities_projects: pairs_once(&[("orci vehicula", "cursus urna"), ("erat tortor", "ac")]),
            projects: once(&["cursus urna", "ac"]),
            tags: once(&["in", "habitasse", "hac", "metus", "ut", "sapien"])
        };

        assert_eq!(expected, new_count().collect_statistics(&test::read_test_entries()));
    }

    #[test]
    fn test_string() {
        let expected = Statistics {
            total: 1,
            activities: once(&["orci vehicula"]),
            activities_projects: pairs_once(&[("orci vehicula", "cursus urna")]),
            projects: once(&["cursus urna"]),
            tags: once(&["in", "habitasse", "hac"])
        };

        let mut count = new_count();
        count.string = Some(String::from("ass"));

        assert_eq!(expected, count.collect_statistics(&test::read_test_entries()));
    }

    #[test]
    fn test_comment() {
        let expected = Statistics {
            total: 1,
            activities: once(&["erat tortor"]),
            activities_projects: pairs_once(&[("erat tortor", "ac")]),
            projects: once(&["ac"]),
            tags: once(&["metus", "ut", "sapien"])
        };

        let mut count = new_count();
        count.message = Some(String::from("curae"));

        assert_eq!(expected, count.collect_statistics(&test::read_test_entries()));
    }

    #[test]
    fn test_limit() {
        let mut count = new_count_all();
        count.limit = 5;

        assert_eq!(count.collect_statistics(&test::read_test_entries()).total, 5);
    }

    #[test]
    fn test_activity() {
        let mut count = new_count_all();
        count.activity_project_tags = vec![String::from("mauris")];

        let stats = count.collect_statistics(&test::read_test_entries());

        assert_eq!(stats.total, 15);
        assert_eq!(stats.activities.len(), 1);
        assert_eq!(stats.activities["mauris"], 15);
        assert_eq!(stats.activities_projects.len(), 13);
        assert!(stats.activities_projects.keys().all(|key| key.0 == "mauris"));
        assert_eq!(stats.tags.len(), 22);
    }

    #[test]
    fn test_activity_project() {
        let mut count = new_count_all();
        count.activity_project_tags = vec![String::from("eu"), String::from("interdum:nullam")];

        let expected = Statistics {
            total: 1,
            activities: once(&["eu interdum"]),
            activities_projects: pairs_once(&[("eu interdum", "nullam")]),
            projects: once(&["nullam"]),
            tags: HashMap::new()
        };

        assert_eq!(expected, count.collect_statistics(&test::read_test_entries()));
    }

    #[test]
    fn test_tags() {
        let mut count = new_count_all();
        count.activity_project_tags = vec![String::from("+mollis"), String::from("+ut")];

        let expected = Statistics {
            total: 1,
            activities: once(&["platea"]),
            activities_projects: pairs_once(&[("platea", "amet turpis")]),
            projects: once(&["amet turpis"]),
            tags: once(&["quisque", "ut", "molestie", "lorem", "mollis"])
        };

        assert_eq!(expected, count.collect_statistics(&test::read_test_entries()));
    }

    #[test]
    fn test_all() {
        let stats = new_count_all().collect_statistics(&test::read_test_entries());

        assert_eq!(stats.total, 3000);
        assert_eq!(stats.activities.len(), 840);
        assert_eq!(stats.activities.values().sum::<u32>(), 3000);
        assert_eq!(stats.activities_projects.len(), 2064);
        assert_eq!(stats.projects.len(), 703);
        assert_eq!(stats.projects["felis ut"], 1);
        assert_eq!(stats.projects["morbi porttitor"], 1);
        assert_eq!(stats.tags.len(), 168);
        assert_eq!(stats.tags["pellentesque"], 48);
        assert_eq!(stats.tags["sem"], 43);
        assert_eq!(stats.tags["mollis"], 4);
    }
}
