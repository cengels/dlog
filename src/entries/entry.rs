use std::{convert::Infallible, str::FromStr};
use serde::Serialize;
use chrono::{DateTime, Duration, TimeZone, Timelike, Utc, serde::ts_seconds};

#[derive(Debug)]
pub struct EntryCore {
    pub activity: String,
    pub project: String,
    pub tags: Vec<String>
}

impl FromStr for EntryCore {
    type Err = Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (names, tags) = split_tags(s);
        let mut names = names.splitn(2, ':').map(|name| name.trim().to_owned());

        Ok(Self {
            activity: names.next().unwrap_or_default(),
            project: names.next().unwrap_or_default(),
            tags
        })
    }
}

/// Splits a string into the text before the first tag and the tags. A `+` starts a tag
/// only at the start of a word, so the names of tags can contain it. Empty tags are left out.
pub fn split_tags(string: &str) -> (&str, Vec<String>) {
    let starts: Vec<usize> = string.match_indices('+').map(|(index, _)| index)
        .filter(|index| string[..*index].chars().next_back().map_or(true, char::is_whitespace))
        .collect();
    let ends = starts.iter().skip(1).copied().chain(Some(string.len()));
    let tags = starts.iter().zip(ends).map(|(start, end)| string[start + 1..end].trim().to_owned())
        .filter(|tag| !tag.is_empty())
        .collect();

    (&string[..starts.first().copied().unwrap_or_else(|| string.len())], tags)
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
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

    /// Returns `true` if this time entry has no end yet.
    pub fn is_incomplete(&self) -> bool {
        self.to.timestamp() == 0
    }

    /// Gets the end of this time entry, which is now if it is incomplete.
    pub fn end(&self) -> DateTime<Utc> {
        if self.is_incomplete() { Utc::now() } else { self.to }
    }

    /// Returns `true` if there is a time that belongs to both entries.
    pub fn overlaps(&self, other: &Self) -> bool {
        self.from < other.end() && other.from < self.end()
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
        if self.is_incomplete() {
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
}

mod vector_format {
    use serde::Serializer;

    pub fn serialize<S>(vector: &[String], serializer: S) -> Result<S::Ok, S::Error>
      where S: Serializer
    {
        serializer.serialize_str(&vector.join(","))
    }
}

#[cfg(test)]
mod test {
    use proptest::prelude::*;
    use super::*;
    use crate::entries::{parse, to_csv};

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
            activity in words(r"[^\s\pC:+][^\s\pC:]*"),
            project in proptest::option::of(words(r"[^\s\pC+][^\s\pC]*")),
            tags in proptest::collection::vec(words(r"[^\s\pC+][^\s\pC]*"), 0..4)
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

    /// Generates one to three words that match the given pattern.
    fn words(pattern: &'static str) -> impl Strategy<Value = String> {
        proptest::collection::vec(pattern, 1..4).prop_map(|words| words.join(" "))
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
    fn test_overlaps() {
        let entry = |from, to| Entry { from: Utc.timestamp(from, 0), to: Utc.timestamp(to, 0), ..Entry::new() };
        let middle = entry(10, 20);

        for (other, expected) in &[
            (entry(1, 5), false), (entry(1, 10), false), (entry(20, 30), false), (entry(25, 30), false),
            (entry(1, 11), true), (entry(19, 30), true), (entry(12, 15), true), (entry(1, 30), true), (entry(10, 20), true),
            // Incomplete entries last until now.
            (entry(5, 0), true), (entry(19, 0), true), (entry(20, 0), false)
        ] {
            assert_eq!(middle.overlaps(other), *expected, "{:?}", other);
            assert_eq!(other.overlaps(&middle), *expected, "{:?}", other);
        }
    }

    #[test]
    fn test_duration() {
        let mut entry = generate_entry("2020-12-12T08:05:00+00:00", "2020-12-13T08:06:01+00:00");
        assert_eq!(entry.duration(), Duration::seconds(86_461));

        entry.to = Utc.timestamp(0, 0);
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

            let line = to_csv(&[entry.clone()]);
            assert_eq!(line, format!("1,2,\"activity\",\"project\",{},\"This is a comment.\"\n", field));
            assert_eq!(parse(&line).unwrap().entries, vec![entry]);
        }
    }
}
