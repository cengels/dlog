use std::{collections::HashMap, hash::Hash};
use chrono::{DateTime, Duration, Local, TimeZone, Timelike, Utc};
use clap::{ArgAction, Args};
use format::TimePeriod;
use super::Subcommand;
use crate::{cli_error::CliError, data::{DURATION_WIDTH, FIELD_WIDTH, Statistics}, entries::{Entry, EntryCore}, files, format, input::parse_time_today, json, pager};

/// Finds the total time spent on certain activities or projects within a given time frame.
/// You can specify multiple filters to further narrow down the result.
/// If no time frame is specified, shows the last thirty days.
#[derive(Args, Debug)]
#[command(disable_help_flag = true)]  // because of -h, which means --hours here
pub struct Summary {
    /// Only summarize entries where this string can be found
    /// in its activity, project, tags, or comment.
    #[arg(short, long)]
    string: Option<String>,
    /// Only summarize entries containing this substring in its message comment.
    #[arg(short = 'm', long)]
    message: Option<String>,
    /// Only summarizes entries after this date-time.
    #[arg(short = 'f', long, value_parser = parse_time_today)]
    from: Option<DateTime<Utc>>,
    /// Only summarizes entries before this date-time.
    #[arg(short = 't', long, value_parser = parse_time_today)]
    to: Option<DateTime<Utc>>,
    /// Only summarizes entries from today.
    #[arg(short = 'd', long, conflicts_with_all = ["to", "from", "week", "year", "all"])]
    day: bool,
    /// Only summarizes entries from the past seven days.
    #[arg(short = 'w', long, conflicts_with_all = ["to", "from", "day", "year", "all"])]
    week: bool,
    /// Only summarizes entries from the past year.
    #[arg(short = 'y', long, conflicts_with_all = ["to", "from", "day", "week", "all"])]
    year: bool,
    /// Summarizes all entries.
    #[arg(short = 'a', long, conflicts_with_all = ["to", "from", "day", "week", "year"])]
    all: bool,
    /// Limits the summarized entries to the last n entries.
    #[arg(short, long, default_value = "0")]
    limit: u32,
    /// Prints the entries without a pager. Note that this may flood your terminal.
    #[arg(short = 'P', long)]
    no_pager: bool,
    /// Prints the result as JSON, with durations in seconds.
    #[arg(long)]
    json: bool,
    /// Always displays totaled durations in hours, not days.
    #[arg(short = 'h', long)]
    hours: bool,
    /// Print help
    #[arg(long, action = ArgAction::Help)]
    help: Option<bool>,
    /// An activity and optionally project and tags in the format of
    /// `<activity>[:<project>] [+<tag>...]` to filter the entries.
    ///
    /// Activity and project are always fully matched while the tags
    /// allow partial matches.
    activity_project_tags: Vec<String>
}

impl Subcommand for Summary {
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
            pager::print(&json::statistics(&self.from(), &self.to(), &statistics, Duration::num_seconds)?)?;
        } else {
            pager::page(&self.format_results(&statistics), self.no_pager)?;
        }

        Ok(())
    }
}

type SummaryStatistics = Statistics<Duration>;

fn add_duration<K: Eq + Hash>(map: &mut HashMap<K, Duration>, key: K, duration: &Duration) {
    if let Some(value) = map.get(&key) {
        if let Some(new_duration) = value.checked_add(duration) {
            map.insert(key, new_duration);
        }
    } else {
        map.insert(key, *duration);
    }
}


impl Summary {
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

