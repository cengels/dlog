use std::error::Error;

/// An error that ends the program.
#[derive(Debug)]
pub enum CliError {
    /// The arguments are wrong.
    Usage(String),
    /// Any other error.
    Other(Box<dyn Error>)
}

impl CliError {
    pub fn usage(message: &str) -> Self {
        Self::Usage(message.to_owned())
    }

    /// The exit code of the program.
    pub const fn exit_code(&self) -> i32 {
        match self {
            Self::Usage(_) => 2,  // the same as clap's own errors
            Self::Other(_) => 1
        }
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Usage(message) => f.write_str(message),
            Self::Other(error) => error.fmt(f)
        }
    }
}

impl<E: Error + 'static> From<E> for CliError {
    fn from(error: E) -> Self {
        Self::Other(error.into())
    }
}
