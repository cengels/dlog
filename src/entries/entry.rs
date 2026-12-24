use std::{convert::Infallible, fmt::Display, str::FromStr};
use colored::Colorize;
use serde::{Deserialize, Serialize};
use chrono::{DateTime, Duration, TimeZone, Timelike, Utc, serde::ts_seconds};

use crate::format;

#[derive(Debug)]
pub struct EntryCore {
    pub activity: String,
    pub project: String,
    pub tags: Vec<String>
}

impl FromStr for EntryCore {
    type Err = Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut activity = "";
        let mut project = "";
        let mut s = s;
        let colon_index_opt = s.find(':');

        if let Some(colon_index) = colon_index_opt {
            activity = &s[0..colon_index];
            s = &s[colon_index + 1..];
        }

        if let Some(plus_index) = s.find('+') {
            if colon_index_opt.is_some() {
                project = &s[0..plus_index];
            } else {
                activity = &s[0..plus_index];
            }

            return Ok(Self {
                activity: activity.trim().to_owned(),
                project: project.trim().to_owned(),
                tags: s[plus_index + 1..].split('+').map(|tag| tag.trim().to_owned()).filter(|tag| !tag.is_empty()).collect()
            });
        }
        
        if colon_index_opt.is_some() {
            project = &s[0..];
        } else {
            activity = &s[0..];
        }

        Ok(Self {
            activity: activity.trim().to_owned(),
            project: project.trim().to_owned(),
            tags: Vec::new()
        })
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// A POSIX time point defining the start of the time entry.
    #[serde(with = "ts_seconds")]
    pub from: DateTime<Utc>,
    /// A POSIX time point defining the end of the time entry.
    #[serde(with = "ts_seconds")]
    pub to: DateTime<Utc>,
    /// The activity committed during this time entry.
    /// Must not be an empty string unless the time entry is incomplete.
    pub activity: String,
    /// The project the activity was committed in.
    /// Can be an empty string to mean that the activity does not belong
    /// to a project.
    pub project: String,
    /// A variable number of tags that belong to this time entry.
    #[serde(with = "vector_format")]
    pub tags: Vec<String>,
    /// An optional entry comment.
    pub comment: String
}

impl Entry {
    /// Creates a new incomplete time entry.
    /// Incomplete time entries only have a start point.
    pub fn new() -> Self {
        Self {
            from: Utc::now().with_nanosecond(0).unwrap(),
            to: Utc.timestamp(0, 0),
            activity: String::new(),
            project: String::new(),
            tags: Vec::new(),
            comment: String::new()
        }
    }

    /// Returns `true` if this time entry is valid.
    pub fn valid(&self) -> bool {
        let now = Utc::now();

        self.from.timestamp() > 0  // from must not be uninitialized
         && (self.to.timestamp() == 0 || self.to >= self.from)  // to must be uninitialized or greater than from
         && self.from <= now  // from must be smaller than now
         && self.to <= now  // to must be smaller than now
    }

    /// Returns `true` if this time entry is complete, that is
    /// if it has both a start and an end point.
    pub fn complete(&self) -> bool {
        self.valid()
         && self.to.timestamp() > 0
         && !self.activity.is_empty()
    }

    /// Returns true if the textual contents of the two entries
    /// (i.e. excluding the start and end times) are the same.
    pub fn content_equals(&self, other: &Self) -> bool {
        self.activity == other.activity
         && self.project == other.project
         && self.tags == other.tags
         && self.comment == other.comment
    }

    /// Returns `true` if the time entry is uninitialized.
    pub fn null(&self) -> bool {
        self.from.timestamp() == 0
         && self.to.timestamp() == 0
         && self.activity.is_empty()
         && self.project.is_empty()
         && self.tags.is_empty()
         && self.comment.is_empty()
    }

    /// Gets the duration of this time entry.
    pub fn duration(&self) -> Duration {
        if !self.complete() || !self.valid() {
            return Duration::zero();
        }

        self.to - self.from
    }

    pub fn is_filtered(&self, input: &EntryCore, string: &Option<String>, comment: &Option<String>) -> bool {
        if let Some(string) = string {
            if !self.activity.contains(string)
             && !self.project.contains(string)
             && !self.comment.contains(string)
             && !self.tags.iter().any(|tag| tag.contains(string)) {
                return true;
            }
        }
    
        if !input.activity.is_empty() && self.activity != input.activity {
            return true;
        }
    
        if !input.project.is_empty() && self.project != input.project {
            return true;
        }
    
        if let Some(comment) = comment {
            if !self.comment.contains(comment) {
                return true;
            }
        }
    
        for tag in &input.tags {
            if !self.tags.contains(tag) {
                return true;
            }
        }
    
        false
    }

