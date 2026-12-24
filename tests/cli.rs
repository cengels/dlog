//! Runs the built program the way a shell does, always with a temporary `DLOG_PATH`.

use std::{fs, path::PathBuf, process::{Command, Output, Stdio}};
use chrono::{Duration, Local, TimeZone, Utc};
use tempfile::TempDir;

include!("syntax/cases.rs");

/// A temporary data folder.
struct Dlog {
    folder: TempDir
}

/// The result of running dlog, without colors.
#[derive(Debug)]
struct Run {
    stdout: String,
    stderr: String,
    code: Option<i32>
}

impl Dlog {
    /// Creates an empty data folder.
    fn new() -> Self {
        Self { folder: tempfile::tempdir().unwrap() }
    }

    /// Creates a data folder with an entries file consisting of the given lines.
    fn with_lines(lines: &[String]) -> Self {
        let dlog = Self::new();
        fs::write(dlog.path(), lines.concat()).unwrap();
        dlog
    }

    /// Creates a data folder in which the last entry ended an hour ago.
    fn with_last_entry() -> Self {
        Self::with_lines(&[
            line(180, 120, r#""breakfast","toast","food","""#),
            line(120, 60, r#""shower","","","""#)
        ])
    }

    fn path(&self) -> PathBuf {
        self.folder.path().join("entries")
    }

    fn content(&self) -> String {
        fs::read_to_string(self.path()).unwrap()
    }

    /// Gets the fields of the last line of the entries file.
    fn last(&self) -> Vec<String> {
        let mut reader = csv::ReaderBuilder::new().has_headers(false).from_path(self.path()).unwrap();
        let record = reader.records().last().unwrap().unwrap();
        record.iter().map(ToOwned::to_owned).collect()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_dlog"));
        command.args(args)
            .env("DLOG_PATH", self.folder.path())
            .env("TZ", "UTC")
            .stdin(Stdio::null());
        command
    }

    fn run(&self, args: &[&str]) -> Run {
        Run::from(self.command(args).output().unwrap())
    }

    /// Runs dlog in another time zone and asserts that it didn't print an error.
    #[cfg(unix)]
    fn run_in_zone(&self, zone: &str, args: &[&str]) -> Run {
        let run = Run::from(self.command(args).env("TZ", zone).output().unwrap());
        assert!(run.stderr.is_empty() && run.code == Some(0), "{:?} in {}: {:?}", args, zone, run);
        run
    }

    /// Runs dlog and asserts that it didn't print an error.
    fn run_ok(&self, args: &[&str]) -> Run {
        let run = self.run(args);
        assert!(run.stderr.is_empty() && run.code == Some(0), "{:?}: {:?}", args, run);
        run
    }
}

impl From<Output> for Run {
    fn from(output: Output) -> Self {
        Self {
            stdout: without_colors(&String::from_utf8(output.stdout).unwrap()),
            stderr: without_colors(&String::from_utf8(output.stderr).unwrap()),
            code: output.status.code()
        }
    }
}

/// Removes the ANSI escape codes that set colors.
fn without_colors(string: &str) -> String {
    let mut segments = string.split("\u{1b}[");
    let first = segments.next().unwrap().to_owned();

    segments.fold(first, |acc, segment| acc + segment.splitn(2, 'm').nth(1).unwrap())
}

/// Formats a point in time in the time zone in which `Dlog::command` runs dlog:
/// UTC, but the user's own time zone on Windows, which has no variable for it.
fn in_zone(timestamp: i64, format: &str) -> String {
    let datetime = Utc.timestamp_opt(timestamp, 0).unwrap();

    if cfg!(windows) { datetime.with_timezone(&Local).format(format).to_string() } else { datetime.format(format).to_string() }
}

/// Creates a line of the entries file with times given in minutes before now.
fn line(from: i64, to: i64, fields: &str) -> String {
    let now = Utc::now();

    format!("{},{},{}\n", (now - Duration::minutes(from)).timestamp(), (now - Duration::minutes(to)).timestamp(), fields)
}

/// Runs `dlog fill` with the given arguments and asserts which entry is stored.
fn assert_filled(args: &[&str], activity: &str, project: &str, tags: &[&str], comment: &str) {
    let dlog = Dlog::with_last_entry();
    let before = dlog.content();
    let mut all_args = vec!["fill"];
    all_args.extend(args);
    dlog.run_ok(&all_args);

    assert!(dlog.content().starts_with(&before), "{:?} changed another entry", args);
    assert_eq!(dlog.last()[2..], [activity, project, &tags.join(","), comment], "{:?}", args);
}

#[test]
fn test_fill_syntax_example() {
    assert_filled(
        &["multi", "word", "activity:multi", "word", "project", "+multi", "word", "tag"],
        "multi word activity", "multi word project", &["multi word tag"], ""
    );
}

#[test]
fn test_fill_syntax_cases_as_words() {
    for (input, activity, project, tags) in SYNTAX_CASES {
        assert_filled(&input.split_whitespace().collect::<Vec<_>>(), activity, project, tags, "");
    }
}

#[test]
fn test_fill_syntax_cases_as_one_argument() {
    for (input, activity, project, tags) in SYNTAX_CASES {
        assert_filled(&[input], activity, project, tags, "");
    }
}

#[test]
fn test_fill_syntax_combinations() {
    for (input, activity, project, tags) in syntax_combinations() {
        assert_filled(&input.split_whitespace().collect::<Vec<_>>(), activity, project, &tags, "");
        assert_filled(&[&input], activity, project, &tags, "");
    }
}

#[test]
fn test_fill_syntax_without_activity() {
    for (input, _, _, _) in SYNTAX_CASES_WITHOUT_ACTIVITY {
        let dlog = Dlog::with_last_entry();
        let before = dlog.content();
        let mut args = vec!["fill"];
        args.extend(input.split_whitespace());
        let run = dlog.run(&args);

        assert!(run.stderr.contains("Please specify at least an activity."), "{:?}: {:?}", input, run);
        assert_eq!(dlog.content(), before);
    }
}

#[test]
fn test_fill_syntax_with_flags_in_any_place() {
    let words = ["multi", "word", "activity:project", "+tag", "of", "words"];

    for flags in &[vec!["-m", "a comment: +1"], vec!["--message", "a comment: +1"], vec!["--message=a comment: +1"], vec!["-ma comment: +1"]] {
        for position in 0..=words.len() {
            let mut args = words[..position].to_vec();
            args.extend(flags);
            args.extend(&words[position..]);

            assert_filled(&args, "multi word activity", "project", &["tag of words"], "a comment: +1");
        }
    }
}

#[test]
fn test_fill_syntax_with_several_flags_between_words() {
    assert_filled(
        &["-n", "multi", "--to", "1 minute ago", "word", "-m", "a comment", "activity:project", "-d", "5 minutes", "+tag"],
        "multi word activity", "project", &["tag"], "a comment"
    );
}

/// Creates entries that last 1, 2, 4, 8, and 16 minutes, so that a sum of durations
/// tells which of them a filter let through.
fn entries_to_filter() -> Dlog {
    Dlog::with_lines(&[
        line(100, 99, r#""multi word activity","multi word project","multi word tag","""#),
        line(90, 88, r#""multi word activity","multi word project","rust","""#),
        line(80, 76, r#""multi word activity","other","multi word tag,rust","a comment""#),
        line(70, 62, r#""activity","multi word project","multi word tag","a comment""#),
        line(60, 44, r#""activity","","","""#)
    ])
}

const DURATIONS: [u32; 5] = [1, 2, 4, 8, 16];

/// Filters and the sum of the durations of the entries that match them.
const FILTERS: &[(&[&str], u32)] = &[
    (&[], 31),
    (&["multi", "word", "activity"], 7),
    (&["multi word activity"], 7),
    (&["activity"], 24),
    (&["multi", "word", "activity:multi", "word", "project"], 3),
    (&["multi", "word", "activity", ":", "multi", "word", "project"], 3),
    (&["multi", "word", "activity:multi", "word", "project", "+multi", "word", "tag"], 1),
    (&["multi", "word", "activity", "+multi", "word", "tag"], 5),
    (&["multi", "word", "activity", "+rust", "+multi", "word", "tag"], 4),
    (&[":multi", "word", "project"], 11),
    (&[":other", "+rust"], 4),
    (&["+rust"], 6),
    (&["+", "rust"], 6),
    (&["multi", "word", "-m", "comment", "activity"], 4),
    (&["-s", "multi", "activity"], 8),
    (&["-l", "2", "multi", "word", "activity"], 6),
    (&["multi"], 0)
];

#[test]
fn test_log_filters() {
    let dlog = entries_to_filter();

    for (filter, expected) in FILTERS {
        let mut args = vec!["log", "-P"];
        args.extend(*filter);
        let stdout = dlog.run_ok(&args).stdout;
        let sum: u32 = DURATIONS.iter().filter(|minutes| stdout.contains(&format!("(00h {:0>2}m 00s)", minutes))).sum();

        assert_eq!(sum, *expected, "{:?}: {}", filter, stdout);
    }
}

#[test]
fn test_summary_filters() {
    let dlog = entries_to_filter();

    for (filter, expected) in FILTERS {
        let mut args = vec!["summary", "-P"];
        args.extend(*filter);
        let expected = if *expected == 0 { String::from("00s") } else { format!("{:0>2}m 00s", expected) };

        assert_eq!(total(&dlog.run_ok(&args).stdout, "Total time spent:"), expected, "{:?}", filter);
    }
}

#[test]
fn test_count_filters() {
    let dlog = entries_to_filter();

    for (filter, expected) in FILTERS {
        let mut args = vec!["count", "-P"];
        args.extend(*filter);

        assert_eq!(total(&dlog.run_ok(&args).stdout, "Total number of entries:"), entries(expected.count_ones()), "{:?}", filter);
    }
}

fn entries(count: u32) -> String {
    if count == 1 { String::from("1 entry") } else { format!("{} entries", count) }
}

/// Gets the rest of the line that starts with the given label.
fn total<'a>(stdout: &'a str, label: &str) -> &'a str {
    stdout.lines().find(|line| line.starts_with(label)).unwrap()[label.len()..].trim()
}

#[test]
fn test_no_entries() {
    let dlog = Dlog::new();

    for command in &["log", "last", "summary", "count"] {
        assert_eq!(dlog.run_ok(&[command, "-P"]).stdout, "No entries yet!\n");
    }

    for args in &[vec!["fill", "coding"], vec!["remove", "-y"]] {
        assert!(dlog.run(args).stderr.starts_with("error: There are no entries yet."), "{:?}", args);
    }

    assert!(!dlog.path().exists());
}

#[test]
fn test_start() {
    let dlog = Dlog::new();
    let before = Utc::now().timestamp();
    let run = dlog.run_ok(&["start"]);

    assert!(run.stdout.starts_with("Started new incomplete time entry today at "), "{:?}", run);
    let entry = dlog.last();
    assert!((before..=Utc::now().timestamp()).contains(&entry[0].parse().unwrap()));
    assert_eq!(entry[1..], ["0", "", "", "", ""]);

    let content = dlog.content();
    assert!(dlog.run(&["start"]).stderr.contains("The last entry is incomplete."));
    assert_eq!(dlog.content(), content);
}

#[test]
fn test_start_keeps_entries() {
    let dlog = Dlog::with_last_entry();
    let before = dlog.content();
    dlog.run_ok(&["start"]);

    assert!(dlog.content().starts_with(&before));
    assert_eq!(dlog.content().lines().count(), 3);
}

#[test]
fn test_fill_completes_started_entry() {
    let dlog = Dlog::with_lines(&[
        line(120, 60, r#""shower","","","""#),
        format!("{},0,\"\",\"\",\"\",\"\"\n", (Utc::now() - Duration::minutes(30)).timestamp())
    ]);
    let run = dlog.run_ok(&["fill", "coding:dlog", "+rust"]);

    assert!(run.stdout.starts_with("Updated entry coding:dlog +rust from "), "{:?}", run);
    assert_eq!(dlog.content().lines().count(), 2);
    assert_eq!(dlog.last()[2..], ["coding", "dlog", "rust", ""]);
}

#[test]
fn test_fill_refuses_start_after_start() {
    let from = Utc::now().timestamp() - 1800;
    let dlog = Dlog::with_lines(&[format!("{},0,\"\",\"\",\"\",\"\"\n", from)]);
    let before = dlog.content();
    let expected = format!(
        "error: The last entry was started at {} and is incomplete, so dlog fill can't have its own start. Complete it first, or remove it with dlog remove.\n",
        in_zone(from, "%Y-%m-%d %H:%M:%S")
    );

    for args in &[
        vec!["-f", "10 minutes ago"], vec!["-f", "2 hours ago", "-t", "1 hour ago"], vec!["-f", "10 minutes ago", "-d", "1 minute"],
        vec!["-u", "-f", "10 minutes ago"], vec!["-n", "-f", "10 minutes ago"], vec!["-t", "5 minutes ago", "-d", "1 minute"]
    ] {
        let run = dlog.run(&[&["fill", "coding"], &args[..]].concat());
        assert_eq!((run.code, &run.stderr), (Some(1), &expected), "{:?}", args);
        assert_eq!(dlog.content(), before);
    }

    dlog.run_ok(&["fill", "coding", "-d", "10 minutes"]);
    assert_eq!(dlog.last()[..2], [from.to_string(), (from + 600).to_string()]);
}

/// Changes that were made at the same time by different processes must all be there.
#[test]
fn test_parallel_fills() {
    let dlog = Dlog::with_lines(&[line(10_000, 9_000, r#""first","","","""#)]);
    let runs: Vec<_> = (0..20).map(|i| {
        let (from, to) = (format!("{} minutes ago", i * 3 + 3), format!("{} minutes ago", i * 3 + 2));
        dlog.command(&["fill", &format!("a{}", i), "--from", &from, "--to", &to]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
    }).collect();

    for run in runs {
        let run = Run::from(run.wait_with_output().unwrap());
        assert!(run.code == Some(0) && run.stderr.is_empty(), "{:?}", run);
    }
    assert_eq!(dlog.content().lines().count(), 21);
}

#[test]
fn test_fill_output() {
    let dlog = Dlog::with_last_entry();
    let stdout = dlog.run_ok(&["fill", "coding:dlog", "+rust", "+tests", "-d", "10 minutes"]).stdout;

    assert!(stdout.starts_with("Filled entry coding:dlog +rust +tests from "), "{}", stdout);
    assert!(stdout.ends_with(" (10m 00s).\n"), "{}", stdout);
}

#[test]
fn test_fill_merges_identical_entry() {
    let dlog = Dlog::with_last_entry();
    let from = dlog.last()[0].clone();
    let run = dlog.run_ok(&["fill", "shower", "--to", "50 minutes ago"]);

    assert!(run.stdout.starts_with("Updated entry shower from "), "{:?}", run);
    assert_eq!(dlog.content().lines().count(), 2);
    assert_eq!(dlog.last()[0], from);
}

#[test]
fn test_fill_new_does_not_merge() {
    let dlog = Dlog::with_last_entry();
    let to = dlog.last()[1].clone();
    let run = dlog.run_ok(&["fill", "-n", "shower"]);

    assert!(run.stdout.starts_with("Filled entry shower from "), "{:?}", run);
    assert_eq!(dlog.content().lines().count(), 3);
    assert_eq!(dlog.last()[0], to);
}

#[test]
fn test_fill_update() {
    let dlog = Dlog::with_last_entry();
    let from = dlog.last()[0].clone();
    let run = dlog.run_ok(&["fill", "-u", ":bathroom", "-d", "50 minutes"]);

    assert!(run.stdout.starts_with("Updated entry shower:bathroom from "), "{:?}", run);
    assert!(run.stdout.ends_with("(50m 00s) [-10m 00s].\n"), "{:?}", run);
    assert_eq!(dlog.content().lines().count(), 2);
    assert_eq!(dlog.last()[0], from);
}

#[test]
fn test_fill_refuses_invalid_input() {
    let dlog = Dlog::with_last_entry();
    let before = dlog.content();

    for args in &[
        vec!["fill", "coding", "--to", "3 hours ago"],
        vec!["fill", "coding", "--from", "in 1 hour"],
        vec!["fill", "coding", "--from", "nonsense"],
        vec!["fill", "coding", "-d", "nonsense"],
        vec!["fill", "coding", "-f", "30 minutes ago", "-t", "20 minutes ago", "-d", "10 minutes"]
    ] {
        assert!(dlog.run(args).stderr.contains("error"), "{:?}", args);
        assert_eq!(dlog.content(), before);
    }
}

#[test]
fn test_log_output() {
    let dlog = Dlog::with_lines(&[
        String::from("1591170307,1591173907,\"coding\",\"dlog\",\"\",\"a comment\"\n"),
        String::from("1591173907,1591174507,\"shower\",\"\",\"\",\"\"\n"),
        String::from("1591256707,1591256767,\"reading\",\"\",\"\",\"\"\n")
    ]);
    let stdout = dlog.run_ok(&["log", "-P"]).stdout;
    let lines: Vec<&str> = stdout.lines().filter(|line| !line.is_empty()).collect();
    let times = |from, to| format!("    {} to {} ", in_zone(from, "%H:%M:%S"), in_zone(to, "%H:%M:%S"));

    // The newest day comes first, but a day's entries are in chronological order.
    assert_eq!(lines.len(), 5, "{}", stdout);
    assert_eq!(lines[0], "Thursday, 4 June 2020");
    assert!(lines[1].starts_with(&(times(1591256707, 1591256767) + "(00h 01m 00s)")) && lines[1].ends_with(" reading"), "{}", stdout);
    assert_eq!(lines[2], "Wednesday, 3 June 2020");
    assert!(lines[3].starts_with(&(times(1591170307, 1591173907) + "(01h 00m 00s)")) && lines[3].ends_with(" coding:dlog"), "{}", stdout);
    assert!(lines[4].starts_with(&(times(1591173907, 1591174507) + "(00h 10m 00s)")) && lines[4].ends_with(" shower"), "{}", stdout);

    assert!(!stdout.contains("a comment"));
    assert!(dlog.run_ok(&["log", "-P", "--comments"]).stdout.contains("\n      a comment\n"));
}

#[test]
fn test_log_indents_all_lines_of_a_comment() {
    let dlog = Dlog::with_lines(&[line(20, 10, "\"coding\",\"\",\"\",\"first\nsecond\"")]);

    assert!(dlog.run_ok(&["log", "-P", "-c"]).stdout.contains("\n      first\n      second\n"));
}

#[test]
fn test_redirected_output_has_no_colors() {
    let dlog = entries_to_filter();

    for args in &[vec!["log", "-c"], vec!["last"], vec!["summary"], vec!["count"], vec!["fill", "coding"], vec!["remove", "-y"], vec!["fill"]] {
        let output = dlog.command(args).output().unwrap();
        assert!(!output.stdout.contains(&0x1b) && !output.stderr.contains(&0x1b), "{:?}: {:?}", args, output);
    }
}

#[test]
fn test_log_from_and_to() {
    let dlog = entries_to_filter();
    let stdout = dlog.run_ok(&["log", "-P", "--from", "85 minutes ago", "--to", "65 minutes ago"]).stdout;

    assert_eq!(stdout.matches(" to ").count(), 2, "{}", stdout);
    assert!(stdout.contains("(00h 04m 00s)") && stdout.contains("(00h 08m 00s)"), "{}", stdout);
}

#[test]
fn test_summary_output() {
    let stdout = entries_to_filter().run_ok(&["summary", "-P"]).stdout;
    let lines: Vec<Vec<&str>> = stdout.lines().map(|line| line.split("  ").map(str::trim).filter(|x| !x.is_empty()).collect()).collect();

    for expected in &[
        vec!["Activities:"],
        vec!["activity", "24m 00s"],
        vec!["multi word activity", "07m 00s"],
        vec!["activity:multi word project", "08m 00s"],
        vec!["multi word activity:other", "04m 00s"],
        vec!["Projects:"],
        vec!["multi word project", "11m 00s"],
        vec!["Tags:"],
        vec!["multi word tag", "13m 00s"],
        vec!["rust", "06m 00s"]
    ] {
        assert!(lines.contains(expected), "{:?} in {}", expected, stdout);
    }

    // All values end in the same column.
    for line in stdout.lines().filter(|line| line.ends_with("m 00s")) {
        assert_eq!(line.chars().count(), 81, "{}", line);
    }
}

#[test]
fn test_wide_characters_in_tables() {
    let dlog = Dlog::with_lines(&[line(20, 10, r#""日本語","学","日","""#)]);

    // Each of these characters takes two columns, so there is one space less for each of them.
    for (command, value) in &[("summary", "10m 00s"), ("count", "1 entry")] {
        let stdout = dlog.run_ok(&[*command, "-P"]).stdout;

        for name in &["日本語", "日本語:学", "学", "日"] {
            let row = stdout.lines().find(|line| line.split("  ").next() == Some(*name)).unwrap();
            let wide = name.chars().filter(|c| *c != ':').count();
            assert!(row.chars().count() == 81 - wide && row.ends_with(value), "{:?}", row);
        }
    }
}

#[test]
fn test_summary_hours() {
    let dlog = Dlog::with_lines(&[line(3000, 1500, r#""sleeping","","","""#)]);

    assert_eq!(total(&dlog.run_ok(&["summary", "-P"]).stdout, "Total time spent:"), "01d 01h 00m 00s");
    assert_eq!(total(&dlog.run_ok(&["summary", "-P", "-h"]).stdout, "Total time spent:"), "25h 00m 00s");
}

#[test]
fn test_count_output() {
    let stdout = entries_to_filter().run_ok(&["count", "-P"]).stdout;
    let lines: Vec<Vec<&str>> = stdout.lines().map(|line| line.split("  ").map(str::trim).filter(|x| !x.is_empty()).collect()).collect();

    for expected in &[
        vec!["multi word activity", "3 entries"],
        vec!["activity", "2 entries"],
        vec!["multi word activity:multi word project", "2 entries"],
        vec!["multi word tag", "3 entries"]
    ] {
        assert!(lines.contains(expected), "{:?} in {}", expected, stdout);
    }
}

#[test]
fn test_time_frames() {
    let dlog = Dlog::with_lines(&[
        line(500 * 1440, 500 * 1440 - 1, r#""ancient","","","""#),
        line(100 * 1440, 100 * 1440 - 2, r#""old","","","""#),
        line(20 * 1440, 20 * 1440 - 4, r#""recent","","","""#),
        line(3 * 1440, 3 * 1440 - 8, r#""new","","","""#)
    ]);

    for (args, minutes, count) in &[(vec![], 12, 2), (vec!["-w"], 8, 1), (vec!["-y"], 14, 3), (vec!["-a"], 15, 4)] {
        let mut summary = vec!["summary", "-P"];
        summary.extend(args);
        assert_eq!(total(&dlog.run_ok(&summary).stdout, "Total time spent:"), format!("{:0>2}m 00s", minutes));

        let mut counted = vec!["count", "-P"];
        counted.extend(args);
        assert_eq!(total(&dlog.run_ok(&counted).stdout, "Total number of entries:"), entries(*count));
    }
}

#[test]
fn test_remove() {
    let dlog = Dlog::with_last_entry();
    let first = dlog.content().lines().next().unwrap().to_owned();
    let run = dlog.run_ok(&["remove", "-y"]);

    assert!(run.stdout.starts_with("Removed entry shower from "), "{:?}", run);
    assert_eq!(dlog.content(), first + "\n");
}

#[test]
fn test_remove_by_index() {
    let lines: Vec<String> = (0..5).map(|i| line(100 - i * 10, 95 - i * 10, &format!(r#""a{}","","","x""#, i))).collect();

    for (index, removed) in &[("-1", 4), ("-2", 3), ("-5", 0)] {
        let dlog = Dlog::with_lines(&lines);
        let run = dlog.run_ok(&["remove", "-y", index]);
        let mut expected = lines.clone();
        expected.remove(*removed);

        assert!(run.stdout.starts_with(&format!("Removed entry a{} from ", removed)), "{:?}", run);
        assert_eq!(dlog.content(), expected.concat());
    }

    let dlog = Dlog::with_lines(&lines);

    for (index, message) in &[
        ("0", "Use a negative number: dlog remove -1"),
        ("5", "Use a negative number: dlog remove -5"),
        ("-6", "No entry with the specified index found."),
        ("-99999999999999999999", "No entry with the specified index found."),
        ("last", "\"last\" is not a valid index. Use a negative number: dlog remove -1")
    ] {
        let run = dlog.run(&["remove", "-y", index]);
        assert_eq!((run.code, run.stderr), (Some(2), format!("error: {}\n", message)));
        assert_eq!(dlog.content(), lines.concat());
    }
}

/// Creates three complete entries on 20 Dec 2025, in UTC, and an incomplete one from an hour ago.
fn entries_to_update() -> Dlog {
    let time = |day, hour, minute| Utc.with_ymd_and_hms(2025, 12, day, hour, minute, 0).unwrap().timestamp();

    Dlog::with_lines(&[
        format!("{},{},\"breakfast\",\"toast\",\"food\",\"with jam\"\n", time(20, 8, 0), time(20, 8, 30)),
        format!("{},{},\"coding\",\"dlog\",\"rust,tests\",\"\"\n", time(20, 9, 0), time(20, 12, 0)),
        format!("{},{},\"reading\",\"\",\"\",\"\"\n", time(20, 22, 0), time(20, 23, 0)),
        format!("{},0,\"\",\"\",\"\",\"\"\n", (Utc::now() - Duration::hours(1)).timestamp())
    ])
}

/// Runs `dlog update` and asserts that only the given line of the entries file changed.
/// Returns the fields of that line, and what was printed.
fn assert_updated(args: &[&str], changed: usize) -> (Vec<String>, String) {
    let dlog = entries_to_update();
    let before = dlog.content();
    let mut all_args = vec!["update"];
    all_args.extend(args);
    let run = dlog.run_ok(&all_args);
    let after = dlog.content();

    assert_eq!(before.lines().count(), after.lines().count());
    for (i, (before, after)) in before.lines().zip(after.lines()).enumerate() {
        assert!(i == changed || before == after, "{:?} changed line {}", args, i);
    }

    let mut reader = csv::ReaderBuilder::new().has_headers(false).from_path(dlog.path()).unwrap();
    let record = reader.records().nth(changed).unwrap().unwrap();

    (record.iter().map(ToOwned::to_owned).collect(), run.stdout)
}

#[test]
fn test_update_names_and_tags() {
    let fields = |args: &[&str], changed| assert_updated(args, changed).0[2..].to_vec();

    assert_eq!(fields(&["-4", "lunch"], 0), ["lunch", "toast", "food", "with jam"]);
    assert_eq!(fields(&["-4", ":muesli", "+a", "b", "+c"], 0), ["breakfast", "muesli", "a b,c", "with jam"]);
    assert_eq!(fields(&["-4", "+5"], 0), ["breakfast", "toast", "5", "with jam"]);
    assert_eq!(fields(&["-4", "-m", ""], 0), ["breakfast", "toast", "food", ""]);
    assert_eq!(fields(&["-m", "a comment", "-3", "multi", "word"], 1), ["multi word", "dlog", "rust,tests", "a comment"]);
}

#[test]
fn test_update_syntax_cases() {
    for (input, activity, project, tags) in SYNTAX_CASES {
        for args in &[vec![*input], input.split_whitespace().collect()] {
            let mut all_args = vec!["-2"];
            all_args.extend(args);
            assert_eq!(assert_updated(&all_args, 2).0[2..], [*activity, *project, &tags.join(","), ""], "{:?}", args);
        }
    }
}

#[cfg(unix)]
#[test]
fn test_update_times() {
    let time = |day, hour, minute| Utc.with_ymd_and_hms(2025, 12, day, hour, minute, 0).unwrap().timestamp().to_string();
    let times = |args: &[&str], changed| assert_updated(args, changed).0[..2].to_vec();

    assert_eq!(times(&["-3", "-f", "8:45"], 1), [time(20, 8, 45), time(20, 12, 0)]);
    assert_eq!(times(&["-3", "-t", "13:00"], 1), [time(20, 9, 0), time(20, 13, 0)]);
    // An end before the start is on the next day.
    assert_eq!(times(&["-2", "-t", "1:30"], 2), [time(20, 22, 0), time(21, 1, 30)]);
    assert_eq!(times(&["-2", "-f", "21:00", "-t", "20:00"], 2), [time(20, 21, 0), time(21, 20, 0)]);
    assert_eq!(times(&["-2", "-f", "2025-12-21 10:00", "-t", "11:00"], 2), [time(21, 10, 0), time(21, 11, 0)]);
    assert_eq!(times(&["-3", "-d", "1 hour"], 1), [time(20, 9, 0), time(20, 10, 0)]);
    assert_eq!(times(&["-3", "-d", "1 hour", "-t", "11:00"], 1), [time(20, 10, 0), time(20, 11, 0)]);
    assert_eq!(times(&["-3", "-d", "1 hour", "-f", "10:00"], 1), [time(20, 10, 0), time(20, 11, 0)]);
}

#[test]
fn test_update_can_change_the_start_of_the_incomplete_entry() {
    let (fields, output) = assert_updated(&["-1", "-f", "2 hours ago"], 3);

    assert!((7199..7205).contains(&(Utc::now().timestamp() - fields[0].parse::<i64>().unwrap())), "{:?}", fields);
    assert_eq!(fields[1], "0");
    assert!(output.starts_with("Updated incomplete entry started "), "{}", output);
}

#[test]
fn test_update_output() {
    let output = |args: &[&str], changed| assert_updated(args, changed).1;

    let run = output(&["-3", "-d", "2 hours"], 1);
    assert!(run.starts_with("Updated entry coding:dlog +rust +tests from ") && run.ends_with(" (02h 00m 00s) [-01h 00m 00s].\n"), "{}", run);
    let run = output(&["-3", "writing"], 1);
    assert!(run.starts_with("Updated entry writing:dlog +rust +tests from ") && run.ends_with(" (03h 00m 00s) [+00s].\n"), "{}", run);
}

#[test]
fn test_update_incomplete_entry() {
    let (fields, output) = assert_updated(&["-1", "coding"], 3);
    assert_eq!(fields[1..], ["0", "coding", "", "", ""]);
    assert!(output.starts_with("Updated incomplete entry started ") && output.ends_with(" [+00s].\n"), "{}", output);

    let (fields, output) = assert_updated(&["-1", "coding", "-t", "10 minutes ago"], 3);
    assert_ne!(fields[1], "0");
    assert!(output.starts_with("Updated entry coding from "), "{}", output);
}

#[test]
fn test_update_without_terminal() {
    let dlog = entries_to_update();
    let before = dlog.content();

    for args in &[vec!["update"], vec!["update", "coding"], vec!["update", "-2"]] {
        let run = dlog.run(args);
        assert_eq!(run.code, Some(1), "{:?}", args);
        assert_eq!(run.stdout, "");
        assert_eq!(run.stderr, "error: The list and the form of dlog update can only be shown in a terminal.\n");
    }

    assert_eq!(dlog.run(&["update", "-9"]).stderr, "error: No entry with the specified index found.\n");
    assert_eq!(dlog.content(), before);
}

#[test]
fn test_update_refuses_invalid_input() {
    let dlog = entries_to_update();
    let before = dlog.content();

    for (args, code, message) in &[
        (vec!["5", "coding"], 2, "Use a negative number: dlog update -5"),
        (vec!["0"], 2, "Use a negative number: dlog update -1"),
        (vec!["-5", "coding"], 2, "No entry with the specified index found."),
        (vec!["-1", "coding", "-s", "x"], 2, "--string, --limit and --comments can't be used together with an index."),
        (vec!["-1", "coding", "-l", "3"], 2, "--string, --limit and --comments can't be used together with an index."),
        (vec!["-1", "-c"], 2, "--string, --limit and --comments can't be used together with an index."),
        // Accepted, but the output of a test isn't a terminal.
        (vec!["-c"], 1, "The list and the form of dlog update can only be shown in a terminal."),
        (vec!["coding", "--comments"], 1, "The list and the form of dlog update can only be shown in a terminal."),
        (vec!["coding", "-d", "1 hour"], 2, "--duration can only be used together with an index."),
        (vec!["-3", "-f", "8:45", "-t", "9:00", "-d", "15:00"], 2, "Only two of the three arguments duration, from, and to can be used."),
        (vec!["-3", "+a,b"], 1, "A tag must not contain a comma."),
        // The incomplete entry has no activity yet.
        (vec!["-1", "-t", "10 minutes ago"], 1, "The activity must not be empty."),
        (vec!["-3", "-t", "in 2 hours"], 1, "The end must not be in the future.")
    ] {
        let mut all_args = vec!["update"];
        all_args.extend(args);
        let run = dlog.run(&all_args);

        assert_eq!((run.code, run.stderr), (Some(*code), format!("error: {}\n", message)), "{:?}", args);
        assert_eq!(dlog.content(), before);
    }

    let run = dlog.run(&["update", "-3", "-d", "14 hours"]);
    assert!(run.code == Some(1) && run.stderr.starts_with("error: Overlaps reading from "), "{:?}", run);
    assert_eq!(dlog.content(), before);

    assert!(Dlog::new().run(&["update", "-1", "coding"]).stderr.starts_with("error: There are no entries yet."));
}

#[test]
fn test_remove_asks_first() {
    let dlog = Dlog::with_last_entry();
    let before = dlog.content();
    // There is nothing to read from the standard input, which counts as a no.
    let run = dlog.run_ok(&["remove"]);

    assert!(run.stdout.starts_with("Do you want to remove entry shower from "), "{:?}", run);
    assert!(run.stdout.ends_with("(y/n) No entry removed.\n"), "{:?}", run);
    assert_eq!(dlog.content(), before);
}

#[test]
fn test_exit_code_of_wrong_arguments() {
    let dlog = Dlog::with_last_entry();
    let before = dlog.content();

    for args in &[
        vec!["fill"],
        vec!["fill", "coding", "--from", "nonsense"],
        vec!["fill", "coding", "--unknown"],
        vec!["fill", "coding", "-f", "30 minutes ago", "-t", "20 minutes ago", "-d", "10 minutes"],
        vec!["summary", "-f", "1 hour ago", "-t", "2 hours ago"],
        vec!["count", "-f", "1 hour ago", "-t", "2 hours ago"],
        vec!["summary", "-d", "-w"],
        vec!["generate-completions", "cmd"],
        vec!["unknown"],
        vec![]
    ] {
        let run = dlog.run(args);
        assert_eq!(run.code, Some(2), "{:?}: {:?}", args, run);
        assert!(!run.stderr.is_empty());
    }

    assert_eq!(dlog.content(), before);
}

#[test]
fn test_exit_code_of_other_errors() {
    let dlog = Dlog::new();
    assert_eq!(dlog.run(&["fill", "coding"]).code, Some(1));
    assert_eq!(dlog.run(&["remove", "-y"]).code, Some(1));

    dlog.run_ok(&["start"]);
    assert_eq!(dlog.run(&["start"]).code, Some(1));
}

#[test]
fn test_unreadable_file_is_not_changed() {
    let dlog = Dlog::with_last_entry();
    let content = dlog.content() + "1600000000,1600000060,\"cut off\",\"\",\"";
    fs::write(dlog.path(), &content).unwrap();

    for args in &[vec!["start"], vec!["fill", "coding"], vec!["fill", "-u"], vec!["update", "-1", "coding"], vec!["update"], vec!["update", "-1"], vec!["remove", "-y"], vec!["log", "-P"], vec!["last", "-P"], vec!["log", "--json"], vec!["summary", "-P"], vec!["count", "-P"]] {
        let run = dlog.run(args);

        assert_eq!(run.code, Some(1), "{:?}", args);
        assert_eq!(run.stdout, "");
        assert_eq!(run.stderr, "error: The entry at line 3 of the entries file can't be read.\n");
        assert_eq!(dlog.content(), content);
    }
}

#[test]
fn test_broken_entry() {
    let dlog = Dlog::with_lines(&[
        String::from("1600000000,1600000060,\"good\",\"\",\"\",\"with a\nline break\"\n"),
        String::from("1600000100,1600000050,\"coding\",\"dlog\",\"rust\",\"\"\n"),
        String::from("1600000200,1600000260,\"good\",\"\",\"\",\"\"\n")
    ]);
    let before = dlog.content();

    for args in &[vec!["start"], vec!["fill", "coding"], vec!["remove", "-y"], vec!["update", "-1", "coding"], vec!["log", "-P"], vec!["last", "-P"], vec!["log", "--json"], vec!["summary", "-P"], vec!["count", "-P"]] {
        let run = dlog.run(args);
        let time = |timestamp| in_zone(timestamp, "%Y-%m-%d %H:%M:%S");

        assert_eq!((run.code, &*run.stdout), (Some(1), ""), "{:?}", args);
        assert_eq!(run.stderr, format!(
            "error: Could not execute dlog {} due to a broken entry at line 3 (coding:dlog +rust from {} to {}): The end must not be before the start. \
             Please open the entries file at {} manually and fix the entry before continuing.\n",
            args[0], time(1_600_000_100), time(1_600_000_050), dlog.path().display()
        ));
        assert_eq!(dlog.content(), before);
    }

    for args in &[vec!["--help"], vec!["--version"], vec!["generate-completions", "zsh"]] {
        dlog.run_ok(args);
    }
}

#[test]
fn test_unsorted_file() {
    let lines = [
        line(20, 19, r#""third","","","""#),
        line(100, 98, r#""first","","","""#),
        line(60, 56, r#""second","","","""#)
    ];
    let dlog = Dlog::with_lines(&lines);

    let log = dlog.run_ok(&["log", "-P", "--from", "70 minutes ago"]).stdout;
    assert!(log.contains("second") && log.contains("third") && !log.contains("first"), "{}", log);
    assert_eq!(total(&dlog.run_ok(&["summary", "-P", "-f", "70 minutes ago"]).stdout, "Total time spent:"), "05m 00s");
    assert_eq!(total(&dlog.run_ok(&["count", "-P", "-f", "70 minutes ago"]).stdout, "Total number of entries:"), "2 entries");
    assert_eq!(dlog.content(), lines.concat());

    // The next entry starts at the end of the latest one, and the file is sorted.
    dlog.run_ok(&["fill", "coding", "-d", "1 minute"]);
    assert!(dlog.content().starts_with(&[&lines[1][..], &lines[2], &lines[0]].concat()));
    assert_eq!(dlog.last()[0], lines[0].split(',').nth(1).unwrap());
}

#[test]
fn test_old_quoting() {
    let dlog = Dlog::with_lines(&[line(20, 10, r#""coding","","","he said \"hi, there\", ok""#)]);
    let before = dlog.content();

    assert!(dlog.run_ok(&["log", "-P", "-c"]).stdout.contains("he said \"hi, there\", ok"));
    assert_eq!(dlog.content(), before);

    dlog.run_ok(&["fill", "reading", "-m", "C:\\dir\\"]);
    assert_eq!(dlog.last()[5], "C:\\dir\\");
    assert_eq!(dlog.content().lines().next().unwrap(), before.trim_end().replace("\\\"", "\"\""));
    assert_eq!(fs::read_to_string(dlog.folder.path().join("entries.bak")).unwrap(), before);
}

#[test]
fn test_fill_new_completes_incomplete_entry() {
    let dlog = Dlog::new();
    dlog.run_ok(&["start"]);
    dlog.run_ok(&["fill", "-n", "coding"]);

    assert_eq!(dlog.content().lines().count(), 1);
    assert_eq!(dlog.last()[2], "coding");
}

#[test]
fn test_fill_overlap() {
    let dlog = Dlog::with_last_entry();
    let before = dlog.content();
    let run = dlog.run(&["fill", "coding", "--from", "70 minutes ago"]);

    assert_eq!(run.code, Some(1));
    // The overlap, and not the hour that the other entry took. Less if a second passes in the test.
    assert!(run.stderr.starts_with("error: Overlaps shower from ") && (run.stderr.ends_with(" by 00h 10m 00s\n") || run.stderr.contains(" by 00h 09m 5")), "{:?}", run);
    assert_eq!(dlog.content(), before);
}

#[test]
fn test_fill_refuses_end_in_1970() {
    let dlog = Dlog::with_last_entry();
    let before = dlog.content();
    // This is 0 in UNIX seconds, which stands for a missing end.
    let run = dlog.run(&["fill", "coding", "-t", "1970-01-01T00:00:00Z"]);

    assert_eq!((run.code, &*run.stderr), (Some(1), "error: The end must not be before the start.\n"));
    assert_eq!(dlog.content(), before);
}

#[test]
fn test_fill_refuses_tag_with_comma() {
    let dlog = Dlog::with_last_entry();
    let before = dlog.content();

    assert!(dlog.run(&["fill", "coding", "+rust,tests"]).stderr.contains("A tag must not contain a comma."));
    assert_eq!(dlog.content(), before);
}

/// Zones 14 hours before and 12 hours after UTC, so that the date in at least one of them differs
/// from the date in UTC at any time.
#[cfg(unix)]
const DISTANT_ZONES: [&str; 2] = ["AAA-14", "BBB+12"];

#[cfg(unix)]
#[test]
fn test_log_groups_by_local_date() {
    let dlog = Dlog::with_lines(&[
        // 22:00 to 23:00 on June 2 in Berlin
        String::from("1591128000,1591131600,\"reading\",\"\",\"\",\"\"\n"),
        // 23:30 to 00:30
        String::from("1591133400,1591137000,\"gaming\",\"\",\"\",\"\"\n"),
        // 01:30 to 02:30 on June 3, which is on two days in UTC
        String::from("1591140600,1591144200,\"coding\",\"\",\"\",\"\"\n")
    ]);
    let stdout = dlog.run_in_zone("Europe/Berlin", &["log", "-P"]).stdout;
    let lines: Vec<&str> = stdout.lines().map(str::trim).filter(|line| !line.is_empty()).collect();

    assert_eq!(lines.len(), 5, "{}", stdout);
    assert_eq!(lines[0], "Wednesday, 3 June 2020");
    assert!(lines[1].starts_with("01:30:00 to 02:30:00 ("), "{}", stdout);
    assert_eq!(lines[2], "Tuesday, 2 June 2020");
    assert!(lines[3].starts_with("22:00:00 to 23:00:00 ("), "{}", stdout);
    assert!(lines[4].starts_with("23:30:00 to 2020-06-03 00:30:00 ("), "{}", stdout);

    let removed = dlog.run_in_zone("Europe/Berlin", &["remove", "-y"]).stdout;
    assert!(removed.contains(" from 01:30:00 to 02:30:00 ("), "{}", removed);
}

#[cfg(unix)]
#[test]
fn test_today_is_local() {
    for zone in &DISTANT_ZONES {
        let dlog = Dlog::new();
        let started = dlog.run_in_zone(zone, &["start"]).stdout;
        assert!(started.contains(" entry today at "), "{} in {}", started, zone);

        dlog.run_in_zone(zone, &["fill", "coding"]);
        let log = dlog.run_in_zone(zone, &["log", "-P"]).stdout;
        assert!(log.lines().next().unwrap().ends_with(" (today)"), "{} in {}", log, zone);
    }
}

#[cfg(unix)]
#[test]
fn test_clock_changes() {
    let dlog = Dlog::with_lines(&[String::from("1585400000,1585400060,\"shower\",\"\",\"\",\"\"\n")]);
    let before = dlog.content();
    let args = |time| vec!["fill", "coding", "--from", time, "-d", "10 minutes"];

    // The clock was set forward from 02:00 to 03:00.
    let run = Run::from(dlog.command(&args("2020-03-29 02:30")).env("TZ", "Europe/Berlin").output().unwrap());
    assert_eq!(run.code, Some(2), "{:?}", run);
    assert!(run.stderr.contains("2020-03-29 02:30:00") && run.stderr.contains("This time doesn't exist"), "{:?}", run);
    assert_eq!(dlog.content(), before);

    dlog.run_in_zone("Europe/Berlin", &args("2020-03-29 01:30"));
    assert_eq!(dlog.last()[0], "1585441800");
    dlog.run_in_zone("Europe/Berlin", &args("2020-03-29 03:30"));
    assert_eq!(dlog.last()[0], "1585445400");

    // The clock was set back from 03:00 to 02:00, so 02:30 exists twice.
    dlog.run_in_zone("Europe/Berlin", &args("2020-10-25 02:30"));
    assert_eq!(dlog.last()[0], "1603585800");
}

#[cfg(unix)]
#[test]
fn test_day_without_midnight() {
    // A zone that sets its clock forward at midnight today, and back at another day of the year
    let day = Utc::now().format("%j").to_string().parse::<i32>().unwrap() - 1;
    let zone = format!("AAA0BBB,{}/0,{}/0", day, if day < 200 { day + 100 } else { day - 100 });
    let now = Utc::now().timestamp();
    let dlog = Dlog::with_lines(&[format!("{},{},\"coding\",\"\",\"\",\"\"\n", now - 1, now)]);

    let json = json(&dlog.run_in_zone(&zone, &["summary", "-d", "--json"]));
    assert!(json["from"].as_str().unwrap().ends_with("T01:00:00+01:00"), "{} in {}", json, zone);
    for command in &["summary", "count"] {
        dlog.run_in_zone(&zone, &[command, "-P", "-d"]);
    }
}

#[test]
fn test_fill_exact_to_is_not_moved() {
    // From December 20, 10:00
    let dlog = Dlog::with_lines(&[String::from("1608454800,1608458400,\"shower\",\"\",\"\",\"\"\n")]);
    dlog.run_ok(&["fill", "coding", "--to", "2020-12-22T12:00:00+00:00"]);

    assert_eq!(dlog.last()[1], "1608638400");
}

#[test]
fn test_fill_identical_entry_can_shorten_it() {
    let dlog = Dlog::with_last_entry();
    let from: i64 = dlog.last()[0].parse().unwrap();
    let run = dlog.run_ok(&["fill", "shower", "-d", "10 minutes"]);

    assert!(run.stdout.ends_with("(10m 00s) [-50m 00s].\n"), "{:?}", run);
    assert_eq!(dlog.content().lines().count(), 2);
    assert_eq!(dlog.last()[1], (from + 600).to_string());
}

#[test]
fn test_huge_and_malformed_numbers() {
    let dlog = Dlog::with_last_entry();
    let before = dlog.content();

    for args in &[["-f", "999999 years ago"], ["-d", "9999999999999:00:00:00"], ["-d", "x:0:0:0:0"], ["-d", "999999999 years"]] {
        let run = dlog.run(&[&["fill", "coding"], &args[..]].concat());

        assert_eq!(run.code, Some(2), "{:?}: {:?}", args, run);
        assert!(run.stderr.contains("Value must be a valid positive number."), "{:?}: {:?}", args, run);
        assert_eq!(dlog.content(), before);
    }
}

#[test]
fn test_times_without_seconds() {
    let dlog = Dlog::with_last_entry();
    let filters: &[&[&str]] = &[&["-f", "yesterday at 00:00"], &["-f", "2020-01-01 10:30"], &["-f", "2020-01-01 10:30", "-t", "in 1 day"]];

    for command in &["log", "summary", "count"] {
        for filter in filters {
            let stdout = dlog.run_ok(&[&[*command, "-P"], *filter].concat()).stdout;
            assert!(stdout.contains("shower"), "{} {:?}: {}", command, filter, stdout);
        }
        assert_eq!(dlog.run(&[command, "-P", "-t", "10:30x"]).code, Some(2));
    }
}

#[test]
fn test_last_filters() {
    let dlog = entries_to_filter();

    for (filter, expected) in FILTERS {
        // Every entry is the only one of its kind, except for the two that differ in their tags.
        let mut args = vec!["last", "-P", "--tags"];
        args.extend(*filter);
        let stdout = dlog.run_ok(&args).stdout;
        let sum: u32 = DURATIONS.iter().filter(|minutes| stdout.contains(&format!("(00h {:0>2}m 00s)", minutes))).sum();

        assert_eq!(sum, *expected, "{:?}: {}", filter, stdout);
    }
}

#[test]
fn test_last() {
    let dlog = entries_to_filter();
    let stdout = dlog.run_ok(&["last", "-P"]).stdout;

    assert_eq!(stdout.matches(" to ").count(), 4, "{}", stdout);
    assert!(!stdout.contains("(00h 01m 00s)"), "{}", stdout);
    assert!(dlog.run_ok(&["last", "-P", "-c"]).stdout.contains("\n      a comment\n"));

    dlog.run_ok(&["start"]);
    assert_eq!(dlog.run_ok(&["last", "-P"]).stdout, stdout);
}

#[test]
fn test_last_of_each_activity() {
    let dlog = Dlog::with_lines(&[
        line(90, 80, r#""coding","dlog","rust","""#),
        line(70, 60, r#""lunch","","","""#),
        line(50, 40, r#""coding","ceridian","","""#),
        line(30, 20, r#""coding","","rust","""#)
    ]);
    let count = |args: &[&str]| dlog.run_ok(&[&["last", "-P"], args].concat()).stdout.matches(" to ").count();

    assert_eq!(count(&[]), 4);
    assert_eq!(count(&["--activity"]), 2);
    // The project makes no difference, but the tags do.
    assert_eq!(count(&["--activity", "--tags"]), 3);
}

#[cfg(unix)]
#[test]
fn test_names_are_aligned_after_midnight() {
    let dlog = Dlog::with_lines(&[
        // From September 13, 12:26:40 to 12:27:40, and from 23:00:00 to 01:00:00
        String::from("1600000000,1600000060,\"coding\",\"dlog\",\"\",\"\"\n"),
        String::from("1600038000,1600045200,\"reading\",\"book\",\"\",\"\"\n")
    ]);

    for command in &["log", "last"] {
        let stdout = dlog.run_ok(&[command, "-P"]).stdout;
        let end = |name: &str| stdout.lines().find_map(|line| line.find(name)).unwrap() + name.len();

        assert!(stdout.contains("23:00:00 to 2020-09-14 01:00:00"), "{}", stdout);
        assert_eq!(end("coding:dlog"), end("reading:book"), "{}", stdout);
    }
}

#[test]
fn test_log_shows_incomplete_entry() {
    let dlog = Dlog::new();
    dlog.run_ok(&["start"]);
    let stdout = dlog.run_ok(&["log", "-P"]).stdout;

    assert!(stdout.ends_with("             incomplete\n\n"), "{:?}", stdout);
}

#[test]
fn test_log_shows_tags() {
    let stdout = entries_to_filter().run_ok(&["log", "-P"]).stdout;

    assert!(stdout.contains(" multi word activity:other +multi word tag +rust\n"), "{}", stdout);
}

fn json(run: &Run) -> serde_json::Value {
    assert!(!run.stdout.contains('\u{1b}'));
    serde_json::from_str(&run.stdout).unwrap()
}

#[test]
fn test_json_entries() {
    let dlog = Dlog::with_lines(&[
        String::from("1608458400,1608462000,\"shower\",\"\",\"\",\"\"\n"),
        String::from("1608454800,1608458400,\"a:b\",\"dlog\",\"rust,c++\",\"said \"\"hi\"\"\"\n"),
        String::from("1608462000,0,\"\",\"\",\"\",\"\"\n")
    ]);
    let time = |timestamp| in_zone(timestamp, "%Y-%m-%dT%H:%M:%S%:z");
    let first = serde_json::json!({
        "from": time(1608454800), "to": time(1608458400),
        "activity": "a:b", "project": "dlog", "tags": ["rust", "c++"], "comment": "said \"hi\""
    });
    let second = serde_json::json!({
        "from": time(1608458400), "to": time(1608462000),
        "activity": "shower", "project": "", "tags": [], "comment": ""
    });
    let incomplete = serde_json::json!({
        "from": time(1608462000), "to": null, "activity": "", "project": "", "tags": [], "comment": ""
    });

    assert_eq!(json(&dlog.run_ok(&["log", "--json"])), serde_json::json!({ "entries": [first, second, incomplete] }));
    assert_eq!(json(&dlog.run_ok(&["last", "--json"])), serde_json::json!({ "entries": [first, second] }));
    assert_eq!(json(&dlog.run_ok(&["log", "--json", "shower"])), serde_json::json!({ "entries": [second] }));
    assert_eq!(json(&dlog.run_ok(&["log", "--json", "nothing"])), serde_json::json!({ "entries": [] }));
}

#[cfg(unix)]
#[test]
fn test_json_times_are_local() {
    let dlog = Dlog::with_lines(&[String::from("1608454800,1608458400,\"shower\",\"\",\"\",\"\"\n")]);
    let run = dlog.run_in_zone("Europe/Berlin", &["log", "--json"]);

    assert_eq!(json(&run)["entries"][0]["from"], "2020-12-20T10:00:00+01:00");
}

#[test]
fn test_json_statistics() {
    let dlog = entries_to_filter();
    let args = ["-f", "2020-01-01T00:00:00Z", "--json"];
    let summary = json(&dlog.run_ok(&[&["summary"], &args[..]].concat()));

    assert_eq!(summary["from"], in_zone(1577836800, "%Y-%m-%dT%H:%M:%S%:z"));
    assert_eq!(summary["total"], 31 * 60);
    assert_eq!(summary["activities"], serde_json::json!([{ "name": "activity", "value": 24 * 60 }, { "name": "multi word activity", "value": 7 * 60 }]));
    assert_eq!(summary["activityProjects"], serde_json::json!([
        { "activity": "activity", "project": "multi word project", "value": 8 * 60 },
        { "activity": "multi word activity", "project": "other", "value": 4 * 60 },
        { "activity": "multi word activity", "project": "multi word project", "value": 3 * 60 }
    ]));
    assert_eq!(summary["projects"][0], serde_json::json!({ "name": "multi word project", "value": 11 * 60 }));
    assert_eq!(summary["tags"], serde_json::json!([{ "name": "multi word tag", "value": 13 * 60 }, { "name": "rust", "value": 6 * 60 }]));
    assert_eq!(summary.as_object().unwrap().len(), 7);

    let count = json(&dlog.run_ok(&[&["count"], &args[..]].concat()));
    assert_eq!(count["total"], 5);
    // Equal values are sorted by name.
    assert_eq!(count["activityProjects"], serde_json::json!([
        { "activity": "multi word activity", "project": "multi word project", "value": 2 },
        { "activity": "activity", "project": "multi word project", "value": 1 },
        { "activity": "multi word activity", "project": "other", "value": 1 }
    ]));
}

#[test]
fn test_json_without_entries() {
    let dlog = Dlog::new();

    for command in &["log", "last"] {
        assert_eq!(dlog.run_ok(&[command, "--json"]).stdout, "{\"entries\":[]}\n");
    }
    for command in &["summary", "count"] {
        let value = json(&dlog.run_ok(&[command, "--json"]));
        assert_eq!(value["total"], 0);
        assert_eq!(value["activities"], serde_json::json!([]));
    }
}

#[test]
fn test_activity_with_colon() {
    // The library can store such an activity.
    let dlog = Dlog::with_lines(&[line(20, 10, r#""a:b","c","","""#)]);

    assert!(dlog.run_ok(&["count", "-P"]).stdout.contains("\na:b:c "));
    assert_eq!(json(&dlog.run_ok(&["count", "--json"]))["activityProjects"], serde_json::json!([{ "activity": "a:b", "project": "c", "value": 1 }]));
}

#[cfg(unix)]
#[test]
fn test_reader_that_stops_early() {
    let start = 1_600_000_000;
    let lines: Vec<String> = (0..5000).map(|i| format!("{},{},\"coding\",\"\",\"\",\"\"\n", start + i, start + i + 1)).collect();
    let dlog = Dlog::with_lines(&lines);

    for args in &[vec!["log"], vec!["log", "--json"], vec!["generate-completions", "zsh"]] {
        let mut child = dlog.command(args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        drop(child.stdout.take());
        let run = Run::from(child.wait_with_output().unwrap());

        assert!(run.code == Some(0) && run.stderr.is_empty(), "{:?}: {:?}", args, run);
    }
}

#[test]
fn test_help() {
    let dlog = Dlog::new();
    assert!(dlog.run_ok(&["--version"]).stdout.starts_with("dlog "));

    for args in &[vec!["--help"], vec!["-h"], vec!["log", "-h"], vec!["summary", "--help"], vec!["remove", "--help"]] {
        let output = dlog.command(args).output().unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();

        assert!(output.status.success() && stdout.contains("Usage: dlog"), "{:?}: {}", args, stdout);
        assert!(!stdout.contains('\u{1b}'), "{:?} is colored", args);
    }
}

#[test]
fn test_generate_completions() {
    for shell in &["bash", "zsh", "fish", "powershell", "elvish"] {
        let stdout = Dlog::new().run_ok(&["generate-completions", shell]).stdout;
        assert!(stdout.contains("dlog") && stdout.contains("no-pager"), "{}", shell);
    }
}
