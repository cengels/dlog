//! The output of `--json`.

use chrono::{DateTime, Local, SecondsFormat, Utc};
use serde::{Serialize, Serializer};

use crate::{data::{Statistics, sort}, entries::Entry};

/// A point in time that is serialized as ISO 8601 in the user's time zone.
struct LocalTime(DateTime<Utc>);

impl Serialize for LocalTime {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0.with_timezone(&Local).to_rfc3339_opts(SecondsFormat::Secs, false))
    }
}

#[derive(Serialize)]
struct EntriesOutput<'a> {
    entries: Vec<EntryOutput<'a>>
}

#[derive(Serialize)]
struct EntryOutput<'a> {
    from: LocalTime,
    /// `None` while the entry is incomplete.
    to: Option<LocalTime>,
    activity: &'a str,
    project: &'a str,
    tags: &'a [String],
    comment: &'a str
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StatisticsOutput<'a> {
    from: LocalTime,
    to: LocalTime,
    total: i64,
    activities: Vec<NamedValue<'a>>,
    activity_projects: Vec<ActivityProjectValue<'a>>,
    projects: Vec<NamedValue<'a>>,
    tags: Vec<NamedValue<'a>>
}

/// The number of entries or seconds that belong to a name.
#[derive(Serialize)]
struct NamedValue<'a> {
    name: &'a str,
    value: i64
}

#[derive(Serialize)]
struct ActivityProjectValue<'a> {
    activity: &'a str,
    project: &'a str,
    value: i64
}

/// Converts the entries to JSON, in the given order.
pub fn entries(entries: &[&Entry]) -> serde_json::Result<String> {
    let entries = entries.iter().map(|entry| EntryOutput {
        from: LocalTime(entry.from),
        to: if entry.is_incomplete() { None } else { Some(LocalTime(entry.to)) },
        activity: &entry.activity,
        project: &entry.project,
        tags: &entry.tags,
        comment: &entry.comment
    }).collect();

    to_line(&EntriesOutput { entries })
}

/// Converts the statistics to JSON, with the largest values first.
pub fn statistics<T, F>(from: &DateTime<Utc>, to: &DateTime<Utc>, statistics: &Statistics<T>, to_number: F) -> serde_json::Result<String>
  where T: PartialOrd, F: Fn(&T) -> i64 {
    let values = |map| sort(map).map(|(name, value): (&String, _)| NamedValue { name, value: to_number(value) }).collect();

    to_line(&StatisticsOutput {
        from: LocalTime(*from),
        to: LocalTime(*to),
        total: to_number(&statistics.total),
        activities: values(&statistics.activities),
        activity_projects: sort(&statistics.activities_projects)
            .map(|((activity, project), value)| ActivityProjectValue { activity, project, value: to_number(value) })
            .collect(),
        projects: values(&statistics.projects),
        tags: values(&statistics.tags)
    })
}

fn to_line(value: &impl Serialize) -> serde_json::Result<String> {
    serde_json::to_string(value).map(|json| json + "\n")
}
