use std::{collections::HashSet, path::PathBuf};
use chrono::{DateTime, TimeZone, Utc};

use super::{ENTRY_FILE, Entry};
use crate::{errors::Error, files};

/// The number of fields in an entry.
const FIELD_COUNT: usize = 6;

/// Attempts to read all entries from an automatically located
/// entries file.
pub fn read_all() -> Result<Vec<Entry>, Box<dyn std::error::Error>> {
    let path = files::path(ENTRY_FILE)?;
    read_all_from(&path)
}

/// Attempts to read all entries from the specified path.
pub fn read_all_from(path: &PathBuf) -> Result<Vec<Entry>, Box<dyn std::error::Error>> {
    Ok(parse(&std::fs::read_to_string(path)?)?.entries)
}

/// The content of an entries file.
#[derive(Debug, PartialEq)]
pub struct ParsedFile {
    pub entries: Vec<Entry>,
    /// Whether at least one entry could only be read with the quoting of
    /// dlog 0.1, which wrote a quote as `\"` and a backslash as it is.
    pub has_old_quoting: bool
}

/// Parses the text of an entries file. Fails if any of the entries can't be read.
///
/// Text with a line break after a quote can look like a finished entry in the wrong form.
/// So if the rest of the file can't be read, the entry before it is parsed again
/// in another way. `failed` holds the positions from which the rest couldn't be read.
pub fn parse(text: &str) -> Result<ParsedFile, Error> {
    // A byte order mark can only come from editing the file by hand.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut position = skip_empty_lines(text, 0);
    let mut entries: Vec<(usize, Entry, bool)> = Vec::new();
    let mut failed = HashSet::new();

    while position < text.len() {
        let parsed = parse_standard(text, position, &failed).map(|(entry, end)| (entry, end, false))
            .or_else(|| parse_old(text, position, &failed).map(|(entry, end)| (entry, end, true)));

        if let Some((entry, end, is_old)) = parsed {
            entries.push((position, entry, is_old));
            position = end;
        } else {
            failed.insert(position);

            if let Some((previous, _, _)) = entries.pop() {
                position = previous;
            } else {
                let last_failed = failed.into_iter().max().unwrap_or(0);
                return Err(Error::Unreadable(text[..last_failed].matches('\n').count() + 1));
            }
        }
    }

    Ok(ParsedFile {
        has_old_quoting: entries.iter().any(|(_, _, is_old)| *is_old),
        entries: entries.into_iter().map(|(_, entry, _)| entry).collect()
    })
}

fn skip_empty_lines(text: &str, position: usize) -> usize {
    text.len() - text[position..].trim_start_matches(|c| c == '\r' || c == '\n').len()
}

/// Parses the entry at the given position as standard CSV, in which a quote is written as `""`.
/// Returns the entry and the position of the next one.
fn parse_standard(text: &str, mut position: usize, failed_ends: &HashSet<usize>) -> Option<(Entry, usize)> {
    let mut fields = Vec::with_capacity(FIELD_COUNT);

    for index in 0..FIELD_COUNT {
        let (field, end) = if text[position..].starts_with('"') {
            parse_standard_quoted(text, position + 1)?
        } else {
            parse_unquoted(text, position)?
        };

        fields.push(field);
        position = parse_separator(text, end, index, failed_ends)?;
    }

    Some((to_entry(fields)?, position))
}

/// Parses a quoted field from after its opening quote.
fn parse_standard_quoted(text: &str, mut position: usize) -> Option<(String, usize)> {
    let mut field = String::new();

    loop {
        let quote = position + text[position..].find('"')?;
        field.push_str(&text[position..quote]);
        position = quote + 1;

        if !text[position..].starts_with('"') {
            return Some((field, position));
        }

        field.push('"');
        position += 1;
    }
}

fn parse_unquoted(text: &str, position: usize) -> Option<(String, usize)> {
    let rest = &text[position..];
    let length = rest.find(|c| matches!(c, ',' | '\n' | '\r' | '"')).unwrap_or_else(|| rest.len());

    if rest[length..].starts_with('"') {
        return None;
    }

    Some((rest[..length].to_owned(), position + length))
}

/// Parses what follows the field with the given index: a comma, or the end of the entry
/// after the last one. Returns the position after it, unless it is one of `failed_ends`.
fn parse_separator(text: &str, position: usize, index: usize, failed_ends: &HashSet<usize>) -> Option<usize> {
    let rest = &text[position..];

    if index < FIELD_COUNT - 1 {
        return rest.strip_prefix(',').map(|_| position + 1);
    }

    let end = if rest.is_empty() {
        position
    } else if rest.starts_with('\n') {
        position + 1
    } else if rest.starts_with("\r\n") {
        position + 2
    } else {
        return None;
    };
    let end = skip_empty_lines(text, end);

    if failed_ends.contains(&end) { None } else { Some(end) }
}

