//! Everything that can be done with the entries. The entries must be sorted by their start,
//! which `Store` takes care of. If an operation fails, the entries are unchanged.

use chrono::{DateTime, Duration, Local, Timelike, Utc};

use crate::{entries::Entry, errors::Error};

/// How far a time can be in the future when the entries are read. They can come from a program
/// with another clock: those of Windows and WSL differ.
const CLOCK_TOLERANCE_MINUTES: i64 = 5;

/// The values for `fill`. What is not given comes from the last entry, or stays empty.
#[derive(Debug, Clone, Default)]
pub struct FillRequest {
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub activity: String,
    pub project: String,
    pub tags: Vec<String>,
    pub comment: Option<String>,
    /// Updates the last entry instead of adding a new one.
    pub is_update: bool,
    /// Adds a new entry even if its content is identical to the last one.
    pub is_new: bool
}

/// The result of `fill`.
#[derive(Debug)]
pub struct Filled {
    pub entry: Entry,
    /// The last entry as it was before, if it was updated.
    pub previous: Option<Entry>
}

impl FillRequest {
    /// Creates the entry with its start and the last entry, if that is to be updated.
    /// The end is not set yet.
    fn resolve(&self, entries: &[Entry]) -> Result<(Entry, Option<Entry>), Error> {
        let last = entries.last();

        // An incomplete entry exists to say when the next entry starts.
        if let Some(last) = last.filter(|last| last.is_incomplete() && self.from.is_some()) {
            return Err(Error::IncompleteStart(last.from));
        }

        let is_update = self.is_update || last.map_or(false, Entry::is_incomplete);
        let mut entry = match last {
            Some(last) if is_update => last.clone(),
            None if self.is_update || self.from.is_none() => return Err(Error::NoEntry),
            _ => Entry::new()
        };

        if !self.activity.is_empty() {
            entry.activity = self.activity.clone();
        }
        if !self.project.is_empty() {
            entry.project = self.project.clone();
        }
        if !self.tags.is_empty() {
            entry.tags = self.tags.clone();
        }
        if let Some(comment) = &self.comment {
            entry.comment = comment.clone();
        }

        let mut previous = None;

        if let Some(last) = last {
            let extends = !self.is_new && entry.content_equals(last) && self.from.map_or(true, |from| from == last.from);

            if is_update || extends {
                entry.from = last.from;
                previous = Some(last.clone());
            } else {
                entry.from = last.to;
            }
        }

        if let Some(from) = self.from {
            entry.from = from;
        }

        Ok((entry, previous))
    }

    /// Gets the start of the entry that `fill` would create or update.
    pub fn start(&self, entries: &[Entry]) -> Result<DateTime<Utc>, Error> {
        self.resolve(entries).map(|(entry, _)| entry.from)
    }
}

/// Adds an incomplete entry.
pub fn start(entries: &mut Vec<Entry>, now: DateTime<Utc>) -> Result<Entry, Error> {
    if entries.last().map_or(false, Entry::is_incomplete) {
        return Err(Error::Incomplete);
    }

    let entry = Entry { from: now.with_nanosecond(0).unwrap_or(now), ..Entry::new() };
    check_overlaps(&entry, entries.iter())?;
    entries.push(entry.clone());

    Ok(entry)
}

/// Fills the time from the end of the last entry until now, or the given times.
///
/// An incomplete last entry is completed, and no start can be given then. If the content is
/// identical to that of the last entry and no start is given, the last entry is extended,
/// unless `is_new` is set.
pub fn fill(entries: &mut Vec<Entry>, request: &FillRequest) -> Result<Filled, Error> {
    let (mut entry, previous) = request.resolve(entries)?;
    entry.to = request.to.unwrap_or_else(|| Utc::now().with_nanosecond(0).unwrap());

    // An end of 0 would make the entry incomplete.
    if entry.is_incomplete() {
        return Err(Error::Invalid(String::from("The end must not be before the start.")));
    }

    check_valid(&entry, Utc::now())?;
    let others = if previous.is_some() { &entries[..entries.len() - 1] } else { &entries[..] };
    check_overlaps(&entry, others.iter())?;

    if previous.is_some() {
        entries.pop();
    }
    entries.push(entry.clone());

    Ok(Filled { entry, previous })
}

