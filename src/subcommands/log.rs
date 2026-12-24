use clap::Args;
use super::Subcommand;
use crate::{cli_error::CliError, files, filter::EntryFilter, format, json, pager};

/// Prints a log of the last n (or all if -l is not specified) entries.
#[derive(Args, Debug)]
pub struct Log {
    #[command(flatten)]
    filter: EntryFilter,
    /// Shows comments as well. Comments are hidden by default to allow for more
    /// compact formatting.
    #[arg(short, long)]
    comments: bool,
    /// Prints the entries without a pager. Note that this may flood your terminal.
    #[arg(short = 'P', long)]
    no_pager: bool,
    /// Prints the entries as JSON, with the oldest one first.
    #[arg(long)]
    json: bool
}

impl Subcommand for Log {
    fn run(&self) -> Result<(), CliError> {
        let entries = files::store()?.read()?;
        let selected = self.filter.select(&entries)?;

        if self.json {
            pager::print(&json::entries(&selected)?)?;
        } else if entries.is_empty() {
            println!("No entries yet!");
        } else {
            pager::page(&format::entry_list(&selected, self.comments), self.no_pager)?;
        }

        Ok(())
    }
}
