#![allow(dead_code)]
#![warn(clippy::all, clippy::pedantic, clippy::nursery, clippy::cargo)]
#![allow(clippy::module_inception,  // incorrectly barks on declaring mod subcommands in mod.rs
    clippy::struct_excessive_bools,  // necessary due to Clap
    clippy::module_name_repetitions,  // when imported unprefixed, this would cause potential confusion
    clippy::map_err_ignore,  // ignoring errors is perfectly acceptable when there is an alternative course of action (see parser.rs)
    clippy::wildcard_imports,  // necessary for mod.rs files
    clippy::multiple_crate_versions)]  // unfixable as those crates are transitive dependencies

use clap::Parser;
use cli_error::CliError;
use colored::*;
use subcommands::Subcommand;
use dlog::{entries, errors, operations, store};

mod cli_error;
mod data;
mod subcommands;
mod files;
mod format;
mod input;

#[cfg(test)]
mod test;

fn main() {
    std::panic::set_hook(Box::new(|info| {
        let msg = match info.payload().downcast_ref::<&'static str>() {
            Some(s) => *s,
            None => match info.payload().downcast_ref::<String>() {
                Some(s) => &s[..],
                None => "an unknown error has occurred.",
            }
        };

        // The broken pipe error occurs when using the pager crate.
        // It isn't fixable without implementing a custom pager implementation,
        // but that's okay because the program is set to end after
        // the pager executes anyway.
        if !msg.contains("Broken pipe") {
            eprintln!("{}: {}", "error".red(), msg.trim_start_matches("error: "));
        }
    }));

    let subcommand: subcommands::Subcommands = subcommands::Subcommands::parse();

    // Necessary to ensure using the pager still prints color.
    // Probably doesn't work in a Windows shell. Testing required.
    // Must come after parsing, or clap's messages would be colored even when redirected.
    std::env::set_var("CLICOLOR_FORCE", "1");

    if let Err(error) = subcommand.run() {
        eprintln!("{}: {}", "error".red(), message(&error).trim_start_matches("error: "));
        std::process::exit(error.exit_code());
    }
}

/// Gets the message of an error that ended the program. A broken entry has nothing to do with
/// the command, so the message says why the command failed because of it.
fn message(error: &CliError) -> String {
    if let CliError::Other(other) = error {
        if let Some(errors::Error::Broken(description)) = other.downcast_ref() {
            return format!("Could not execute dlog {} due to a {}", std::env::args().nth(1).unwrap_or_default(), description);
        }
    }

    error.to_string()
}