    /// Gets a colorized string representation of this entry
    /// that can be used as part of a table.
    pub fn tabular(&self) -> String {
        let duration = format::duration_full(&self.duration(), &format::TimePeriod::Hours);

        let activity_project = if self.project.is_empty() {
            self.activity.cyan().to_string()
        } else {
            format!("{}:{}", self.activity.cyan(), self.project.bright_red())
        };

        let tags = if self.tags.is_empty() {
            String::new()
        } else {
            format!("[{}]", self.tags.iter().map(|tag| tag.bright_yellow().to_string()).collect::<Vec<String>>().join(", "))
        };

        let activity_length = if self.project.is_empty() {
            // We have to subtract exactly 9 here for the output
            // to be properly aligned with rows that have empty projects.
            // There is probably a good reason why, but I don't know what it is.
            ACTIVITY_LENGTH - 9
        } else {
            ACTIVITY_LENGTH
        };

        format!("{} to {} {} {:>width$}  {}",
            format::time(&self.from),
            if self.from.date() == self.to.date() { format::time(&self.to) } else { format::datetime_short(&self.to) },
            format!("({})", duration),
            activity_project,
            tags,
            width = activity_length
        )
    }
}

const ACTIVITY_LENGTH: usize = 56;

impl Display for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let duration = format::duration(&self.duration(), &format::TimePeriod::Days);

        let activity_project = if self.project.is_empty() {
            self.activity.cyan().to_string()
        } else {
            format!("{}:{}", self.activity.cyan(), self.project.bright_red())
        };

        let tags = if self.tags.is_empty() {
            String::new()
        } else {
            format!(" {}", self.tags.iter().map(|tag| (String::from("+") + tag).bright_yellow().to_string()).collect::<Vec<String>>().join(" "))
        };

        f.write_fmt(format_args!("{}{} from {} to {} {}",
            activity_project,
            tags,
            format::time(&self.from),
            if self.from.date() == self.to.date() { format::time(&self.to) } else { format::datetime_short(&self.to) },
            format!("({})", duration)
        ))
    }
}

mod vector_format {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S>(vector: &[String], serializer: S) -> Result<S::Ok, S::Error>
      where S: Serializer
    {
        serializer.serialize_str(&vector.join(","))
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
      where D: Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;

        if s.is_empty() {
            Ok(Vec::<String>::new())
        } else {
            Ok(s.split(',').map(ToOwned::to_owned).collect::<Vec<String>>())
        }
    }
}

#[cfg(test)]
mod test {
    use proptest::prelude::*;
    use super::*;
    use crate::test;

    #[test]
    fn test_new() {
        let entry = Entry::new();
        assert_eq!(entry.activity, "");
        assert_eq!(entry.project, "");
        assert_eq!(entry.comment, "");
        assert!(entry.tags.is_empty());
        assert_eq!(entry.from, Utc::now().with_nanosecond(0).unwrap());
        assert_eq!(entry.to, DateTime::parse_from_rfc3339("1970-01-01T00:00:00Z").unwrap());
    }

    proptest! {
        #[test]
        fn test_valid_entry(entry in test::generate_valid_entry()) {
            prop_assert!(entry.valid());
        }
    }

    proptest! {
        #[test]
        fn test_complete_entry(entry in test::generate_complete_entry()) {
            prop_assert!(entry.complete());
        }
    }

    #[test]
    fn test_newly_created_valid() {
        let entry = Entry::new();
        assert!(entry.valid() && !entry.complete());
    }

    #[test]
    fn test_newly_created_with_activity(){
        let mut entry = Entry::new();
        entry.activity = String::from("text");
        assert!(entry.valid() && !entry.complete());
    }

    #[test]
    fn test_unset_from() {
        let mut entry = Entry::new();
        entry.from = DateTime::parse_from_rfc3339("1970-01-01T00:00:00Z").unwrap().with_timezone(&Utc);
        assert!(!entry.valid());
    }

    #[test]
    fn test_from_after_to() {
        let mut entry = Entry::new();
        entry.activity = String::from("text");
        entry.from = DateTime::parse_from_rfc3339("2020-06-19T05:55:00Z").unwrap().with_timezone(&Utc);
        entry.to = DateTime::parse_from_rfc3339("2020-06-18T05:55:00Z").unwrap().with_timezone(&Utc);
        assert!(!entry.valid());
    }

