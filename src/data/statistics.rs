use std::{cmp::Ordering, collections::HashMap, vec::IntoIter};
use chrono::Duration;
use colored::{ColoredString, Colorize};

use crate::format;

pub const DURATION_WIDTH: usize = 30;
pub const FIELD_WIDTH: usize = 50;

#[derive(Debug, PartialEq)]
pub struct Statistics<T>
  where T: PartialOrd {
    pub total: T,
    pub activities: HashMap<String, T>,
    /// The values by activity and project.
    pub activities_projects: HashMap<(String, String), T>,
    pub projects: HashMap<String, T>,
    pub tags: HashMap<String, T>
}

impl<T> Statistics<T>
  where T: PartialOrd {
    /// Formats the statistics as text, with the largest values first.
    pub fn to_text<F>(&self, callback: F) -> String
      where F: Fn(&T) -> ColoredString {
        let mut text = String::from("Activities:\n\n");

        for (activity, value) in sort(&self.activities) {
            text += &row(&[activity.cyan()], &callback(value));
        }

        for ((activity, project), value) in sort(&self.activities_projects) {
            text += &row(&[activity.cyan(), ":".normal(), project.bright_red()], &callback(value));
        }

        if !self.projects.is_empty() {
            text += "\nProjects:\n\n";

            for (project, value) in sort(&self.projects) {
                text += &row(&[project.bright_red()], &callback(value));
            }
        }

        if !self.tags.is_empty() {
            text += "\nTags:\n\n";

            for (tag, value) in sort(&self.tags) {
                text += &row(&[tag.bright_yellow()], &callback(value));
            }
        }

        text
    }
}

impl Statistics<Duration> {
    pub fn new() -> Self {
        Self {
            total: Duration::seconds(0),
            activities: HashMap::new(),
            activities_projects: HashMap::new(),
            projects: HashMap::new(),
            tags: HashMap::new()
        }
    }
}

impl Statistics<u32> {
    pub fn new() -> Self {
        Self {
            total: 0,
            activities: HashMap::new(),
            activities_projects: HashMap::new(),
            projects: HashMap::new(),
            tags: HashMap::new()
        }
    }
}

/// Formats a name, which consists of differently colored parts, and its value as a row of a table.
fn row(name: &[ColoredString], value: &ColoredString) -> String {
    let padding = " ".repeat(FIELD_WIDTH.saturating_sub(format::parts_width(name)));

    format!("{}{} {:>dw$}\n", format::join(name), padding, value, dw = DURATION_WIDTH)
}

/// Sorts the largest values first, and equal ones by their key.
pub fn sort<K, T>(map: &HashMap<K, T>) -> IntoIter<(&K, &T)>
  where K: Ord, T: PartialOrd {
    let mut vector = map.iter().collect::<Vec<(&K, &T)>>();
    vector.sort_by(|a, b| b.1.partial_cmp(a.1).unwrap_or(Ordering::Equal).then_with(|| a.0.cmp(b.0)));

    vector.into_iter()
}
