use chrono::NaiveDate;
use colored::{ColoredString, Colorize};
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent},
    style::{Color, Style, Stylize},
    text::{Line, Span, Text}
};

use crate::{cli_error::CliError, entries::Entry, filter::EntryFilter, format};

/// What to do after a key was pressed in the list.
#[derive(Debug, PartialEq)]
pub enum ListAction {
    None,
    Quit,
    /// Opens the form of the entry.
    Edit(Entry)
}

/// A line of the list.
enum ListLine {
    Day(NaiveDate),
    Blank,
    Entry(Entry),
    /// A line of the comment of the entry above, short enough for the screen.
    Comment(String)
}

/// The space before a line of a comment, as in `dlog log`.
const COMMENT_INDENT: &str = "      ";

/// The list of entries, in the order of `dlog log`.
pub struct ListState {
    lines: Vec<ListLine>,
    /// The positions in `lines` that hold an entry.
    entry_lines: Vec<usize>,
    /// A position in `entry_lines`.
    selected: usize,
    /// The first line on the screen.
    offset: usize,
    /// The number of lines that fit on the screen.
    height: usize,
    /// The width for which the comments were wrapped.
    width: usize,
    has_comments: bool
}

impl ListState {
    /// Creates the list of the entries that match the filter, and selects the newest one.
    pub fn new(entries: &[Entry], filter: &EntryFilter, has_comments: bool) -> Result<Self, CliError> {
        let selected = filter.select(entries)?;
        let mut lines = Vec::new();

        for (day, day_entries) in format::by_day(&selected) {
            if !lines.is_empty() {
                lines.push(ListLine::Blank);
            }

            lines.push(ListLine::Day(day));
            lines.push(ListLine::Blank);
            lines.extend(day_entries.into_iter().cloned().map(ListLine::Entry));
        }

        let entry_lines = entry_lines(&lines);
        let mut list = Self { lines, entry_lines, selected: 0, offset: 0, height: 0, width: 0, has_comments };

        if let Some(newest) = selected.last() {
            list.select_nearest(newest);
        }

        Ok(list)
    }

    /// Selects the given entry or, if it isn't in the list, the one that starts closest to it.
    pub fn select_nearest(&mut self, target: &Entry) {
        let nearest = self.entry_lines.iter().enumerate()
            .filter_map(|(position, line)| match &self.lines[*line] {
                ListLine::Entry(entry) => Some((position, entry)),
                _ => None
            })
            .min_by_key(|(_, entry)| (*entry != target, (entry.from - target.from).num_seconds().abs()));

        if let Some((position, _)) = nearest {
            self.selected = position;
        }
    }

    pub fn handle(&mut self, key: KeyEvent) -> ListAction {
        if super::is_ctrl_c(&key) {
            return ListAction::Quit;
        }

        let last = self.entry_lines.len().saturating_sub(1);

        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => return ListAction::Quit,
            KeyCode::Enter => {
                if let Some(ListLine::Entry(entry)) = self.entry_lines.get(self.selected).map(|line| &self.lines[*line]) {
                    return ListAction::Edit(entry.clone());
                }
            },
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = last.min(self.selected + 1),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = last,
            KeyCode::PageUp => {
                let target = self.selected_line().saturating_sub(self.height);
                let position = self.entry_lines.iter().take_while(|line| **line < target).count();
                self.selected = position.min(self.selected.saturating_sub(1));
            },
            KeyCode::PageDown => {
                let target = self.selected_line() + self.height;
                let position = self.entry_lines.iter().take_while(|line| **line <= target).count().saturating_sub(1);
                self.selected = last.min(position.max(self.selected + 1));
            },
            _ => ()
        }

