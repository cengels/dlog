use crate::entries::{self, Entry};

pub fn read_test_entries() -> Vec<Entry> {
    let entries = entries::parse(&std::fs::read_to_string("./test_entries.csv").unwrap()).unwrap().entries;

    assert_eq!(entries.len(), 3000);

    entries
}
