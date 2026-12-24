use chrono::Utc;
use clap::Args;
use super::Subcommand;
use crate::{cli_error::CliError, files, format, operations};

/// Starts a new incomplete time entry. Call dlog fill to stop it.
#[derive(Args)]
pub struct Start;

impl Subcommand for Start {
    fn run(&self) -> Result<(), CliError> {
        let now = Utc::now();
        files::store()?.change(|entries| operations::start(entries, now).map(|_| ()))?;

        let from = format::datetime(&now);

        if from.contains("at") {
            println!("Started new incomplete time entry {}.", &from);
        } else {
            println!("Started new incomplete time entry at {}.", &from);
        }

        Ok(())
    }
}
