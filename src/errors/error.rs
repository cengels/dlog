use chrono::{DateTime, Local, Utc};

/// An error when working with the entries.
#[derive(Debug)]
pub enum Error {
    /// The entry that starts at this line of the entries file can't be read.
    Unreadable(usize),
    /// An entry in the entries file breaks the rules. Describes it, starting with "broken entry".
    Broken(String),
    /// The entry to be changed is not the expected one.
    Changed,
    /// The values of an entry are refused. Holds the reason.
    Invalid(String),
    /// The last entry is incomplete, so another one can't be started.
    Incomplete,
    /// The last entry, which started at this time, is incomplete, so the next one can't have a start.
    IncompleteStart(DateTime<Utc>),
    /// There is no entry to work on.
    NoEntry,
    /// Reading or writing a file failed.
    Io(std::io::Error)
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable(line) => write!(f, "The entry at line {} of the entries file can't be read.", line),
            Self::Broken(description) => write!(f, "There is a {}", description),
            Self::Changed => f.write_str("The entry was changed or removed in the meantime."),
            Self::Invalid(message) => f.write_str(message),
            Self::Incomplete => f.write_str("The last entry is incomplete. Please complete it first before starting another incomplete entry."),
            Self::IncompleteStart(from) => write!(f, "The last entry was started at {} and is incomplete, so the next entry can't have its own start.",
                from.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S")),
            Self::NoEntry => f.write_str("There are no entries yet."),
            Self::Io(error) => write!(f, "The entries file can't be read or written: {}", error)
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}