    #[test]
    fn test_future_to() {
        let mut entry = Entry::new();
        entry.activity = String::from("text");
        entry.from = DateTime::parse_from_rfc3339("2020-06-19T05:55:00Z").unwrap().with_timezone(&Utc);
        entry.to = Utc::now() + Duration::weeks(56);
        assert!(!entry.valid());
    }

    fn generate_entry(from: &str, to: &str) -> Entry {
        Entry {
            from: DateTime::parse_from_rfc3339(from).unwrap().with_timezone(&Utc),
            to: DateTime::parse_from_rfc3339(to).unwrap().with_timezone(&Utc),
            activity: String::from("activity"),
            project: String::from("project"),
            tags: vec![String::from("tag1"), String::from("tag2")],
            comment: String::from("This is a comment.")
        }
    }

    #[test]
    fn test_content_equals_true() {
        let entry1 = generate_entry("2020-12-12T08:05:00+00:00", "2020-12-12T16:02:00+00:00");
        let entry2 = generate_entry("2020-12-12T08:05:00+00:00", "2020-12-12T16:30:00+00:00");
        
        assert!(entry1.content_equals(&entry2));
    }

    #[test]
    fn test_content_equals_false() {
        let entry1 = generate_entry("2020-12-12T08:05:00+00:00", "2020-12-12T16:02:00+00:00");
        let mut entry2 = generate_entry("2020-12-12T08:05:00+00:00", "2020-12-12T16:30:00+00:00");
        entry2.comment = String::from("This is also a comment.");
        
        assert!(!entry1.content_equals(&entry2));
    }

    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/syntax/cases.rs"));

    fn assert_parsed(input: &str, activity: &str, project: &str, tags: &[&str]) {
        let core: EntryCore = input.parse().unwrap();

        assert_eq!(core.activity, activity, "activity of {:?}", input);
        assert_eq!(core.project, project, "project of {:?}", input);
        assert_eq!(core.tags, tags, "tags of {:?}", input);
    }

    #[test]
    fn test_syntax_cases() {
        for (input, activity, project, tags) in SYNTAX_CASES.iter().chain(SYNTAX_CASES_WITHOUT_ACTIVITY) {
            assert_parsed(input, activity, project, tags);
        }
    }

    #[test]
    fn test_syntax_keeps_repeated_spaces_in_names() {
        // Only quoted input can contain them: the shell removes them between unquoted words.
        assert_parsed("multi  word:my   project  +a  tag", "multi  word", "my   project", &["a  tag"]);
    }

    #[test]
    fn test_syntax_combinations() {
        for (input, activity, project, tags) in syntax_combinations() {
            assert_parsed(&input, activity, project, &tags);
        }
    }

    proptest! {
        #[test]
        fn test_syntax_words(
            activity in words(),
            project in proptest::option::of(words()),
            tags in proptest::collection::vec(words(), 0..4)
        ) {
            let mut input = activity.clone();

            if let Some(project) = &project {
                input = format!("{}:{}", input, project);
            }

            for tag in &tags {
                input = format!("{} +{}", input, tag);
            }

            let core: EntryCore = input.parse().unwrap();

            prop_assert_eq!(core.activity, activity);
            prop_assert_eq!(core.project, project.unwrap_or_default());
            prop_assert_eq!(core.tags, tags);
        }
    }

    /// Generates one to three words without any separators.
    fn words() -> impl Strategy<Value = String> {
        proptest::collection::vec(r"[^\s\pC:+]+", 1..4).prop_map(|words| words.join(" "))
    }

    fn assert_filtered(expected: bool, input: &str, string: Option<&str>, comment: Option<&str>) {
        let entry = generate_entry("2020-12-12T08:05:00+00:00", "2020-12-12T16:02:00+00:00");
        let actual = entry.is_filtered(&input.parse().unwrap(), &string.map(String::from), &comment.map(String::from));

        assert_eq!(actual, expected, "input {:?}, string {:?}, comment {:?}", input, string, comment);
    }

    #[test]
    fn test_is_filtered_by_nothing() {
        assert_filtered(false, "", None, None);
    }

    #[test]
    fn test_is_filtered_by_activity_project_tags() {
        for input in &["activity", "activity:project", ":project", "+tag1", "+tag2", "+tag2 +tag1", "activity:project +tag1 +tag2"] {
            assert_filtered(false, input, None, None);
        }

        // Only whole names match.
        for input in &["activ", "Activity", "activity:other", ":proj", "+tag", "+tag1 +tag3", "other:project +tag1", "activity +other"] {
            assert_filtered(true, input, None, None);
        }
    }

    #[test]
    fn test_is_filtered_by_string() {
        for string in &["", "activ", "proj", "tag1", "is a comm"] {
            assert_filtered(false, "", Some(string), None);
        }

        for string in &["other", "ACTIVITY", "activity:project", "tag1,tag2"] {
            assert_filtered(true, "", Some(string), None);
        }
    }

