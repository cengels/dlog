use std::path::PathBuf;
use super::{ENTRY_FILE, Entry};
use crate::files;

pub fn rewrite(entries: &[Entry]) -> Result<(), std::io::Error> {
    let path = files::path(ENTRY_FILE)?;
    let tmp_path = files::tmp_path(ENTRY_FILE)?;
    write_into(&path, &tmp_path, entries)
}

pub fn write_into(path: &PathBuf, tmp_path: &PathBuf, entries: &[Entry]) -> Result<(), std::io::Error> {
    std::fs::write(&tmp_path, to_csv(entries))?;
    std::fs::rename(&tmp_path, &path)
}

/// Creates the text of an entries file in standard CSV.
pub fn to_csv(entries: &[Entry]) -> String {
    let mut writer = csv::WriterBuilder::new()
        .has_headers(false)
        .quote_style(csv::QuoteStyle::NonNumeric)
        .from_writer(Vec::new());

    for entry in entries {
        writer.serialize(entry).expect("an entry can always be written to memory");
    }

    let bytes = writer.into_inner().expect("a memory buffer can always be flushed");

    String::from_utf8(bytes).expect("entries consist of UTF-8 text")
}

#[cfg(test)]
mod test {
    use proptest::{collection::vec, prelude::*};
    use super::*;
    use crate::{entries::read_all_from, test};

    fn write_and_read(entries: &[Entry]) -> Vec<Entry> {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("entries");

        write_into(&path, &folder.path().join("entries.tmp"), entries).unwrap();

        read_all_from(&path).unwrap()
    }

    prop_compose! {
        // Quotes and backslashes are left out, as is the comma in tags,
        // which separates them in the file.
        fn generate_plain_entry()(
            mut entry in test::generate_entry(),
            activity in r#"[^"\\]*"#,
            project in r#"[^"\\]*"#,
            tags in vec(r#"[^"\\,]+"#, 0..5),
            comment in r#"[^"\\]*"#
        ) -> Entry {
            entry.activity = activity;
            entry.project = project;
            entry.tags = tags;
            entry.comment = comment;
            entry
        }
    }

    proptest! {
        #[test]
        fn test_round_trip(entries in vec(generate_plain_entry(), 0..5)) {
            prop_assert_eq!(write_and_read(&entries), entries);
        }
    }

    #[test]
    fn test_round_trip_special_text() {
        let mut entry = Entry::new();
        entry.activity = String::from("2020");
        entry.project = String::from("1.50");
        entry.tags = vec![String::from("007")];
        entry.comment = String::from("first, second\nthird\r\nfourth");

        assert_eq!(write_and_read(&[entry.clone()]), vec![entry]);
    }

    #[test]
    fn test_no_entries() {
        assert!(write_and_read(&[]).is_empty());
    }

    #[test]
    fn test_file_content() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("entries");
        let tmp_path = folder.path().join("entries.tmp");
        let entries = test::read_test_entries();

        write_into(&path, &tmp_path, &entries).unwrap();

        assert!(!tmp_path.exists());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), std::fs::read_to_string("./test_entries.csv").unwrap().replace("\r\n", "\n"));
    }

    #[test]
    fn test_replaces_existing_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("entries");
        let tmp_path = folder.path().join("entries.tmp");
        let entry = Entry::new();

        write_into(&path, &tmp_path, &test::read_test_entries()).unwrap();
        write_into(&path, &tmp_path, &[entry.clone()]).unwrap();

        assert_eq!(read_all_from(&path).unwrap(), vec![entry]);
    }
}
