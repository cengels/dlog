use clap::Args;
use entries::Entry;
use super::Subcommand;
use crate::{cli_error::CliError, entries, errors, format};

/// Starts a new incomplete time entry. Call dlog fill to stop it.
#[derive(Args)]
pub struct Start;

impl Subcommand for Start {
    fn run(&self) -> Result<(), CliError> {
        let mut entries = entries::read_all().unwrap_or_else(|_| Vec::<Entry>::new());

        if let Some(last) = entries.last() {
            if !last.complete() {
                return Err(errors::IncompleteEntryError.into());
            }
        }

        let new_entry = Entry::new();
        let from = format::datetime(&new_entry.from);

        entries.push(new_entry);

        entries::rewrite(&entries)?;

        if from.contains("at") {
            println!("Started new incomplete time entry {}.", &from);
        } else {
            println!("Started new incomplete time entry at {}.", &from);
        }

        Ok(())
    }
}