/// Replaces the entry with the given index.
pub fn edit(entries: &mut Vec<Entry>, index: usize, entry: Entry) -> Result<(), Error> {
    let previous = entries.get(index).ok_or(Error::NoEntry)?;

    if entry.is_incomplete() && !previous.is_incomplete() {
        return Err(Error::Invalid(String::from("A complete entry can't be made incomplete again.")));
    }

    check_valid(&entry, Utc::now())?;

    if entry.from != previous.from || entry.to != previous.to {
        let others = entries.iter().enumerate().filter(|(i, _)| *i != index).map(|(_, other)| other);
        check_overlaps(&entry, others)?;
    }

    entries[index] = entry;

    Ok(())
}

/// Removes the entry with the given index.
pub fn remove(entries: &mut Vec<Entry>, index: usize) -> Result<Entry, Error> {
    if index >= entries.len() {
        return Err(Error::NoEntry);
    }

    Ok(entries.remove(index))
}

/// Fails if the entry with the given index is not the expected one, which means that
/// the entries were changed since they were read.
pub fn check_expected(entries: &[Entry], index: usize, expected: &Entry) -> Result<(), Error> {
    if entries.get(index) == Some(expected) { Ok(()) } else { Err(Error::Changed) }
}

/// Finds the first entry that breaks the rules. Returns its index and the reason,
/// and if it overlaps another entry, the index of that one.
pub fn find_broken(entries: &[Entry]) -> Option<(usize, String, Option<usize>)> {
    let latest = Utc::now() + Duration::minutes(CLOCK_TOLERANCE_MINUTES);
    // Of the entries before, the one that ends last. If any of them overlaps, this one does.
    let mut longest: Option<(usize, &Entry)> = None;

    for (index, entry) in entries.iter().enumerate() {
        if let Err(error) = check_valid(entry, latest) {
            return Some((index, error.to_string(), None));
        }

        if let Some((other_index, other)) = longest {
            if let Err(error) = check_overlaps(entry, std::iter::once(other)) {
                return Some((index, error.to_string(), Some(other_index)));
            }
        }

        if longest.map_or(true, |(_, longest)| longest.end() < entry.end()) {
            longest = Some((index, entry));
        }
    }

    None
}

/// Fails if the entry breaks a rule. None of its times can be after `latest`.
fn check_valid(entry: &Entry, latest: DateTime<Utc>) -> Result<(), Error> {
    let message = if entry.from.timestamp() <= 0 {
        "The start is missing."
    } else if entry.from > latest {
        "The start must not be in the future."
    } else if !entry.is_incomplete() && entry.to < entry.from {
        "The end must not be before the start."
    } else if entry.to > latest {
        "The end must not be in the future."
    } else if !entry.is_incomplete() && entry.activity.is_empty() {
        "The activity must not be empty."
    } else if entry.tags.iter().any(String::is_empty) {
        "A tag must not be empty."
    } else if entry.tags.iter().any(|tag| tag.contains(',')) {
        "A tag must not contain a comma."
    } else {
        return Ok(());
    };

    Err(Error::Invalid(message.to_owned()))
}

/// Fails if the entry overlaps one of the others.
fn check_overlaps<'a>(entry: &Entry, others: impl Iterator<Item = &'a Entry>) -> Result<(), Error> {
    for other in others {
        if entry.overlaps(other) {
            return Err(Error::Invalid(describe_overlap(entry, other, "")));
        }
    }

    Ok(())
}

/// Describes how the entry overlaps the other one, and for how long.
/// `location` is put after the other entry and says where to find it.
pub fn describe_overlap(entry: &Entry, other: &Entry, location: &str) -> String {
    let seconds = (entry.end().min(other.end()) - entry.from.max(other.from)).num_seconds();

    format!("Overlaps {}{} by {:0>2}h {:0>2}m {:0>2}s", describe(other), location, seconds / 3600, seconds / 60 % 60, seconds % 60)
}

