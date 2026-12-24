use std::{fs::{self, File}, io::{ErrorKind, Write}, path::PathBuf};

use chrono::{DateTime, Local, Utc};

use crate::{entries::{Entry, ParsedFile, parse, to_csv}, errors::Error, lock::{Lock, retry}, operations};

const ENTRY_FILE: &str = "entries";
const TEMPORARY_FILE: &str = "entries.tmp";
/// A copy of the entries file from before its quoting was converted.
const BACKUP_FILE: &str = "entries.bak";

/// The entries in a data folder.
pub struct Store {
    folder: PathBuf
}

impl Store {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self { folder: folder.into() }
    }

    /// Reads all entries, sorted by their start. A missing file means that there are none.
    /// Fails if any of the entries breaks the rules.
    pub fn read(&self) -> Result<Vec<Entry>, Error> {
        self.read_file().map(|(_, file)| file.entries)
    }

    /// Reads the entries again, changes them with the given operation, and writes them.
    /// Returns all entries after the change. If anything fails, the file stays as it is.
    /// Changes by other programs have to wait in the meantime.
    pub fn change<E: From<Error>>(&self, operation: impl FnOnce(&mut Vec<Entry>) -> Result<(), E>) -> Result<Vec<Entry>, E> {
        let lock = Lock::acquire(&self.folder).map_err(Error::from)?;
        let (text, mut file) = self.read_file()?;

        operation(&mut file.entries)?;
        file.entries.sort_by_key(|entry| entry.from);

        if file.has_old_quoting && !self.folder.join(BACKUP_FILE).exists() {
            self.write_file(&lock, BACKUP_FILE, &text)?;
        }

        self.write_file(&lock, ENTRY_FILE, &to_csv(&file.entries))?;

        Ok(file.entries)
    }

    /// Reads the text of the entries file and the entries in it, sorted by their start.
    fn read_file(&self) -> Result<(String, ParsedFile), Error> {
        let path = self.folder.join(ENTRY_FILE);
        let bytes = match retry(|| fs::read(&path)) {
            Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
            result => result?
        };

        let text = String::from_utf8(bytes).map_err(|error| {
            let valid = &error.as_bytes()[..error.utf8_error().valid_up_to()];
            Error::Unreadable(valid.split(|byte| *byte == b'\n').count())
        })?;

        let mut file = parse(&text)?;
        // The lines have to stay with their entries.
        let mut sorted: Vec<_> = file.entries.into_iter().zip(file.lines).collect();
        sorted.sort_by_key(|(entry, _)| entry.from);
        let (entries, lines) = sorted.into_iter().unzip();
        file.entries = entries;
        file.lines = lines;

        if let Some((index, reason, overlapped)) = operations::find_broken(&file.entries) {
            let reason = overlapped.map_or(reason, |other| {
                operations::describe_overlap(&file.entries[index], &file.entries[other], &format!(" at line {}", file.lines[other]))
            });

            return Err(Error::Broken(format!(
                "broken entry at line {} ({}): {}. Please open the entries file at {} manually and fix the entry before continuing.",
                file.lines[index], describe(&file.entries[index]), reason.trim_end_matches('.'), path.display()
            )));
        }

        Ok((text, file))
    }

    /// Replaces a file in one step, so that it is never written only in part.
    /// If it is a symbolic link, replaces the file that the link points to.
    fn write_file(&self, lock: &Lock, name: &str, text: &str) -> Result<(), Error> {
        // Before it as well, or this could damage the temporary file of another program.
        lock.check()?;

        let path = self.folder.join(name);
        let path = fs::canonicalize(&path).unwrap_or(path);
        let temporary_path = path.with_file_name(TEMPORARY_FILE);
        let mut file = File::create(&temporary_path)?;

        if let Ok(metadata) = fs::metadata(&path) {
            file.set_permissions(metadata.permissions())?;
        }

        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        // Windows can't rename an open file.
        drop(file);

        lock.check()?;

        Ok(retry(|| fs::rename(&temporary_path, &path))?)
    }
}

/// Describes a broken entry with everything that it has except for its comment.
fn describe(entry: &Entry) -> String {
    let separator = if entry.project.is_empty() { "" } else { ":" };
    let mut parts = vec![format!("{}{}{}", entry.activity, separator, entry.project)];
    parts.extend(entry.tags.iter().map(|tag| format!("+{}", tag)));

    for (word, time) in &[("from", entry.from), ("to", entry.to)] {
        if time.timestamp() != 0 {
            parts.push(format!("{} {}", word, format_time(time)));
        }
    }

    parts.retain(|part| !part.is_empty());

    if parts.is_empty() { String::from("empty") } else { parts.join(" ") }
}

fn format_time(time: &DateTime<Utc>) -> String {
    time.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S").to_string()
}