/// Parses the entry at the given position in the form of dlog 0.1.
fn parse_old(text: &str, position: usize, failed_ends: &HashSet<usize>) -> Option<(Entry, usize)> {
    let (mut fields, end) = parse_old_fields(text, position, 0, failed_ends, &mut HashSet::new())?;
    fields.reverse();

    Some((to_entry(fields)?, end))
}

/// Parses all fields from the one with the given index on. Returns them in reverse order.
///
/// `\"` is either a quote, or a backslash at the end of a field. If it can be both,
/// it is a quote, unless the rest of the entry doesn't fit then. `failed` holds the
/// positions and indexes from which the rest didn't fit.
fn parse_old_fields(text: &str, position: usize, index: usize, failed_ends: &HashSet<usize>, failed: &mut HashSet<(usize, usize)>) -> Option<(Vec<String>, usize)> {
    if failed.contains(&(position, index)) {
        return None;
    }

    let mut parse_rest = |field: &str, end: usize| {
        let next = parse_separator(text, end, index, failed_ends)?;

        let (mut fields, end) = if index < FIELD_COUNT - 1 {
            parse_old_fields(text, next, index + 1, failed_ends, failed)?
        } else {
            (Vec::with_capacity(FIELD_COUNT), next)
        };

        fields.push(field.replace("\\\"", "\""));

        Some((fields, end))
    };

    let result = if text[position..].starts_with('"') {
        let start = position + 1;

        old_closing_quotes(text, start).iter().rev()
            .find_map(|&quote| parse_rest(&text[start..quote], quote + 1))
    } else {
        parse_unquoted(text, position).and_then(|(field, end)| parse_rest(&field, end))
    };

    if result.is_none() {
        failed.insert((position, index));
    }

    result
}

/// Finds the quotes that may close the field starting at the given position:
/// each `\"`, and the first quote without a backslash.
fn old_closing_quotes(text: &str, start: usize) -> Vec<usize> {
    let mut quotes = Vec::new();

    for (offset, _) in text[start..].match_indices('"') {
        quotes.push(start + offset);

        if !text[start..start + offset].ends_with('\\') {
            break;
        }
    }

    quotes
}

fn parse_timestamp(field: &str) -> Option<DateTime<Utc>> {
    Utc.timestamp_opt(field.parse().ok()?, 0).single()
}

fn to_entry(fields: Vec<String>) -> Option<Entry> {
    let mut fields = fields.into_iter();

    Some(Entry {
        from: parse_timestamp(&fields.next()?)?,
        to: parse_timestamp(&fields.next()?)?,
        activity: fields.next()?,
        project: fields.next()?,
        tags: fields.next().map(|tags| if tags.is_empty() { Vec::new() } else { tags.split(',').map(ToOwned::to_owned).collect() })?,
        comment: fields.next()?
    })
}

#[cfg(test)]
mod test {
    use proptest::{collection::vec, prelude::*};

    use super::*;
    use crate::entries::to_csv;

    /// Writes entries like dlog 0.1.
    fn to_old_csv(entries: &[Entry]) -> String {
        let mut writer = csv::WriterBuilder::new()
            .has_headers(false)
            .double_quote(false)
            .quote_style(csv::QuoteStyle::NonNumeric)
            .from_writer(Vec::new());

        for entry in entries {
            writer.serialize(entry).unwrap();
        }

        String::from_utf8(writer.into_inner().unwrap()).unwrap()
    }

    fn entry(from: i64, activity: &str, project: &str, tags: &[&str], comment: &str) -> Entry {
        Entry {
            from: Utc.timestamp(from, 0),
            to: Utc.timestamp(from + 1, 0),
            activity: activity.to_owned(),
            project: project.to_owned(),
            tags: tags.iter().map(|tag| String::from(*tag)).collect(),
            comment: comment.to_owned()
        }
    }

    fn parse_entries(text: &str) -> Vec<Entry> {
        parse(text).unwrap_or_else(|e| panic!("{:?}: {}", text, e)).entries
    }

    fn assert_unreadable(text: &str, line: usize) {
        match parse(text) {
            Err(Error::Unreadable(actual)) => assert_eq!(actual, line, "{:?}", text),
            result => panic!("{:?}: {:?}", text, result)
        }
    }