/// Describes an entry for an error message, without colors.
fn describe(entry: &Entry) -> String {
    let from = entry.from.with_timezone(&Local);

    if entry.is_incomplete() {
        return format!("the incomplete entry started at {}", from.format("%Y-%m-%d %H:%M:%S"));
    }

    let to = entry.to.with_timezone(&Local);
    let to_format = if from.date_naive() == to.date_naive() { "%H:%M:%S" } else { "%Y-%m-%d %H:%M:%S" };
    let separator = if entry.project.is_empty() { "" } else { ":" };
    let is_today = from.naive_local().date() == Local::now().naive_local().date();
    let from_format = if is_today { "%H:%M:%S" } else { "%Y-%m-%d %H:%M:%S" };

    format!("{}{}{} from {} to {}", entry.activity, separator, entry.project, from.format(from_format), to.format(to_format))
}

#[cfg(test)]
mod test {
    use chrono::TimeZone;

    use super::*;

    fn now() -> DateTime<Utc> {
        Utc::now().with_nanosecond(0).unwrap()
    }

    fn ago(minutes: i64) -> DateTime<Utc> {
        now() - Duration::minutes(minutes)
    }

    /// Creates an entry with times in minutes before now.
    fn entry(from: i64, to: i64, activity: &str) -> Entry {
        Entry { from: ago(from), to: ago(to), activity: activity.to_owned(), ..Entry::new() }
    }

    fn incomplete(from: i64) -> Entry {
        Entry { from: ago(from), ..Entry::new() }
    }

    fn request(activity: &str) -> FillRequest {
        FillRequest { activity: activity.to_owned(), ..FillRequest::default() }
    }

    fn assert_invalid<T: std::fmt::Debug>(result: Result<T, Error>, expected: &str) {
        match result {
            Err(Error::Invalid(message)) => assert!(message.contains(expected), "{}", message),
            result => panic!("{:?}", result)
        }
    }

