/// An error when working with the entries.
#[derive(Debug)]
pub enum Error {
    /// The entry that starts at this line of the entries file can't be read.
    Unreadable(usize)
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable(line) => write!(f, "The entry at line {} of the entries file can't be read.", line)
        }
    }
}

impl std::error::Error for Error {}