        ListAction::None
    }

    /// Gets the line of the selected entry.
    fn selected_line(&self) -> usize {
        self.entry_lines.get(self.selected).copied().unwrap_or_default()
    }

    /// Gets the line after the selected entry and its comment.
    fn selected_end(&self) -> usize {
        let comment = self.lines.iter().skip(self.selected_line() + 1).take_while(|line| matches!(line, ListLine::Comment(_)));

        self.selected_line() + 1 + comment.count()
    }

    /// Puts the comments below their entries, wrapped for a screen of the given width.
    fn wrap_comments(&mut self, width: usize) {
        if !self.has_comments || width == self.width {
            return;
        }

        self.width = width;

        for line in std::mem::take(&mut self.lines) {
            let comment = match &line {
                ListLine::Comment(_) => continue,
                ListLine::Entry(entry) => wrap(&entry.comment, width.saturating_sub(COMMENT_INDENT.len())),
                _ => Vec::new()
            };

            self.lines.push(line);
            self.lines.extend(comment.into_iter().map(ListLine::Comment));
        }

        self.entry_lines = entry_lines(&self.lines);
    }

    pub fn render(&mut self, frame: &mut Frame<'_>) {
        let (area, keys) = super::split(frame.area());

        if self.entry_lines.is_empty() {
            frame.render_widget("No entries found.", area);
            super::render_keys(frame, keys, &["Esc quit"]);
            return;
        }

        self.height = area.height.into();
        self.wrap_comments(area.width.into());
        self.scroll();

        let selected_lines = self.selected_line()..self.selected_end();
        let lines: Vec<Line<'_>> = self.lines.iter().enumerate().skip(self.offset).take(self.height)
            .map(|(position, line)| {
                let spans = match line {
                    ListLine::Blank => Vec::new(),
                    ListLine::Day(day) => vec![to_span(&format::date(*day))],
                    ListLine::Entry(entry) => {
                        let mut spans = vec![Span::raw("    ")];
                        spans.extend(format::entry_row(entry).iter().map(to_span));
                        spans
                    },
                    ListLine::Comment(text) => vec![Span::raw(COMMENT_INDENT), to_span(&text.bright_cyan())]
                };

                if selected_lines.contains(&position) {
                    let text: String = spans.iter().map(|span| span.content.as_ref()).collect();
                    let padding = usize::from(area.width).saturating_sub(Span::raw(text.as_str()).width());
                    return Line::styled(text + &" ".repeat(padding), Style::new().reversed());
                }

                Line::from(spans)
            })
            .collect();

        frame.render_widget(Text::from(lines), area);
        super::render_keys(frame, keys, &["Enter edit", "Up/Down select", "Esc quit"]);
    }

    /// Changes the offset so that the selected entry is on the screen, together with its comment and
    /// the heading of its day if it is the first one of that day. If not all of it fits, its row does.
    fn scroll(&mut self) {
        let row = self.selected_line();
        let is_first_of_day = row >= 2 && matches!(self.lines[row - 2], ListLine::Day(_));
        let first = if is_first_of_day { row - 2 } else { row };

        self.offset = self.offset.min(first).max(self.selected_end().saturating_sub(self.height)).min(row);
    }
}

/// Finds the positions of the lines that hold an entry.
fn entry_lines(lines: &[ListLine]) -> Vec<usize> {
    (0..lines.len()).filter(|line| matches!(lines[*line], ListLine::Entry(_))).collect()
}

/// Splits a comment into lines that aren't wider than the given width, between words
/// if possible. Its own line breaks are kept.
fn wrap(comment: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();

    for line in comment.lines() {
        let mut current = String::new();
        let mut used = 0;

        for word in line.split_inclusive(' ') {
            if used > 0 && used + Span::raw(word.trim_end_matches(' ')).width() > width {
                lines.push(std::mem::take(&mut current));
                used = 0;
            }

            // Only a word that is wider than a whole line is split.
            for grapheme in Span::raw(word).styled_graphemes(Style::new()) {
                let grapheme_width = Span::raw(grapheme.symbol).width();

                if used > 0 && used + grapheme_width > width {
                    if grapheme.symbol == " " {
                        continue;
                    }

                    lines.push(std::mem::take(&mut current));
                    used = 0;
                }

                current.push_str(grapheme.symbol);
                used += grapheme_width;
            }
        }

        lines.push(current);
    }

    for line in &mut lines {
        line.truncate(line.trim_end().len());
    }

    lines
}

/// Converts a part of a text for the command line, with its color.
fn to_span(part: &ColoredString) -> Span<'static> {
    let text = Span::raw(String::from(&**part));

    match part.fgcolor() {
        Some(color) => text.fg(to_color(color)),
        None => text
    }
}

fn to_color(color: colored::Color) -> Color {
    match color {
        colored::Color::Green => Color::Green,
        colored::Color::Magenta => Color::Magenta,
        colored::Color::BrightMagenta => Color::LightMagenta,
        colored::Color::Cyan => Color::Cyan,
        colored::Color::BrightCyan => Color::LightCyan,
        colored::Color::BrightRed => Color::LightRed,
        colored::Color::BrightYellow => Color::LightYellow,
        // The rows, comments and dates use no other colors.
        _ => Color::Reset
    }
}

