use clap::Parser;
use enum_dispatch::enum_dispatch;
use super::{Fill, Last, Log, Remove, Start, Summary, Count, GenerateCompletions};
use crate::cli_error::CliError;

#[enum_dispatch]
pub trait Subcommand {
    /// Runs the subcommand with the parsed arguments.
    fn run(&self) -> Result<(), CliError>;
}

#[enum_dispatch(Subcommand)]
#[derive(Parser)]
#[command(version, about)]
pub enum Subcommands {
    Log(Log),
    Last(Last),
    Start(Start),
    Fill(Fill),
    Remove(Remove),
    Count(Count),
    Summary(Summary),
    GenerateCompletions(GenerateCompletions)
}