    #[test]
    fn test_start() {
        let mut entries = vec![entry(20, 10, "a")];
        let started = start(&mut entries, now()).unwrap();

        assert!(started.is_incomplete());
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1], started);
        assert!(matches!(start(&mut entries, now()), Err(Error::Incomplete)));
        assert_eq!(entries.len(), 2);
    }

    #[test]
    fn test_start_without_entries() {
        let mut entries = Vec::new();
        let now = now();

        assert_eq!(start(&mut entries, now).unwrap().from, now);
    }

    #[test]
    fn test_fill_without_entries() {
        let mut entries = Vec::new();
        assert!(matches!(fill(&mut entries, &request("a")), Err(Error::NoEntry)));

        let update = FillRequest { from: Some(ago(5)), is_update: true, ..request("a") };
        assert!(matches!(fill(&mut entries, &update), Err(Error::NoEntry)));
        assert!(entries.is_empty());

        fill(&mut entries, &FillRequest { from: Some(ago(5)), ..request("a") }).unwrap();
        assert_eq!(entries[0].from, ago(5));
    }

    #[test]
    fn test_fill_adds_entry() {
        let mut entries = vec![entry(20, 10, "a")];
        let filled = fill(&mut entries, &request("b")).unwrap();

        assert!(filled.previous.is_none());
        assert_eq!(filled.entry.from, entries[0].to);
        assert_eq!(entries, vec![entries[0].clone(), filled.entry]);
    }

    #[test]
    fn test_fill_uses_exact_times() {
        let mut entries = vec![entry(5000, 4900, "a")];
        let filled = fill(&mut entries, &FillRequest { to: Some(ago(10)), ..request("b") }).unwrap();

        // More than a day after the start
        assert_eq!(filled.entry.to, ago(10));
    }

    #[test]
    fn test_fill_extends_identical_entry() {
        let mut entries = vec![entry(30, 20, "a"), entry(20, 10, "b")];
        let last = entries[1].clone();
        let filled = fill(&mut entries, &request("b")).unwrap();

        assert_eq!(filled.previous, Some(last.clone()));
        assert_eq!(filled.entry.from, last.from);
        assert_eq!(entries.len(), 2);

        // Not if it says otherwise, or if a start is given
        for request in &[FillRequest { is_new: true, ..request("b") }, FillRequest { from: Some(ago(5)), ..request("b") }] {
            let mut entries = vec![last.clone()];
            assert!(fill(&mut entries, request).unwrap().previous.is_none());
            assert_eq!(entries.len(), 2);
        }
    }

    #[test]
    fn test_fill_always_completes_incomplete_entry() {
        for is_new in &[false, true] {
            let mut entries = vec![entry(30, 20, "a"), incomplete(15)];
            let filled = fill(&mut entries, &FillRequest { is_new: *is_new, ..request("a") }).unwrap();

            assert!(filled.previous.unwrap().is_incomplete());
            assert_eq!(filled.entry.from, entries[1].from);
            assert_eq!(entries.len(), 2);
            assert!(!entries[1].is_incomplete());
        }
    }

    #[test]
    fn test_fill_refuses_start_after_incomplete_entry() {
        for (from, is_update) in &[(15, false), (15, true), (10, false), (30, false)] {
            let mut entries = vec![entry(60, 50, "a"), incomplete(15)];
            let before = entries.clone();
            let request = FillRequest { from: Some(ago(*from)), is_update: *is_update, ..request("b") };

            assert!(matches!(request.start(&entries), Err(Error::IncompleteStart(start)) if start == before[1].from));
            assert!(matches!(fill(&mut entries, &request), Err(Error::IncompleteStart(_))));
            assert_eq!(entries, before);
        }
    }

    #[test]
    fn test_find_broken() {
        let good = [entry(60, 50, "a"), entry(50, 50, "b"), entry(50, 40, "c"), incomplete(20)];
        assert_eq!(find_broken(&good), None);
        assert_eq!(find_broken(&[]), None);
        // The clock of another program can be ahead.
        assert_eq!(find_broken(&[entry(10, -4, "a")]), None);
        assert_eq!(find_broken(&[entry(10, 5, "a"), incomplete(-4)]), None);

        for (broken, reason) in vec![
            (Entry { from: DateTime::UNIX_EPOCH, ..entry(0, 5, "x") }, "The start is missing."),
            (entry(30, 31, "x"), "The end must not be before the start."),
            (entry(30, -6, "x"), "The end must not be in the future."),
            (incomplete(-6), "The start must not be in the future."),
            (entry(30, 25, ""), "The activity must not be empty."),
            (Entry { tags: vec![String::from("a"), String::new()], ..entry(30, 25, "x") }, "A tag must not be empty."),
            (Entry { tags: vec![String::new()], ..incomplete(30) }, "A tag must not be empty.")
        ] {
            assert_eq!(find_broken(&[broken.clone()]), Some((0, String::from(reason), None)));
            assert_eq!(find_broken(&[good[0].clone(), broken]), Some((1, String::from(reason), None)));
        }
    }

    #[test]
    fn test_find_broken_overlap() {
        let overlap = |entries: &[Entry]| find_broken(entries).map(|(index, reason, other)| {
            assert!(reason.starts_with("Overlaps "), "{}", reason);
            (index, reason.split(' ').nth(1).unwrap().to_owned(), other.unwrap())
        });
        let found = |index, name, other| Some((index, String::from(name), other));

        assert_eq!(overlap(&[entry(60, 40, "a"), entry(50, 30, "b")]), found(1, "a", 0));
        // Not only the entry right before it
        assert_eq!(overlap(&[entry(60, 10, "a"), entry(60, 60, "b"), entry(20, 15, "c")]), found(2, "a", 0));
        assert_eq!(overlap(&[entry(60, 50, "a"), incomplete(40), entry(20, 10, "c")]), found(2, "the", 1));
        assert_eq!(overlap(&[incomplete(40), incomplete(30)]), found(1, "the", 0));
    }

    #[test]
    fn test_start_refuses_overlap() {
        // Possible if the clock of another program is ahead.
        let mut entries = vec![entry(10, -2, "a")];
        assert_invalid(start(&mut entries, now()), "Overlaps a from ");
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn test_fill_overlap() {
        let entries = vec![entry(60, 50, "a"), entry(40, 30, "b"), entry(20, 10, "c")];

        for (from, to, name) in &[(55, 45, Some("a")), (65, 55, Some("a")), (58, 52, Some("a")), (70, 5, Some("a")), (45, 35, Some("b")),
                                  (15, 5, Some("c")), (50, 40, None), (45, 42, None), (30, 20, None), (70, 60, None), (10, 0, None)] {
            let mut changed = entries.clone();
            let result = fill(&mut changed, &FillRequest { from: Some(ago(*from)), to: Some(ago(*to)), ..request("new") });

            if let Some(name) = name {
                assert_invalid(result, &format!("Overlaps {} from ", name));
                assert_eq!(changed, entries);
            } else {
                assert!(result.is_ok(), "{} to {}: {:?}", from, to, result);
            }
        }
    }

    #[test]
    fn test_overlap_message() {
        let from = Local.with_ymd_and_hms(2020, 6, 3, 13, 10, 0).unwrap().with_timezone(&Utc);
        let mut other = Entry { from, to: from + Duration::seconds(17_142), project: String::from("customer documentation"), ..entry(0, 0, "work") };
        let new = FillRequest { from: Some(from), to: Some(from + Duration::seconds(1)), ..request("new") };

        assert_invalid(fill(&mut vec![other.clone()], &new), "Overlaps work:customer documentation from 2020-06-03 13:10:00 to 17:55:42 by 00h 00m 01s");

        other.project = String::new();
        other.to = from + Duration::hours(24);
        assert_invalid(fill(&mut vec![other], &new), "Overlaps work from 2020-06-03 13:10:00 to 2020-06-04 13:10:00 by 00h 00m 01s");
    }

    #[test]
    fn test_overlap_duration() {
        let overlap = |entry: &Entry, other: &Entry| describe_overlap(entry, other, "").rsplit(" by ").next().unwrap().to_owned();

        for (from, to, expected) in &[(70, 55, "00h 05m 00s"), (35, 20, "00h 05m 00s"), (50, 40, "00h 10m 00s"), (200, 10, "00h 30m 00s")] {
            assert_eq!(overlap(&entry(*from, *to, "a"), &entry(60, 30, "b")), *expected);
            assert_eq!(overlap(&entry(60, 30, "b"), &entry(*from, *to, "a")), *expected);
        }
        // An incomplete entry lasts until now.
        assert_eq!(overlap(&entry(100, 20, "a"), &incomplete(90)), "01h 10m 00s");
        assert_eq!(overlap(&entry(3000, 0, "a"), &entry(2000, 0, "b")), "33h 20m 00s");
    }

    #[test]
    fn test_overlap_date() {
        let now = now();
        // Both start now, so that this also works right after midnight.
        let today = Entry { from: now, to: now, ..entry(0, 0, "a") };
        let time = now.with_timezone(&Local).format("%H:%M:%S").to_string();
        let message = describe_overlap(&today, &today, "");
        assert!(message.starts_with(&format!("Overlaps a from {} to {} by ", time, time)), "{}", message);

        let start = ago(3 * 24 * 60);
        let message = describe_overlap(&today, &Entry { from: start, ..today.clone() }, " at line 7");
        let expected = format!("Overlaps a from {} to {} at line 7 by ",
            start.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S"), now.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S"));
        assert!(message.starts_with(&expected), "{}", message);
    }

    #[test]
    fn test_fill_invalid() {
        let from = Some(ago(5));

        for (request, message) in &[
            (request(""), "The activity must not be empty."),
            (FillRequest { from: Some(now() + Duration::minutes(5)), ..request("a") }, "The start must not be in the future."),
            (FillRequest { to: Some(now() + Duration::minutes(5)), ..request("a") }, "The end must not be in the future."),
            (FillRequest { from, to: Some(ago(6)), ..request("a") }, "The end must not be before the start."),
            (FillRequest { from: Some(DateTime::UNIX_EPOCH), to: Some(Utc.timestamp_opt(5, 0).unwrap()), ..request("a") }, "The start is missing."),
            (FillRequest { tags: vec![String::from("b,c")], ..request("a") }, "A tag must not contain a comma."),
            (FillRequest { tags: vec![String::new()], ..request("a") }, "A tag must not be empty.")
        ] {
            let mut entries = vec![entry(20, 10, "a")];
            assert_invalid(fill(&mut entries, request), message);
            assert_eq!(entries, vec![entry(20, 10, "a")]);
        }
    }

    #[test]
    fn test_edit() {
        let mut entries = vec![entry(60, 50, "a"), entry(40, 30, "b"), entry(20, 10, "c")];
        let new = Entry { project: String::from("d"), ..entry(50, 20, "changed") };
        edit(&mut entries, 1, new.clone()).unwrap();

        assert_eq!(entries, vec![entry(60, 50, "a"), new, entry(20, 10, "c")]);
        assert!(matches!(edit(&mut entries, 3, entry(5, 4, "d")), Err(Error::NoEntry)));
    }

    #[test]
    fn test_edit_overlap() {
        let mut entries = vec![entry(60, 50, "a"), entry(40, 30, "b"), entry(20, 10, "c")];
        let before = entries.clone();

        assert_invalid(edit(&mut entries, 1, entry(51, 30, "b")), "Overlaps a from ");
        assert_invalid(edit(&mut entries, 1, entry(40, 19, "b")), "Overlaps c from ");
        assert_eq!(entries, before);
    }

    #[test]
    fn test_incomplete_entry_overlaps_until_now() {
        let mut entries = vec![entry(60, 50, "a"), incomplete(20)];

        assert_invalid(edit(&mut entries, 0, entry(60, 10, "a")), "Overlaps the incomplete entry started at ");
        assert_invalid(edit(&mut entries, 1, incomplete(55)), "Overlaps a from ");
        edit(&mut entries, 1, incomplete(50)).unwrap();
    }

    #[test]
    fn test_edit_incomplete_entry() {
        let mut entries = vec![incomplete(20)];

        let still_incomplete = Entry { activity: String::from("a"), ..incomplete(20) };
        edit(&mut entries, 0, still_incomplete.clone()).unwrap();
        assert_eq!(entries, vec![still_incomplete]);

        assert_invalid(edit(&mut entries, 0, entry(20, 10, "")), "The activity must not be empty.");
        edit(&mut entries, 0, entry(20, 10, "a")).unwrap();
        assert_invalid(edit(&mut entries, 0, incomplete(20)), "can't be made incomplete again");
        assert_eq!(entries, vec![entry(20, 10, "a")]);
    }

    #[test]
    fn test_edit_invalid() {
        let mut entries = vec![entry(20, 10, "a")];

        assert_invalid(edit(&mut entries, 0, entry(20, 21, "a")), "The end must not be before the start.");
        assert_invalid(edit(&mut entries, 0, entry(20, -5, "a")), "The end must not be in the future.");
        assert_invalid(edit(&mut entries, 0, entry(-5, -5, "a")), "The start must not be in the future.");
        assert_invalid(edit(&mut entries, 0, Entry { tags: vec![String::from("b,c")], ..entry(20, 10, "a") }), "comma");
    }

    #[test]
    fn test_remove() {
        let mut entries = vec![entry(60, 50, "a"), entry(40, 30, "b")];

        assert!(matches!(remove(&mut entries, 2), Err(Error::NoEntry)));
        assert_eq!(remove(&mut entries, 0).unwrap().activity, "a");
        assert_eq!(entries, vec![entry(40, 30, "b")]);
    }

    #[test]
    fn test_check_expected() {
        let entries = vec![entry(60, 50, "a"), entry(40, 30, "b")];

        assert!(check_expected(&entries, 1, &entries[1]).is_ok());
        assert!(matches!(check_expected(&entries, 0, &entries[1]), Err(Error::Changed)));
        assert!(matches!(check_expected(&entries, 2, &entries[1]), Err(Error::Changed)));
    }
}