#[cfg(test)]
mod test {
    use chrono::{DateTime, Local, TimeZone, Utc};
    use ratatui::style::Modifier;

    use super::{*, super::test::{ctrl, draw, key, lines}};

    fn entry(from: (u32, u32, u32, u32), to: (u32, u32, u32, u32), names: &str) -> Entry {
        let time = |(day, hour, minute, second)| Local.with_ymd_and_hms(2020, 12, day, hour, minute, second).unwrap().with_timezone(&Utc);
        let core: crate::entries::EntryCore = names.parse().unwrap();

        Entry { from: time(from), to: time(to), activity: core.activity, project: core.project, tags: core.tags, comment: String::new() }
    }

    /// The entries of the approved mockup, three years earlier.
    fn entries() -> Vec<Entry> {
        let mut entries = vec![
            entry((21, 8, 30, 0), (21, 12, 0, 0), "work +remote"),
            entry((21, 12, 0, 0), (21, 12, 45, 0), "lunch"),
            entry((21, 12, 45, 0), (21, 18, 10, 33), "coding:dlog +rust"),
            entry((22, 9, 1, 0), (22, 9, 47, 31), "emails"),
            entry((22, 9, 47, 31), (22, 12, 30, 18), "coding:ceridian +flutter +windows +time tracking module +ffi"),
            entry((22, 13, 10, 0), (22, 17, 55, 42), "work:customer documentation +writing"),
            entry((22, 22, 15, 0), (23, 0, 40, 12), "reading:the count of monte cristo"),
            entry((23, 8, 58, 12), (23, 10, 31, 40), "work:quarterly planning +meeting +remote"),
            entry((23, 10, 31, 40), (23, 12, 5, 9), "coding:dlog +rust +tests"),
            entry((23, 12, 5, 9), (23, 12, 41, 55), "lunch"),
            entry((23, 17, 20, 3), (23, 17, 20, 3), "")
        ];
        entries.last_mut().unwrap().to = DateTime::UNIX_EPOCH;
        entries
    }

    fn list() -> ListState {
        ListState::new(&entries(), &EntryFilter::default(), false).unwrap()
    }

    /// Gets the index of the entry that Enter opens.
    fn selected(list: &mut ListState) -> usize {
        match list.handle(key(KeyCode::Enter)) {
            ListAction::Edit(entry) => entries().iter().position(|other| *other == entry).unwrap(),
            action => panic!("{:?}", action)
        }
    }

    fn assert_moves(list: &mut ListState, moves: &[(KeyCode, usize)]) {
        for (code, expected) in moves {
            assert_eq!(list.handle(key(*code)), ListAction::None);
            assert_eq!(selected(list), *expected, "{:?}", code);
        }
    }

    const ROWS: [&str; 22] = [
        "Wednesday, 23 December 2020",
        "",
        "    08:58:12 to 10:31:40 (01h 33m 28s)                work:quarterly planning +meeting +remote",
        "    10:31:40 to 12:05:09 (01h 33m 29s)                            coding:dlog +rust +tests",
        "    12:05:09 to 12:41:55 (00h 36m 46s)                                  lunch",
        "    17:20:03             incomplete",
        "",
        "Tuesday, 22 December 2020",
        "",
        "    09:01:00 to 09:47:31 (00h 46m 31s)                                 emails",
        "    09:47:31 to 12:30:18 (02h 42m 47s)                        coding:ceridian +flutter +windows +time tracking module +ffi",
        "    13:10:00 to 17:55:42 (04h 45m 42s)            work:customer documentation +writing",
        "    22:15:00 to 2020-12-23 00:40:12 (02h 25m 12s)      reading:the count of monte cristo",
        "",
        "Monday, 21 December 2020",
        "",
        "    08:30:00 to 12:00:00 (03h 30m 00s)                                   work +remote",
        "    12:00:00 to 12:45:00 (00h 45m 00s)                                  lunch",
        "    12:45:00 to 18:10:33 (05h 25m 33s)                            coding:dlog +rust",
        "",
        "",
        ""
    ];

