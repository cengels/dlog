use super::Entry;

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