    fn collect_statistics(&self, entries: &[Entry]) -> SummaryStatistics {
        let entry_core = self.activity_project_tags.join(" ").parse::<EntryCore>().unwrap();
        let to = self.to();
        let from = self.from();

        let mut stats = Statistics::<Duration>::new();
        let mut counter = 0;

        for entry in entries.iter().rev() {
            if entry.from < from {
                break;
            }

            if entry.is_incomplete() || to < entry.from || entry.is_filtered(&entry_core, &self.string, &self.message) {
                continue;
            }

            let duration = entry.duration();

            if let Some(result) = stats.total.checked_add(&duration) {
                stats.total = result;
            }
            
            add_duration(&mut stats.activities, entry.activity.to_owned(), &duration);

            if !entry.project.is_empty() {
                add_duration(&mut stats.activities_projects, (entry.activity.to_owned(), entry.project.to_owned()), &duration);
                add_duration(&mut stats.projects, entry.project.to_owned(), &duration);
            }

            for tag in entry.tags.iter().filter(|tag| !tag.is_empty()) {
                add_duration(&mut stats.tags, tag.to_owned(), &duration);
            }

            counter += 1;

            if self.limit != 0 && counter >= self.limit {
                break;
            }
        }

        stats
    }

    fn format_results(&self, statistics: &SummaryStatistics) -> String {
        let time_period = if self.hours { TimePeriod::Hours } else { TimePeriod::Days };

        format!("Summary of entries between {} and {}:\n\n{:w$} {:>dw$}\n\n{}",
            format::datetime(&self.from()), format::datetime(&self.to()),
            "Total time spent:", format::duration(&statistics.total, &time_period),
            statistics.to_text(|duration| format::duration(duration, &time_period)),
            w = FIELD_WIDTH, dw = DURATION_WIDTH)
    }
}


#[cfg(test)]
mod test {
    use std::collections::HashMap;
    use chrono::{Duration, TimeZone, Utc};
    use crate::{data::Statistics, test};
    use super::{Summary, SummaryStatistics};

    fn new_summary() -> Summary {
        Summary {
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
            hours: false,
            help: None,
            activity_project_tags: Vec::new()
        }
    }

    fn stats_for(timestamp: i64, days: i64) -> SummaryStatistics {
        let mut summary = new_summary();
        summary.to = Some(Utc.timestamp(timestamp, 0));
        summary.from = Some(summary.to.unwrap() - Duration::days(days));
        summary.collect_statistics(&test::read_test_entries())
    }

    fn map(arr: &[(&str, i64)]) -> HashMap<String, Duration> {
        arr.iter().map(|(name, number)| (String::from(*name), Duration::seconds(*number))).collect()
    }

    fn pairs(arr: &[(&str, &str, i64)]) -> HashMap<(String, String), Duration> {
        arr.iter().map(|(activity, project, number)| ((String::from(*activity), String::from(*project)), Duration::seconds(*number))).collect()
    }

    #[test]
    fn test_empty_period() {
        let stats = stats_for(1322376000, 4);

        assert!(stats.activities.is_empty()
            && stats.activities_projects.is_empty()
            && stats.projects.is_empty()
            && stats.tags.is_empty()
            && stats.total.is_zero());
    }

    #[test]
    fn test_default_args() {
        let expected = Statistics {
            total: Duration::seconds(416204),
            activities: map(&[("orci vehicula", 373660), ("erat tortor", 42544)]),
            activities_projects: pairs(&[("orci vehicula", "cursus urna", 373660), ("erat tortor", "ac", 42544)]),
            projects: map(&[("cursus urna", 373660), ("ac", 42544)]),
            tags: map(&[("in", 373660), ("habitasse", 373660), ("hac", 373660),
                        ("metus", 42544), ("ut", 42544), ("sapien", 42544)])
        };

        assert_eq!(expected, new_summary().collect_statistics(&test::read_test_entries()));
    }

    #[test]
    fn test_string() {
        let expected = Statistics {
            total: Duration::seconds(373660),
            activities: map(&[("orci vehicula", 373660)]),
            activities_projects: pairs(&[("orci vehicula", "cursus urna", 373660)]),
            projects: map(&[("cursus urna", 373660)]),
            tags: map(&[("in", 373660), ("habitasse", 373660), ("hac", 373660)])
        };

        let mut summary = new_summary();
        summary.string = Some(String::from("ass"));

        assert_eq!(expected, summary.collect_statistics(&test::read_test_entries()));
    }