    #[test]
    fn test_render_like_the_mockup() {
        for width in &[100_u16, 80] {
            let terminal = draw(*width, 24, |frame| list().render(frame));
            let actual = lines(terminal.backend().buffer());

            for (actual, expected) in actual.iter().zip(&ROWS) {
                let expected: String = expected.chars().take((*width).into()).collect();
                assert_eq!(*actual, expected.trim_end());
            }

            assert_eq!(actual[22], "─".repeat((*width).into()));
            assert_eq!(actual[23], "Enter edit   Up/Down select   Esc quit");
        }
    }

    #[test]
    fn test_render_colors() {
        let terminal = draw(100, 24, |frame| list().render(frame));
        let buffer = terminal.backend().buffer();
        let color = |x, y| buffer[(x, y)].fg;

        assert_eq!(color(0, 0), Color::Green);
        assert_eq!(color(4, 3), Color::Magenta);
        assert_eq!(color(26, 3), Color::LightMagenta);
        assert_eq!(color(66, 3), Color::Cyan);
        assert_eq!(color(73, 3), Color::LightRed);
        assert_eq!(color(78, 3), Color::LightYellow);

        // The selected row is reversed over its full width, without colors.
        for y in 0..24 {
            for x in 0..100 {
                assert_eq!(buffer[(x, y)].modifier.contains(Modifier::REVERSED), y == 5, "{} {}", x, y);
            }
        }
        assert_eq!(color(4, 5), Color::Reset);
    }

    #[test]
    fn test_no_entries() {
        let filter = EntryFilter { string: Some(String::from("nothing")), ..EntryFilter::default() };

        for list in &mut [ListState::new(&[], &EntryFilter::default(), true).unwrap(), ListState::new(&entries(), &filter, false).unwrap()] {
            let terminal = draw(80, 24, |frame| list.render(frame));
            let actual = lines(terminal.backend().buffer());
            assert_eq!((&*actual[0], &*actual[23]), ("No entries found.", "Esc quit"));

            for code in &[KeyCode::Enter, KeyCode::Up, KeyCode::Down, KeyCode::PageUp, KeyCode::PageDown, KeyCode::Home, KeyCode::End] {
                assert_eq!(list.handle(key(*code)), ListAction::None);
            }
            assert_eq!(list.handle(key(KeyCode::Esc)), ListAction::Quit);
        }
    }

    #[test]
    fn test_selection() {
        let mut list = list();
        assert_eq!(selected(&mut list), 10);

        // The order on the screen is 7 8 9 10, 3 4 5 6, 0 1 2.
        assert_moves(&mut list, &[
            (KeyCode::Down, 3), (KeyCode::Up, 10), (KeyCode::Up, 9),
            (KeyCode::Home, 7), (KeyCode::Up, 7),
            (KeyCode::End, 2), (KeyCode::Down, 2)
        ]);
    }

    #[test]
    fn test_pages() {
        let mut list = list();
        // Six lines for the entries
        draw(100, 8, |frame| list.render(frame));

        assert_moves(&mut list, &[
            (KeyCode::PageDown, 5), (KeyCode::PageDown, 1), (KeyCode::PageDown, 2), (KeyCode::PageDown, 2),
            (KeyCode::PageUp, 6), (KeyCode::PageUp, 3), (KeyCode::PageUp, 8), (KeyCode::PageUp, 7), (KeyCode::PageUp, 7)
        ]);

        // At least one entry further, even if there is almost no space.
        draw(100, 1, |frame| list.render(frame));
        assert_moves(&mut list, &[(KeyCode::PageDown, 8), (KeyCode::PageUp, 7)]);
    }

    #[test]
    fn test_scrolls_to_selection() {
        let mut list = list();
        let mut screen = |code| {
            list.handle(key(code));
            lines(draw(100, 8, |frame| list.render(frame)).backend().buffer())[..6].to_vec()
        };

        assert_eq!(screen(KeyCode::Null), ROWS[..6]);
        assert_eq!(screen(KeyCode::Down), ROWS[4..10]);
        assert_eq!(screen(KeyCode::Up), ROWS[4..10]);
        assert_eq!(screen(KeyCode::End), ROWS[13..19]);
        // The heading is shown together with the first entry of its day.
        assert_eq!(screen(KeyCode::Home), ROWS[..6]);
    }