    /// Texts that are hard to tell apart from the structure of the file.
    const HARD_TEXTS: &[&str] = &[
        r#"he said "hi, there", ok"#,
        r#"said "hi""#,
        r"C:\dir\",
        r"C:\dir\file",
        r#"""#,
        r"\",
        r#"\""#,
        r#"\\"#,
        r#"\\""#,
        r#""\"#,
        r#"",""#,
        r#"a","b"#,
        r#"ends with ","#,
        r#"","","",""#,
        r#""""#,
        ",",
        ",,",
        "first\nsecond",
        "first\r\nsecond",
        "quote at the end of a line\"\nsecond",
        "backslash at the end of a line\\\nsecond",
        "\"\n\"",
        "\n",
        "1,2,\"a\",\"\",\"\",\"\"",
        "2020",
        "1.5",
        "-3",
        "inf",
        " 1",
        "ünï🚀"
    ];

    #[test]
    fn test_hard_texts() {
        for text in HARD_TEXTS {
            let tag = text.replace(',', ";");
            let entries = [
                entry(10, "before", "", &[], ""),
                entry(20, text, "project", &["tag"], "comment"),
                entry(30, "activity", text, &["tag"], "comment"),
                entry(40, "activity", "project", &[&tag, "tag", &tag], "comment"),
                entry(50, "activity", "project", &["tag"], text),
                entry(60, text, text, &[&tag], text),
                Entry { to: Utc.timestamp(0, 0), ..entry(70, "", "", &[], "") }
            ];

            // Each of them alone, and all of them together
            for entries in entries.chunks(1).chain(vec![&entries[..]]) {
                assert_eq!(parse(&to_csv(entries)).unwrap(), ParsedFile { entries: entries.to_vec(), has_old_quoting: false }, "{:?}", text);

                let old = parse(&to_old_csv(entries)).unwrap_or_else(|e| panic!("{:?}: {}", text, e));
                let has_quote = entries.iter().any(|entry| to_csv(&[entry.clone()]) != to_old_csv(&[entry.clone()]));
                assert_eq!(old, ParsedFile { entries: entries.to_vec(), has_old_quoting: has_quote }, "{:?} in the old form", text);
            }
        }
    }

    fn generate_entry_with(text: &'static str, tag: &'static str) -> impl Strategy<Value = Entry> {
        (1i64..2_000_000_000, 0i64..100_000, text, text, vec(tag, 0..4), text).prop_map(|(from, duration, activity, project, tags, comment)| {
            Entry { from: Utc.timestamp(from, 0), to: Utc.timestamp(from + duration, 0), activity, project, tags, comment }
        })
    }

    proptest! {
        #[test]
        fn test_round_trip(entries in vec(generate_entry_with("(?s).*", "[^,]+"), 0..5)) {
            let file = parse(&to_csv(&entries)).unwrap();
            prop_assert_eq!(file, ParsedFile { entries, has_old_quoting: false });
        }

        #[test]
        fn test_round_trip_separators(entries in vec(generate_entry_with("[a1\",\\\\\r\n]{0,6}", "[a1\"\\\\\r\n]{1,4}"), 0..5)) {
            let file = parse(&to_csv(&entries)).unwrap();
            prop_assert_eq!(file, ParsedFile { entries, has_old_quoting: false });
        }

        #[test]
        fn test_old_quoting(entries in vec(generate_entry_with("(?s).*", "[^,]+"), 0..5)) {
            prop_assert_eq!(parse(&to_old_csv(&entries)).unwrap().entries, entries);
        }

        #[test]
        fn test_old_quoting_separators(entries in vec(generate_entry_with("[a1\",\\\\\r\n]{0,6}", "[a1\"\\\\\r\n]{1,4}"), 0..5)) {
            prop_assert_eq!(parse(&to_old_csv(&entries)).unwrap().entries, entries);
        }

        #[test]
        fn test_cut_off_old_file(
            entries in vec(generate_entry_with("[a1\",\\\\\r\n]{0,6}", "[a1\"\\\\\r\n]{1,4}"), 1..5),
            cut in any::<proptest::sample::Index>()
        ) {
            let text = to_old_csv(&entries);
            let position = cut.index(text.len());

            // The entry that was cut off can look like a shorter one, but those before it must not change.
            if let Ok(file) = parse(&text[..position]) {
                let complete = file.entries.len().saturating_sub(1);
                prop_assert_eq!(&file.entries[..complete], &entries[..complete]);
            }
        }
    }

