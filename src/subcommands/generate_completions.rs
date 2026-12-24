use clap::{Args, CommandFactory};
use clap_complete::{Shell, generate};
use super::{Subcommand, Subcommands};
use crate::{cli_error::CliError, pager};

/// Generates auto-completions for a given shell.
#[derive(Args)]
pub struct GenerateCompletions {
    shell: Shell
}

impl Subcommand for GenerateCompletions {
    fn run(&self) -> Result<(), CliError> {
        let mut script = Vec::new();
        generate(self.shell, &mut Subcommands::command(), "dlog", &mut script);

        Ok(pager::print(&String::from_utf8(script)?)?)
    }
}