    #[test]
    fn test_comments() {
        let mut entries = entries();
        entries[9].comment = String::from("first line\nsecond");
        entries[10].comment = String::from("running and running and running");
        let mut list = ListState::new(&entries, &EntryFilter::default(), true).unwrap();
        let all = [&ROWS[..5], &["      first line", "      second", ROWS[5], "      running and running and running", ""]].concat();

        for (code, selected) in &[(KeyCode::Null, 7..9), (KeyCode::Up, 4..7), (KeyCode::Up, 3..4)] {
            list.handle(key(*code));
            let terminal = draw(100, 12, |frame| list.render(frame));
            let buffer = terminal.backend().buffer();
            assert_eq!(lines(buffer)[..10], all[..]);

            for y in 0..10 {
                for x in 0..100 {
                    assert_eq!(buffer[(x, y)].modifier.contains(Modifier::REVERSED), selected.contains(&y), "{} {}", x, y);
                }
            }
            assert_eq!(buffer[(6, 5)].fg, if selected.contains(&5) { Color::Reset } else { Color::LightCyan });
        }

        // The selected entry is shown with its whole comment, also after the width has changed.
        list.handle(key(KeyCode::Down));
        list.handle(key(KeyCode::Down));
        assert_eq!(lines(draw(100, 7, |frame| list.render(frame)).backend().buffer())[..5], all[4..9]);
        assert_eq!(lines(draw(20, 7, |frame| list.render(frame)).backend().buffer())[1..5],
            ["    17:20:03", "      running and", "      running and", "      running"]);
        // The list stays where it is when there is more space.
        assert_eq!(lines(draw(100, 12, |frame| list.render(frame)).backend().buffer())[..4], all[6..10]);
        // If it doesn't fit, the row has priority.
        assert_eq!(lines(draw(20, 5, |frame| list.render(frame)).backend().buffer())[..3],
            ["    17:20:03", "      running and", "      running and"]);

        let mut without = ListState::new(&entries, &EntryFilter::default(), false).unwrap();
        assert_eq!(lines(draw(130, 24, |frame| without.render(frame)).backend().buffer())[..22], ROWS);
    }

    #[test]
    fn test_wrap() {
        for (comment, width, expected) in vec![
            ("one two three", 7, vec!["one two", "three"]),
            ("one two three", 100, vec!["one two three"]),
            ("  indented text", 10, vec!["  indented", "text"]),
            ("a\n\nb", 5, vec!["a", "", "b"]),
            ("abcdefgh ij", 3, vec!["abc", "def", "gh", "ij"]),
            // Each of these characters takes two columns.
            ("日本語", 4, vec!["日本", "語"]),
            ("日本", 0, vec!["日", "本"]),
            ("", 5, vec![])
        ] {
            assert_eq!(wrap(comment, width), expected, "{:?} in {}", comment, width);
        }
    }

    #[test]
    fn test_quit() {
        for key in &[key(KeyCode::Esc), key(KeyCode::Char('q')), ctrl('c')] {
            assert_eq!(list().handle(*key), ListAction::Quit);
        }
        assert_eq!(list().handle(key(KeyCode::Char('c'))), ListAction::None);
    }

    #[test]
    fn test_filter() {
        let filter = EntryFilter { activity_project_tags: vec![String::from("lunch")], ..EntryFilter::default() };
        let mut list = ListState::new(&entries(), &filter, false).unwrap();

        assert_eq!(selected(&mut list), 9);
        assert_moves(&mut list, &[(KeyCode::Down, 1)]);
    }

    #[test]
    fn test_select_nearest() {
        let mut list = list();
        let entries = entries();

        list.select_nearest(&entries[4]);
        assert_eq!(selected(&mut list), 4);

        // An entry that isn't in the list
        list.select_nearest(&entry((21, 12, 40, 0), (21, 12, 41, 0), "new"));
        assert_eq!(selected(&mut list), 2);

        // Of two entries with the same start, the equal one
        let twins = [Entry { comment: String::from("first"), ..entries[0].clone() }, entries[0].clone()];
        let mut list = ListState::new(&twins, &EntryFilter::default(), false).unwrap();
        list.select_nearest(&twins[1]);
        assert_eq!(list.handle(key(KeyCode::Enter)), ListAction::Edit(twins[1].clone()));
        list.select_nearest(&twins[0]);
        assert_eq!(list.handle(key(KeyCode::Enter)), ListAction::Edit(twins[0].clone()));
    }
}