    #[test]
    fn test_test_entries() {
        // On Windows, git may have converted the line endings, but we always write \n.
        let text = std::fs::read_to_string("./test_entries.csv").unwrap().replace("\r\n", "\n");
        let file = parse(&text).unwrap();

        assert_eq!(file.entries.len(), 3000);
        assert!(!file.has_old_quoting);
        assert_eq!(to_csv(&file.entries), text);
    }

    #[test]
    fn test_line_endings() {
        let expected = vec![entry(1, "a", "", &[], ""), entry(5, "b", "", &[], "c")];

        for text in &[
            "1,2,\"a\",\"\",\"\",\"\"\n5,6,\"b\",\"\",\"\",\"c\"\n",
            "1,2,\"a\",\"\",\"\",\"\"\n5,6,\"b\",\"\",\"\",\"c\"",
            "1,2,\"a\",\"\",\"\",\"\"\r\n5,6,\"b\",\"\",\"\",\"c\"\r\n",
            "\n1,2,\"a\",\"\",\"\",\"\"\n\n5,6,\"b\",\"\",\"\",\"c\"\n\n",
            "\u{feff}1,2,\"a\",\"\",\"\",\"\"\n5,6,\"b\",\"\",\"\",\"c\"\n"
        ] {
            assert_eq!(parse_entries(text), expected, "{:?}", text);
        }
    }

    #[test]
    fn test_empty_file() {
        assert!(parse_entries("").is_empty());
        assert!(parse_entries("\n").is_empty());
    }

    #[test]
    fn test_unquoted_text() {
        assert_eq!(parse_entries("1,2,2020,,1.5,x\n"), vec![entry(1, "2020", "", &["1.5"], "x")]);
        assert_eq!(parse_entries("1,2,a b,c,\"d,e\",\n"), vec![entry(1, "a b", "c", &["d", "e"], "")]);
    }

    #[test]
    fn test_senseless_entries_are_kept() {
        let text = "5,2,\"\",\"\",\"\",\"\"\n-7,99999999999,\"a\",\"\",\"b,,c,\",\"\"\n";
        assert_eq!(to_csv(&parse_entries(text)), text);
    }

    #[test]
    fn test_unreadable() {
        let good = "1,2,\"a\",\"\",\"\",\"\"\n";

        for bad in &[
            // Cut off at different places
            "3", "3,4", "3,4,", "3,4,\"b", "3,4,\"b\"", "3,4,\"b\",\"\",\"\"", "3,4,\"b\",\"\",\"\",\"", "3,4,\"b\",\"\",\"\",\"com",
            // Too many or too few fields
            "3,4,\"b\",\"\",\"\",\"\",\"\"\n", "3,4,\"b\",\"\",\"\"\n", "nonsense\n",
            // Broken quoting
            "3,4,\"b\"c,\"\",\"\",\"\"\n", "3,4,b\"c,\"\",\"\",\"\"\n", "3,4,\"b\" ,\"\",\"\",\"\"\n", "3,4,\"b\",\"\",\"\",\"\n",
            // Times that aren't numbers, or are out of range
            "x,4,\"b\",\"\",\"\",\"\"\n", "3,,\"b\",\"\",\"\",\"\"\n", "3,4.5,\"b\",\"\",\"\",\"\"\n", "3,99999999999999,\"b\",\"\",\"\",\"\"\n",
            "3,99999999999999999999999,\"b\",\"\",\"\",\"\"\n"
        ] {
            assert_unreadable(bad, 1);
            assert_unreadable(&format!("{}{}", good, bad), 2);
        }

        assert_unreadable(&format!("{}nonsense\n{}", good, good), 2);
        // The line where the entry starts is counted, not the entries.
        assert_unreadable("1,2,\"a\",\"\",\"\",\"first\nsecond\"\nnonsense\n", 3);
    }

    #[test]
    fn test_many_old_quotes_are_parsed_fast() {
        // Without remembering what failed, this would practically never end.
        assert_unreadable(&format!("1,2,\"{}", r#"\","#.repeat(2000)), 1);
    }

    #[test]
    fn test_read_missing_file() {
        assert!(read_all_from(&PathBuf::from("./random_probably_non_existent_path")).is_err());
    }

    #[test]
    fn test_read_invalid_utf_8() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("entries");
        std::fs::write(&path, b"1,2,\"\xff\",\"\",\"\",\"\"\n").unwrap();

        assert!(read_all_from(&path).is_err());
    }

    #[test]
    fn test_read_file() {
        let result = read_all_from(&PathBuf::from("./test_entries.csv"));
        assert_eq!(result.unwrap().len(), 3000);
    }
}