#[cfg(test)]
mod test {
    use chrono::{TimeZone, Utc};
    use tempfile::TempDir;

    use super::*;

    const LINE: &str = "10,20,\"a\",\"\",\"\",\"\"\n";
    const OLD_LINE: &str = "30,40,\"b\",\"\",\"\",\"said \\\"hi\\\"\"\n";

    /// Creates a data folder with the given entries file.
    fn store_with(content: impl AsRef<[u8]>) -> (TempDir, Store) {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join(ENTRY_FILE), content).unwrap();
        let store = Store::new(folder.path());

        (folder, store)
    }

    fn read(folder: &TempDir, name: &str) -> String {
        fs::read_to_string(folder.path().join(name)).unwrap()
    }

    fn entry(from: i64) -> Entry {
        Entry { from: Utc.timestamp_opt(from, 0).unwrap(), to: Utc.timestamp_opt(from + 1, 0).unwrap(), activity: String::from("new"), ..Entry::new() }
    }

    fn add(from: i64) -> impl FnOnce(&mut Vec<Entry>) -> Result<(), Error> {
        move |entries| {
            entries.push(entry(from));
            Ok(())
        }
    }

    #[test]
    fn test_missing_file() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::new(folder.path());

        assert!(store.read().unwrap().is_empty());
        assert_eq!(store.change(add(1)).unwrap(), vec![entry(1)]);
        assert_eq!(store.read().unwrap(), vec![entry(1)]);
    }

    #[test]
    fn test_missing_folder() {
        let folder = tempfile::tempdir().unwrap();
        let missing = folder.path().join("missing");
        let store = Store::new(&missing);

        assert!(store.read().unwrap().is_empty());
        assert!(matches!(store.change(add(1)), Err(Error::Io(_))));
        assert!(!missing.exists());
    }

    #[test]
    fn test_read_fails() {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join(ENTRY_FILE)).unwrap();

        assert!(matches!(Store::new(folder.path()).read(), Err(Error::Io(_))));
    }

    #[test]
    fn test_unreadable_file_is_not_changed() {
        let mut invalid_utf_8 = LINE.as_bytes().to_vec();
        invalid_utf_8.extend(b"30,40,\"\xff\",\"\",\"\",\"\"\n");
        let cut_off = format!("{}30,40,\"b\",\"\",\"", LINE).into_bytes();

        for content in vec![cut_off, invalid_utf_8] {
            let (folder, store) = store_with(&content);

            assert!(matches!(store.read(), Err(Error::Unreadable(2))));
            assert!(matches!(store.change(add(1)), Err(Error::Unreadable(2))));
            assert_eq!(fs::read(folder.path().join(ENTRY_FILE)).unwrap(), content);
            assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
        }
    }

    #[test]
    fn test_broken_entry() {
        let time = |timestamp| format_time(&Utc.timestamp_opt(timestamp, 0).unwrap());
        let good = "1600000000,1600000060,\"good\",\"\",\"\",\"\"\n";

        for (line, expected) in &[
            ("1500000060,1500000000,\"coding\",\"dlog\",\"rust,c++\",\"\"\n",
                format!("coding:dlog +rust +c++ from {} to {}): The end must not be before the start. ", time(1_500_000_060), time(1_500_000_000))),
            ("1700000000,1700000060,\"\",\"dlog\",\"\",\"\"\n",
                format!(":dlog from {} to {}): The activity must not be empty. ", time(1_700_000_000), time(1_700_000_060))),
            ("1700000000,0,\"\",\"\",\"a,,b\",\"\"\n", format!("+a + +b from {}): A tag must not be empty. ", time(1_700_000_000))),
            ("0,0,\"\",\"\",\"\",\"\"\n", String::from("empty): The start is missing. "))
        ] {
            let content = format!("{}{}", good, line);
            let (folder, store) = store_with(&content);
            // The line in the file, wherever the entry is after sorting
            let expected = format!("There is a broken entry at line 2 ({}Please open the entries file at {} manually and fix the entry before continuing.",
                expected, folder.path().join(ENTRY_FILE).display());

            for result in vec![store.read(), store.change(add(1))] {
                match result {
                    Err(error @ Error::Broken(_)) => assert_eq!(error.to_string(), expected),
                    result => panic!("{:?}", result)
                }
            }
            assert_eq!(read(&folder, ENTRY_FILE), content);
            assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
        }
    }

    #[test]
    fn test_overlap_names_both_lines() {
        // Not sorted, with an empty line and with a line break in a comment
        let (_folder, store) = store_with("1600000050,1600000070,\"second\",\"\",\"\",\"with a\nline break\"\n\n\
            1600000000,1600000060,\"first\",\"\",\"\",\"\"\n");
        let message = store.read().unwrap_err().to_string();

        assert!(message.starts_with("There is a broken entry at line 1 (second from "), "{}", message);
        assert!(message.contains("): Overlaps first from ") && message.contains(" at line 4 by 00h 00m 10s. Please open "), "{}", message);
    }

    #[test]
    fn test_parallel_changes() {
        let (folder, _) = store_with("");
        let threads: Vec<_> = (0..8).map(|thread| {
            let store = Store::new(folder.path());
            std::thread::spawn(move || for i in 0..10 {
                store.change(add(1 + thread * 100 + i * 2)).unwrap();
            })
        }).collect();

        for thread in threads {
            thread.join().unwrap();
        }
        assert_eq!(Store::new(folder.path()).read().unwrap().len(), 80);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn test_lost_lock_changes_nothing() {
        let (folder, store) = store_with(LINE);
        let result = store.change(|entries| {
            // As if another program had taken over the lock in the meantime
            fs::write(folder.path().join("entries.lock"), "other").unwrap();
            add(1)(entries)
        });

        assert!(matches!(result, Err(Error::Io(_))));
        assert_eq!(read(&folder, ENTRY_FILE), LINE);
        assert_eq!(read(&folder, "entries.lock"), "other");
    }

    #[cfg(unix)]
    #[test]
    fn test_symbolic_link_and_permissions() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let (target, _) = store_with(LINE);
        let target_path = target.path().join(ENTRY_FILE);
        fs::set_permissions(&target_path, fs::Permissions::from_mode(0o600)).unwrap();
        let folder = tempfile::tempdir().unwrap();
        symlink(&target_path, folder.path().join(ENTRY_FILE)).unwrap();

        Store::new(folder.path()).change(add(1)).unwrap();

        assert!(fs::symlink_metadata(folder.path().join(ENTRY_FILE)).unwrap().file_type().is_symlink());
        assert_eq!(read(&target, ENTRY_FILE).lines().count(), 2);
        assert_eq!(fs::metadata(&target_path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::read_dir(target.path()).unwrap().count(), 1);
    }

    #[test]
    fn test_failed_operation_changes_nothing() {
        let (folder, store) = store_with(OLD_LINE);
        let result = store.change(|entries| {
            entries.clear();
            Err(Error::NoEntry)
        });

        assert!(matches!(result, Err(Error::NoEntry)));
        assert_eq!(read(&folder, ENTRY_FILE), OLD_LINE);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn test_sorts_by_start() {
        let (folder, store) = store_with("30,40,\"c\",\"\",\"\",\"\"\n10,20,\"a\",\"\",\"\",\"\"\n10,10,\"b\",\"\",\"\",\"\"\n");
        let activities: Vec<String> = store.read().unwrap().into_iter().map(|entry| entry.activity).collect();
        assert_eq!(activities, vec!["a", "b", "c"]);

        store.change(add(25)).unwrap();
        assert_eq!(read(&folder, ENTRY_FILE), "10,20,\"a\",\"\",\"\",\"\"\n10,10,\"b\",\"\",\"\",\"\"\n25,26,\"new\",\"\",\"\",\"\"\n30,40,\"c\",\"\",\"\",\"\"\n");
    }

    #[test]
    fn test_backup_of_old_quoting() {
        let (folder, store) = store_with(OLD_LINE);
        store.read().unwrap();
        assert!(!folder.path().join(BACKUP_FILE).exists());

        store.change(add(1)).unwrap();
        assert_eq!(read(&folder, BACKUP_FILE), OLD_LINE);
        assert!(read(&folder, ENTRY_FILE).ends_with("30,40,\"b\",\"\",\"\",\"said \"\"hi\"\"\"\n"));
        assert!(!folder.path().join(TEMPORARY_FILE).exists());

        // An existing backup is never replaced.
        fs::write(folder.path().join(ENTRY_FILE), format!("{}{}", LINE, OLD_LINE)).unwrap();
        store.change(add(1)).unwrap();
        assert_eq!(read(&folder, BACKUP_FILE), OLD_LINE);
    }

    #[test]
    fn test_no_backup_of_standard_csv() {
        let (folder, store) = store_with(LINE);
        store.change(add(1)).unwrap();

        assert!(!folder.path().join(BACKUP_FILE).exists());
    }

    #[test]
    fn test_failed_backup_changes_nothing() {
        let (folder, store) = store_with(OLD_LINE);
        // The temporary file can't be created if there is a folder in its place.
        fs::create_dir(folder.path().join(TEMPORARY_FILE)).unwrap();

        assert!(matches!(store.change(add(1)), Err(Error::Io(_))));
        assert_eq!(read(&folder, ENTRY_FILE), OLD_LINE);
    }
}