    #[test]
    fn test_comment() {
        let expected = Statistics {
            total: Duration::seconds(42544),
            activities: map(&[("erat tortor", 42544)]),
            activities_projects: pairs(&[("erat tortor", "ac", 42544)]),
            projects: map(&[("ac", 42544)]),
            tags: map(&[("metus", 42544), ("ut", 42544), ("sapien", 42544)])
        };

        let mut summary = new_summary();
        summary.message = Some(String::from("curae"));

        assert_eq!(expected, summary.collect_statistics(&test::read_test_entries()));
    }

    #[test]
    fn test_limit() {
        let mut summary = new_summary();
        summary.from = None;
        summary.to = None;
        summary.all = true;
        summary.limit = 5;

        let stats = summary.collect_statistics(&test::read_test_entries());
        assert_eq!(stats.total, Duration::seconds(752098));
    }

    #[test]
    fn test_activity() {
        let mut summary = new_summary();
        summary.from = None;
        summary.to = None;
        summary.all = true;
        summary.activity_project_tags = vec![String::from("mauris")];

        let stats = summary.collect_statistics(&test::read_test_entries());

        assert_eq!(stats.total, Duration::seconds(3549273));

        for (activity, _) in stats.activities {
            assert_eq!(&activity, "mauris");
        }

        for ((activity, _), _) in stats.activities_projects {
            assert_eq!(&activity, "mauris");
        }
    }

    #[test]
    fn test_activity_project() {
        let mut summary = new_summary();
        summary.from = None;
        summary.to = None;
        summary.all = true;
        summary.activity_project_tags = vec![String::from("eu"), String::from("interdum:nullam")];

        let expected = Statistics {
            total: Duration::seconds(86377),
            activities: map(&[("eu interdum", 86377)]),
            activities_projects: pairs(&[("eu interdum", "nullam", 86377)]),
            projects: map(&[("nullam", 86377)]),
            tags: HashMap::new()
        };

        let stats = summary.collect_statistics(&test::read_test_entries());
        assert_eq!(stats, expected);
    }

    #[test]
    fn test_tags() {
        let mut summary = new_summary();
        summary.from = None;
        summary.to = None;
        summary.all = true;
        summary.activity_project_tags = vec![String::from("+mollis"), String::from("+ut")];

        let expected = Statistics {
            total: Duration::seconds(19363),
            activities: map(&[("platea", 19363)]),
            activities_projects: pairs(&[("platea", "amet turpis", 19363)]),
            projects: map(&[("amet turpis", 19363)]),
            tags: map(&[("quisque", 19363), ("ut", 19363), ("molestie", 19363), ("lorem", 19363), ("mollis", 19363)])
        };

        let stats = summary.collect_statistics(&test::read_test_entries());
        assert_eq!(stats, expected);
    }

    #[test]
    fn test_all() {
        // The other relative period arguments (-y, -w, -d) can't be tested
        // since they're relative to the current day and would fail on any other day.

        let mut summary = new_summary();
        summary.from = None;
        summary.to = None;
        summary.all = true;

        let stats = summary.collect_statistics(&test::read_test_entries());

        // We just pick a few entries to assert here, otherwise the assertion
        // would span thousands of lines.
        assert_eq!(stats.total, Duration::seconds(806924147));
        assert_eq!(stats.activities.len(), 840);
        assert_eq!(stats.activities.iter().fold(Duration::zero(), |acc, x| acc + *x.1), Duration::seconds(806924147));
        assert_eq!(stats.activities_projects.len(), 2064);
        assert_eq!(stats.projects.len(), 703);
        assert_eq!(*stats.projects.get("felis ut").unwrap(), Duration::seconds(413035));
        assert_eq!(*stats.projects.get("morbi porttitor").unwrap(), Duration::seconds(295106));
        assert_eq!(stats.tags.len(), 168);
        assert_eq!(*stats.tags.get("pellentesque").unwrap(), Duration::seconds(12448673));
        assert_eq!(*stats.tags.get("sem").unwrap(), Duration::seconds(6927530));
        assert_eq!(*stats.tags.get("mollis").unwrap(), Duration::seconds(397752));
    }
}
