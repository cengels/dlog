//! The interactive screens of `dlog update`. Only this file talks to the terminal.
//! The states of the screens turn keys into actions, so they can be tested without one.

use std::io::{self, IsTerminal};

use ratatui::{
    DefaultTerminal, Frame,
    crossterm::{event::{self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers}, execute},
    layout::Rect,
    style::Style,
    text::Line
};

use crate::{cli_error::CliError, entries::Entry, errors::Error, filter::EntryFilter, operations, store::Store};

use form::{FormAction, FormState};
use list::{ListAction, ListState};

mod form;
mod list;

/// The height of the key hints with the line above them.
const KEYS_HEIGHT: u16 = 2;

/// How the form was closed.
enum FormResult {
    /// Holds the entry as it was saved.
    Saved(Entry),
    Cancelled,
    Quit
}

/// Shows the entries that match the filter and lets the user edit them until they quit.
pub fn run_list(store: &Store, filter: &EntryFilter, has_comments: bool) -> Result<(), CliError> {
    let entries = store.read()?;
    let mut list = ListState::new(&entries, filter, has_comments)?;

    in_terminal(|terminal| loop {
        terminal.draw(|frame| list.render(frame))?;

        match to_key(event::read()?).map_or(ListAction::None, |key| list.handle(key)) {
            ListAction::None => (),
            ListAction::Quit => return Ok(()),
            ListAction::Edit(entry) => {
                let target = match edit(terminal, store, &entry)? {
                    FormResult::Quit => return Ok(()),
                    FormResult::Saved(saved) => saved,
                    FormResult::Cancelled => entry
                };

                // Read again even without a change of our own, so that changes made
                // by other programs don't get in the way of the next edit.
                list = ListState::new(&store.read()?, filter, has_comments)?;
                list.select_nearest(&target);
            }
        }
    })
}

/// Shows the form of the entry.
/// Returns the entry after the change, unless it wasn't changed.
pub fn run_form(store: &Store, entry: &Entry) -> Result<Option<Entry>, CliError> {
    in_terminal(|terminal| match edit(terminal, store, entry)? {
        FormResult::Saved(saved) => Ok(Some(saved)),
        FormResult::Cancelled | FormResult::Quit => Ok(None)
    })
}

/// Runs the form until the entry was saved or the user leaves.
fn edit(terminal: &mut DefaultTerminal, store: &Store, entry: &Entry) -> Result<FormResult, CliError> {
    let mut form = FormState::new(entry);

    loop {
        terminal.draw(|frame| form.render(frame))?;

        let action = match event::read()? {
            Event::Paste(text) => {
                form.paste(&text);
                FormAction::None
            },
            event => to_key(event).map_or(FormAction::None, |key| form.handle(key))
        };

        match action {
            FormAction::None => (),
            FormAction::Cancel => return Ok(FormResult::Cancelled),
            FormAction::Quit => return Ok(FormResult::Quit),
            FormAction::Save(changed) => {
                match save(store, entry, &changed) {
                    Ok(()) => return Ok(FormResult::Saved(changed)),
                    Err(error) => form.show_error(&error.to_string())
                }
            }
        }
    }
}

/// Replaces the entry with its changed version, wherever it is: another program
/// may have added or removed other entries while the form was open.
fn save(store: &Store, entry: &Entry, changed: &Entry) -> Result<(), Error> {
    store.change(|entries| {
        let index = entries.iter().position(|other| other == entry).ok_or(Error::Changed)?;
        operations::edit(entries, index, changed.clone())
    }).map(|_| ())
}

/// While it exists, the terminal marks pasted text, so a line break in it isn't taken for Enter.
///
/// Not on Windows: crossterm doesn't know the marks there, and would report them as keys.
struct PasteMode;

impl PasteMode {
    fn new() -> Self {
        if cfg!(not(windows)) {
            // A terminal that can't do this ignores it.
            let _ = execute!(io::stdout(), EnableBracketedPaste);
        }

        Self
    }
}

