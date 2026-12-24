use chrono::Duration;
use clap::Args;
use super::Subcommand;
use crate::{cli_error::CliError, entries::{Entry, EntryCore}, errors::Error, files, filter::EntryFilter, format, input::{self, parse_duration}, operations, tui};

/// Changes a past entry.
///
/// Without an index, opens a list of the entries, optionally filtered, to select one and edit
/// it. With an index but without a change, opens the form of that entry.
///
/// EXAMPLES:
///     dlog update                           opens the list of all entries
///     dlog update coding:dlog               opens the list of the entries with these names
///     dlog update -5                        opens the form of the fifth-to-last entry
///     dlog update -1 coding:dlog +rust      changes the names and tags of the last entry
///     dlog update -5 --to 10:30             changes the end of the fifth-to-last entry
///     dlog update -2 -m ""                  removes the comment of the second-to-last entry
///
/// What you don't specify stays as it is.
#[derive(Args, Debug)]
#[command(verbatim_doc_comment)]
#[command(mut_arg("message", |arg| arg.help("The new comment of the entry. Without an index: only list entries containing this substring in their comment")))]
#[command(mut_arg("from", |arg| arg.help("The new start of the entry. A time without a date is on the day on which the entry starts. Without an index: only list entries after this date-time")))]
#[command(mut_arg("to", |arg| arg.help("The new end of the entry. A time without a date is on the day on which the entry starts, or on the next day if it is before the start. Without an index: only list entries before this date-time")))]
#[command(mut_arg("string", |arg| arg.help("Only list entries where this string can be found in its activity, project, tags, or comment. Not allowed with an index")))]
#[command(mut_arg("limit", |arg| arg.help("Limits the listed entries to the last n entries. Not allowed with an index")))]
#[command(mut_arg("activity_project_tags", |arg| arg
    .allow_negative_numbers(true)
    .help("The index of the entry (-1 is the last entry, -2 the second-to-last), followed by its new activity, project, and tags in the format of [<activity>][:<project>] [+<tag>...]. Without an index: a filter in the same format")
    .long_help(None)
))]
pub struct Update {
    #[command(flatten)]
    filter: EntryFilter,
    /// The new duration of the entry. Changes the end, or the start if --to is specified as well.
    #[arg(short = 'd', long, value_parser = parse_duration)]
    duration: Option<Duration>,
    /// Shows comments as well. Not allowed with an index.
    #[arg(short, long)]
    comments: bool
}

impl Subcommand for Update {
    fn run(&self) -> Result<(), CliError> {
        let words = &self.filter.activity_project_tags;
        let index = words.first().and_then(|word| input::parse_index(word, "update")).transpose()?;

        if let Some(index) = index {
            if self.filter.string.is_some() || self.filter.limit != 0 || self.comments {
                return Err(CliError::usage("--string, --limit and --comments can't be used together with an index."));
            }

            if words.len() > 1 || self.has_edit_flags() {
                self.update(index, &words[1..].join(" "))
            } else {
                open_form(index)
            }
        } else if self.duration.is_some() {
            Err(CliError::usage("--duration can only be used together with an index."))
        } else {
            tui::run_list(&files::store()?, &self.filter, self.comments)
        }
    }
}

/// Opens the form of the entry with the given index, counted from the end, and prints the result.
fn open_form(index_from_end: usize) -> Result<(), CliError> {
    let store = files::store()?;
    let entries = store.read()?;

    if entries.is_empty() {
        return Err(Error::NoEntry.into());
    }

    let index = input::resolve_index(index_from_end, entries.len())?;

    if let Some(entry) = tui::run_form(&store, &entries[index])? {
        println!("{}", format::updated(&entry, &entries[index]));
    }

    Ok(())
}

impl Update {
    const fn has_edit_flags(&self) -> bool {
        self.filter.message.is_some() || self.filter.from.is_some() || self.filter.to.is_some() || self.duration.is_some()
    }

    /// Changes the entry with the given index, counted from the end, and prints the result.
    fn update(&self, index_from_end: usize, activity_project_tags: &str) -> Result<(), CliError> {
        let mut updated = None;

        files::store()?.change(|entries| {
            if entries.is_empty() {
                return Err(Error::NoEntry.into());
            }

            let index = input::resolve_index(index_from_end, entries.len())?;
            let previous = entries[index].clone();
            let entry = self.apply(&previous, activity_project_tags)?;
            operations::edit(entries, index, entry.clone())?;
            updated = Some((entry, previous));

            Ok::<_, CliError>(())
        })?;

        if let Some((entry, previous)) = updated {
            println!("{}", format::updated(&entry, &previous));
        }

        Ok(())
    }

    /// Creates the changed version of the entry.
    fn apply(&self, previous: &Entry, activity_project_tags: &str) -> Result<Entry, CliError> {
        if self.duration.is_some() && self.filter.from.is_some() && self.filter.to.is_some() {
            return Err(CliError::usage("Only two of the three arguments duration, from, and to can be used."));
        }

        let entry_core = activity_project_tags.parse::<EntryCore>().unwrap();
        let mut entry = previous.clone();

        if !entry_core.activity.is_empty() {
            entry.activity = entry_core.activity;
        }
        if !entry_core.project.is_empty() {
            entry.project = entry_core.project;
        }
        if !entry_core.tags.is_empty() {
            entry.tags = entry_core.tags;
        }
        if let Some(comment) = &self.filter.message {
            entry.comment = comment.clone();
        }

        let usage = |error: crate::errors::InvalidFormatError| CliError::Usage(error.to_string());

        if let Some(from) = self.filter.from {
            entry.from = input::resolve_start(from, &previous.from).map_err(usage)?;
        }
        if let Some(to) = self.filter.to {
            entry.to = input::resolve_end(to, &entry.from).map_err(usage)?;
        }

        if let Some(duration) = self.duration {
            if self.filter.to.is_some() {
                entry.from = entry.to - duration;
            } else {
                entry.to = entry.from + duration;
            }
        }

        Ok(entry)
    }
}
