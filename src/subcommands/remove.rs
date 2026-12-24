use std::io::Write;
use clap::Args;
use super::Subcommand;
use crate::{cli_error::CliError, errors::Error, files, format, input, operations};

/// Removes a time entry from the list.
///
/// EXAMPLES:
///     dlog remove       removes the last time entry
///     dlog remove -2    removes the second-to-last time entry
#[derive(Args, Debug)]
#[command(verbatim_doc_comment)]
pub struct Remove {
    /// Suppresses the confirmation dialog before removal.
    #[arg(short = 'y', long)]
    yes: bool,
    /// The index of the entry to be removed, counted from the end:
    /// -1 is the last entry, -2 the second-to-last.
    #[arg(default_value = "-1", allow_negative_numbers = true)]
    index: String
}

impl Subcommand for Remove {
    fn run(&self) -> Result<(), CliError> {
        let index_from_end = input::parse_index(&self.index, "remove")
            .unwrap_or_else(|| Err(CliError::Usage(format!("\"{}\" is not a valid index. Use a negative number: dlog remove -1", self.index))))?;
        let store = files::store()?;
        let entries = store.read()?;

        if entries.is_empty() {
            return Err(Error::NoEntry.into());
        }

        let index = input::resolve_index(index_from_end, entries.len())?;
        let entry = &entries[index];
        let entry_string = format::any_entry(entry);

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