impl Drop for PasteMode {
    fn drop(&mut self) {
        if cfg!(not(windows)) {
            let _ = execute!(io::stdout(), DisableBracketedPaste);
        }
    }
}

/// Runs the function with the terminal set up for the screens, and restores the terminal afterwards.
fn in_terminal<T>(run: impl FnOnce(&mut DefaultTerminal) -> Result<T, CliError>) -> Result<T, CliError> {
    if !io::stdout().is_terminal() {
        return Err(io::Error::new(io::ErrorKind::Other, "The list and the form of dlog update can only be shown in a terminal.").into());
    }

    // This also restores the terminal on a panic, before our own panic hook prints its message.
    let result = ratatui::try_init().map_err(CliError::from).and_then(|mut terminal| {
        let _paste_mode = PasteMode::new();
        run(&mut terminal)
    });
    ratatui::restore();

    result
}

/// Gets the pressed key. Returns `None` if it is another event. The screen has to be
/// drawn again in any case, since the size of the terminal may have changed.
fn to_key(event: Event) -> Option<KeyEvent> {
    match event {
        // Windows also reports when a key is released.
        Event::Key(key) if key.kind != KeyEventKind::Release => Some(key),
        _ => None
    }
}

fn is_ctrl_c(key: &KeyEvent) -> bool {
    matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C')) && key.modifiers.contains(KeyModifiers::CONTROL)
}

/// Splits the screen into the area of the content and that of the key hints.
fn split(area: Rect) -> (Rect, Rect) {
    let keys_height = KEYS_HEIGHT.min(area.height);
    let height = area.height - keys_height;

    (Rect { height, ..area }, Rect { y: area.y + height, height: keys_height, ..area })
}

fn render_keys(frame: &mut Frame<'_>, area: Rect, hints: &[&str]) {
    let line = Line::styled("─".repeat(area.width.into()), Style::new().dim());

    frame.render_widget(ratatui::text::Text::from(vec![line, Line::raw(hints.join("   "))]), area);
}

#[cfg(test)]
mod test {
    use chrono::{TimeZone, Utc};
    use ratatui::{Terminal, backend::TestBackend, buffer::Buffer};

    use super::*;

    /// Renders a screen of the given size.
    pub fn draw(width: u16, height: u16, render: impl FnOnce(&mut Frame<'_>)) -> Terminal<TestBackend> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(render).unwrap();
        terminal
    }

    /// Gets the lines of a screen without the spaces at their ends.
    pub fn lines(buffer: &Buffer) -> Vec<String> {
        buffer.content.chunks(buffer.area.width.into())
            .map(|row| row.iter().map(ratatui::buffer::Cell::symbol).collect::<String>().trim_end().to_owned())
            .collect()
    }

    #[test]
    fn test_save_finds_the_entry_after_other_changes() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::new(folder.path());
        let entry = |from: i64, activity: &str| Entry {
            from: Utc.timestamp_opt(from, 0).unwrap(), to: Utc.timestamp_opt(from + 10, 0).unwrap(), activity: String::from(activity), ..Entry::new()
        };
        let (first, edited, changed) = (entry(100, "first"), entry(200, "edited"), entry(205, "changed"));
        let set = |new: Vec<Entry>| store.change(|entries| {
            *entries = new;
            Ok::<_, Error>(())
        }).unwrap();

        // Whether the entry before it was added or removed, only this one changes.
        for others in &[vec![first], vec![]] {
            set([&others[..], &[edited.clone()]].concat());
            save(&store, &edited, &changed).unwrap();
            assert_eq!(store.read().unwrap(), [&others[..], &[changed.clone()]].concat());
        }

        assert!(matches!(save(&store, &edited, &changed), Err(Error::Changed)));
        assert_eq!(store.read().unwrap(), [changed]);
    }

    pub fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    pub fn ctrl(character: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(character), KeyModifiers::CONTROL)
    }
}