    #[test]
    fn test_is_filtered_by_comment() {
        assert_filtered(false, "", None, Some("a comment"));
        assert_filtered(true, "", None, Some("activity"));
    }

    #[test]
    fn test_is_filtered_by_all_criteria() {
        assert_filtered(false, "activity +tag1", Some("proj"), Some("comment"));
        assert_filtered(true, "other +tag1", Some("proj"), Some("comment"));
        assert_filtered(true, "activity +tag1", Some("other"), Some("comment"));
        assert_filtered(true, "activity +tag1", Some("proj"), Some("other"));
    }

    #[test]
    fn test_valid_times() {
        let mut entry = generate_entry("2020-12-12T08:05:00+00:00", "2020-12-12T08:05:00+00:00");
        assert!(entry.valid() && entry.complete());

        entry.to = Utc.timestamp(0, 0);
        assert!(entry.valid() && !entry.complete());

        entry.from = Utc::now() + Duration::hours(1);
        assert!(!entry.valid() && !entry.complete());
    }

    #[test]
    fn test_complete_needs_activity() {
        let mut entry = generate_entry("2020-12-12T08:05:00+00:00", "2020-12-12T16:02:00+00:00");
        assert!(entry.complete());

        entry.activity = String::new();
        assert!(entry.valid() && !entry.complete());
    }

    #[test]
    fn test_duration() {
        let mut entry = generate_entry("2020-12-12T08:05:00+00:00", "2020-12-13T08:06:01+00:00");
        assert_eq!(entry.duration(), Duration::seconds(86_461));

        entry.to = Utc.timestamp(0, 0);
        assert_eq!(entry.duration(), Duration::zero());

        entry.to = entry.from - Duration::hours(1);
        assert_eq!(entry.duration(), Duration::zero());
    }

    #[test]
    fn test_null() {
        let null = Entry {
            from: Utc.timestamp(0, 0),
            to: Utc.timestamp(0, 0),
            activity: String::new(),
            project: String::new(),
            tags: Vec::new(),
            comment: String::new()
        };

        assert!(null.null());
        assert!(!Entry::new().null());
        assert!(!Entry { to: Utc.timestamp(1, 0), ..null.clone() }.null());
        assert!(!Entry { activity: String::from("a"), ..null.clone() }.null());
        assert!(!Entry { project: String::from("a"), ..null.clone() }.null());
        assert!(!Entry { tags: vec![String::from("a")], ..null.clone() }.null());
        assert!(!Entry { comment: String::from("a"), ..null }.null());
    }

    #[test]
    fn test_content_equals_per_field() {
        let entry = generate_entry("2020-12-12T08:05:00+00:00", "2020-12-12T16:02:00+00:00");
        let other = String::from("other");

        assert!(entry.content_equals(&Entry { from: Utc.timestamp(1, 0), to: Utc.timestamp(2, 0), ..entry.clone() }));
        assert!(!entry.content_equals(&Entry { activity: other.clone(), ..entry.clone() }));
        assert!(!entry.content_equals(&Entry { project: other.clone(), ..entry.clone() }));
        assert!(!entry.content_equals(&Entry { tags: vec![other.clone()], ..entry.clone() }));
        assert!(!entry.content_equals(&Entry { tags: vec![String::from("tag2"), String::from("tag1")], ..entry.clone() }));
        assert!(!entry.content_equals(&Entry { comment: other, ..entry.clone() }));
    }

    #[test]
    fn test_tags_serialization() {
        for (tags, field) in &[(vec![], r#""""#), (vec!["one"], r#""one""#), (vec!["one", "multi word", "c++"], r#""one,multi word,c++""#)] {
            let mut entry = generate_entry("1970-01-01T00:00:01+00:00", "1970-01-01T00:00:02+00:00");
            entry.tags = tags.iter().map(|tag| String::from(*tag)).collect();

            let mut writer = csv::WriterBuilder::new().has_headers(false).quote_style(csv::QuoteStyle::NonNumeric).from_writer(Vec::new());
            writer.serialize(&entry).unwrap();
            let line = String::from_utf8(writer.into_inner().unwrap()).unwrap();
            assert_eq!(line, format!("1,2,\"activity\",\"project\",{},\"This is a comment.\"\n", field));

            let mut reader = csv::ReaderBuilder::new().has_headers(false).from_reader(line.as_bytes());
            assert_eq!(reader.deserialize::<Entry>().next().unwrap().unwrap(), entry);
        }
    }
}
