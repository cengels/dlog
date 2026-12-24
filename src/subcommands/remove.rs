use std::io::Write;
use clap::Args;
use super::Subcommand;
use crate::{cli_error::CliError, errors::Error, files, format, operations};

/// Removes a time entry from the list.
///
/// EXAMPLES:
///     dlog remove       removes the last time entry
///     dlog remove 2     removes the second-to-last time entry
#[derive(Args, Debug)]
#[command(verbatim_doc_comment)]
pub struct Remove {
    /// Suppresses the confirmation dialog before removal.
    #[arg(short = 'y', long)]
    yes: bool,
    /// A number where the number of entries - which specifies
    /// the entry to be removed. Note that this number is
    /// one-indexed.
    #[arg(default_value = "1")]
    which: usize
}

impl Subcommand for Remove {
    fn run(&self) -> Result<(), CliError> {
        let store = files::store()?;
        let entries = store.read()?;

        if entries.is_empty() {
            return Err(Error::NoEntry.into());
        }

        let index = entries.len().checked_sub(self.which).filter(|index| *index < entries.len())
            .ok_or_else(|| CliError::usage("No entry with the specified index found."))?;
        let entry = &entries[index];
        let entry_string = if entry.is_incomplete() {
            format!("incomplete entry started {}", format::datetime(&entry.from))
        } else {
            format!("entry {}", format::entry(entry))
        };

        if !self.yes {
            print!("Do you want to remove {}? (y/n) ", entry_string);
            std::io::stdout().flush()?;

            let mut input = String::new();
            std::io::stdin().read_line(&mut input)?;
            let input = input.trim().to_lowercase();
    
            if input != "y" && input != "yes" {
                println!("No entry removed.");
                return Ok(());
            }
        }

        store.change(|entries| {
            operations::check_expected(entries, index, entry)?;
            operations::remove(entries, index).map(|_| ())
        })?;

        println!("Removed {}", entry_string);

        Ok(())
    }
}
