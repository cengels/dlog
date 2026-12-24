use chrono::{DateTime, Local, Utc};
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
    style::{Style, Stylize},
    text::{Line, Span, Text},
    widgets::{Block, Clear, Padding, Paragraph, Wrap}
};

use crate::{entries::{Entry, split_tags}, errors::InvalidFormatError, input::{self, TimeInput}};

const DATETIME_FORMAT: &str = "%Y-%m-%d %H:%M:%S";
const LABELS: [&str; 6] = ["Start", "End", "Activity", "Project", "Tags", "Comment"];
const LABEL_WIDTH: u16 = 10;
const MARGIN: u16 = 2;
const MESSAGE_HEIGHT: u16 = 2;

/// What to do after a key was pressed in the form.
#[derive(Debug, PartialEq)]
pub enum FormAction {
    None,
    /// Leaves the form without saving.
    Cancel,
    Quit,
    /// Saves the changed entry.
    Save(Entry)
}

/// A line of text that can be edited.
struct Field {
    text: String,
    /// The text at the start. A field that still has it keeps the stored value.
    original: String,
    /// The position of the cursor in bytes.
    cursor: usize,
    /// The position of the first visible character in bytes.
    offset: usize
}

/// The form with all fields of an entry.
pub struct FormState {
    entry: Entry,
    fields: [Field; 6],
    focused: usize,
    error: Option<String>,
    /// Whether the question about discarding the changes is shown.
    is_discarding: bool
}

impl Field {
    fn new(text: String) -> Self {
        Self { original: text.clone(), cursor: text.len(), offset: 0, text }
    }

    fn is_changed(&self) -> bool {
        self.text != self.original
    }

    /// Gets the text for the screen: without control characters, such as line breaks, which
    /// have no width. The replacements have the same length, so all positions stay valid.
    fn visible_text(&self) -> String {
        self.text.chars()
            .map(|c| if !c.is_control() { c } else if c.len_utf8() == 1 { ' ' } else { '\u{a0}' })
            .collect()
    }

    /// Gets the positions between the visible characters, which can consist of several `char`s.
    fn boundaries(&self) -> Vec<usize> {
        let text = Span::raw(self.visible_text());
        let mut position = 0;

        std::iter::once(0)
            .chain(text.styled_graphemes(Style::new()).map(|grapheme| {
                position += grapheme.symbol.len();
                position
            }))
            .collect()
    }

    fn previous(&self) -> usize {
        self.boundaries().into_iter().rev().find(|position| *position < self.cursor).unwrap_or(0)
    }

    fn next(&self) -> usize {
        self.boundaries().into_iter().find(|position| *position > self.cursor).unwrap_or_else(|| self.text.len())
    }

    fn insert(&mut self, text: &str) {
        self.text.insert_str(self.cursor, text);
        self.cursor += text.len();
    }

    fn remove(&mut self, start: usize, end: usize) {
        self.text.replace_range(start..end, "");
        self.cursor = start;
    }

    /// Changes the offset so that the cursor is within the width, and no space is left
    /// unused while text is hidden on the left. Returns the column of the cursor.
    fn scroll(&mut self, width: usize) -> usize {
        let text = self.visible_text();
        let boundaries = self.boundaries();
        // The first position from which the text up to `end` fits, with one column left for the cursor.
        let first_fitting = |end: usize| {
            let mut used = 0;
            let mut first = end;

            for pair in boundaries.windows(2).rev().filter(|pair| pair[1] <= end) {
                used += Span::raw(&text[pair[0]..pair[1]]).width();
                if used >= width {
                    break;
                }
                first = pair[0];
            }

            first
        };

        self.offset = self.offset.min(self.cursor).min(first_fitting(text.len())).max(first_fitting(self.cursor));

        Span::raw(&text[self.offset..self.cursor]).width()
    }
}

impl FormState {
    pub fn new(entry: &Entry) -> Self {
        let time = |time: &DateTime<Utc>| time.with_timezone(&Local).format(DATETIME_FORMAT).to_string();
        let tags: Vec<String> = entry.tags.iter().map(|tag| format!("+{}", tag)).collect();

        Self {
            fields: [
                Field::new(time(&entry.from)),
                Field::new(if entry.is_incomplete() { String::new() } else { time(&entry.to) }),
                Field::new(entry.activity.clone()),
                Field::new(entry.project.clone()),
                Field::new(tags.join(" ")),
                Field::new(entry.comment.clone())
            ],
            entry: entry.clone(),
            focused: 0,
            error: None,
            is_discarding: false
        }
    }

    /// Shows an error below the fields.
    pub fn show_error(&mut self, message: &str) {
        self.error = Some(message.to_owned());
    }

    pub fn handle(&mut self, key: KeyEvent) -> FormAction {
        if super::is_ctrl_c(&key) {
            return FormAction::Quit;
        }

        if self.is_discarding {
            match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') => return FormAction::Cancel,
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => self.is_discarding = false,
                _ => ()
            }

            return FormAction::None;
        }

        let count = self.fields.len();
        let is_changed = self.is_changed();
        let field = &mut self.fields[self.focused];

        match key.code {
            KeyCode::Enter => return self.save(),
            KeyCode::Esc if is_changed => self.is_discarding = true,
            KeyCode::Esc => return FormAction::Cancel,
            KeyCode::Tab | KeyCode::Down => self.focused = (self.focused + 1) % count,
            KeyCode::BackTab | KeyCode::Up => self.focused = (self.focused + count - 1) % count,
            KeyCode::Left => field.cursor = field.previous(),
            KeyCode::Right => field.cursor = field.next(),
            KeyCode::Home => field.cursor = 0,
            KeyCode::End => field.cursor = field.text.len(),
            KeyCode::Backspace => field.remove(field.previous(), field.cursor),
            KeyCode::Delete => field.remove(field.cursor, field.next()),
            // Windows reports AltGr, which many keyboards need for characters, as Ctrl+Alt.
            KeyCode::Char(c) if key.modifiers.contains(KeyModifiers::CONTROL) == key.modifiers.contains(KeyModifiers::ALT) => field.insert(c.encode_utf8(&mut [0; 4])),
            _ => ()
        }

        FormAction::None
    }

    /// Inserts pasted text into the current field, with spaces instead of line breaks.
    pub fn paste(&mut self, text: &str) {
        if !self.is_discarding {
            self.fields[self.focused].insert(&text.replace("\r\n", " ").replace(|c| c == '\r' || c == '\n', " "));
        }
    }

    fn is_changed(&self) -> bool {
        self.fields.iter().any(Field::is_changed)
    }

    fn save(&mut self) -> FormAction {
        if !self.is_changed() {
            return FormAction::Cancel;
        }

        match self.build() {
            Ok(entry) => FormAction::Save(entry),
            Err(message) => {
                self.show_error(&message);
                FormAction::None
            }
        }
    }

    /// Creates the changed version of the entry. Unchanged fields keep their exact values,
    /// which may differ from what is shown. The values are checked when they are saved.
    fn build(&self) -> Result<Entry, String> {
        let [start, end, activity, project, tags, comment] = &self.fields;
        let mut entry = self.entry.clone();

        if start.is_changed() {
            entry.from = parse_time("Start", &start.text, |time| input::resolve_start(time, &self.entry.from))?;
        }
        if end.is_changed() {
            let from = entry.from;
            entry.to = parse_time("End", &end.text, |time| input::resolve_end(time, &from))?;
        }
        if activity.is_changed() {
            entry.activity = activity.text.trim().to_owned();
        }
        if project.is_changed() {
            entry.project = project.text.trim().to_owned();
        }
        if tags.is_changed() {
            let (before, tags) = split_tags(&tags.text);

            if !before.trim().is_empty() {
                return Err(format!("Each tag must start with a +: {}", before.trim()));
            }

            entry.tags = tags;
        }
        if comment.is_changed() {
            entry.comment = comment.text.clone();
        }

        Ok(entry)
    }

    pub fn render(&mut self, frame: &mut Frame<'_>) {
        let (area, keys) = super::split(frame.area());
        let title = if self.entry.is_incomplete() { "Edit incomplete entry" } else { "Edit entry" };
        let count = self.fields.len() as u16;
        // Leave out the empty lines if there is no space for them.
        let gap = if area.height >= 2 + 2 * count + MESSAGE_HEIGHT { 1 } else { 0 };
        let rows = area.rows().skip(1 + usize::from(gap)).step_by(1 + usize::from(gap));

        frame.render_widget(title, Rect { height: area.height.min(1), ..area });

        for (i, (field, row)) in self.fields.iter_mut().zip(rows).enumerate() {
            let label_area = Rect { x: row.x + MARGIN, ..row }.intersection(row);
            let text_area = Rect { x: row.x + MARGIN + LABEL_WIDTH, width: row.width.saturating_sub(2 * MARGIN + LABEL_WIDTH), ..row };
            let is_focused = i == self.focused;

            if !is_focused {
                field.offset = 0;
            }

            let cursor = if is_focused { field.scroll(text_area.width.into()) as u16 } else { 0 };

            frame.render_widget(LABELS[i], label_area);
            frame.render_widget(Paragraph::new(&field.visible_text()[field.offset..]).underlined(), text_area);

            if is_focused && !self.is_discarding && text_area.width > 0 {
                frame.set_cursor_position((text_area.x + cursor, text_area.y));
            }
        }

        if let Some(error) = &self.error {
            let message_area = Rect {
                x: area.x + MARGIN,
                y: area.y + 2 + (1 + gap) * count,
                width: area.width.saturating_sub(2 * MARGIN),
                height: MESSAGE_HEIGHT
            };
            let message = Line::from(vec!["error".red(), Span::raw(format!(": {}", error))]);

            frame.render_widget(Paragraph::new(message).wrap(Wrap { trim: true }), message_area.intersection(area));
        }

        super::render_keys(frame, keys, &["Enter save", "Tab next field", "Esc cancel"]);

        if self.is_discarding {
            render_modal(frame);
        }
    }
}

/// Asks whether to discard the changes, on top of the form.
fn render_modal(frame: &mut Frame<'_>) {
    const CHOICES: &str = "y discard   n keep editing";

    let block = Block::bordered().padding(Padding::symmetric(3, 1));
    let screen = frame.area();
    let (width, height) = (CHOICES.len() as u16 + 8, 7);
    let area = Rect {
        x: screen.width.saturating_sub(width) / 2,
        y: (screen.height * 2 / 5).saturating_sub(height / 2),
        width,
        height
    }.intersection(screen);

    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(Text::from(vec![Line::raw("Discard changes?"), Line::default(), Line::raw(CHOICES)])).block(block), area);
}

/// Parses the text of a field with a time. An empty field means that the time is missing.
fn parse_time(
    label: &str,
    text: &str,
    resolve: impl FnOnce(TimeInput) -> Result<DateTime<Utc>, InvalidFormatError>
) -> Result<DateTime<Utc>, String> {
    if text.trim().is_empty() {
        return Ok(DateTime::UNIX_EPOCH);
    }

    input::parse_time(text).and_then(resolve)
        .map_err(|error| if error.partial_match {
            format!("{}: {}", label, error)
        } else {
            format!("{} is not a valid date-time: {}", label, text.trim())
        })
}

#[cfg(test)]
mod test {
    use chrono::{TimeZone, Timelike};
    use ratatui::{layout::Position, style::{Color, Modifier}};

    use super::{*, super::test::{ctrl, draw, key, lines}};

    const COMMENT: &str = "Compared the CLI with dart:ffi and measured 3000 entries; the native library needs 3 to 7 ms per call, so it wins.";

    fn time(day: u32, hour: u32, minute: u32, second: u32) -> DateTime<Utc> {
        Local.with_ymd_and_hms(2020, 12, day, hour, minute, second).unwrap().with_timezone(&Utc)
    }

    /// The entry of the approved mockup.
    fn entry() -> Entry {
        Entry {
            from: time(22, 9, 47, 31),
            to: time(22, 12, 30, 18),
            activity: String::from("coding"),
            project: String::from("ceridian"),
            tags: ["flutter", "windows", "time tracking module", "ffi"].iter().map(ToString::to_string).collect(),
            comment: String::from(COMMENT)
        }
    }

    fn incomplete_entry() -> Entry {
        Entry { from: time(23, 17, 20, 3), ..Entry::new() }
    }

    fn type_text(form: &mut FormState, text: &str) {
        for c in text.chars() {
            assert_eq!(form.handle(key(KeyCode::Char(c))), FormAction::None);
        }
    }

    /// Goes to the field and replaces its text.
    fn set(form: &mut FormState, label: &str, text: &str) {
        while LABELS[form.focused] != label {
            form.handle(key(KeyCode::Tab));
        }
        form.handle(key(KeyCode::End));
        while !form.fields[form.focused].text.is_empty() {
            form.handle(key(KeyCode::Backspace));
        }
        type_text(form, text);
    }

    /// Sets the fields and presses Enter. Returns the entry to be saved, or the error.
    fn save(entry: &Entry, changes: &[(&str, &str)]) -> Result<Entry, String> {
        let mut form = FormState::new(entry);

        for (label, text) in changes {
            set(&mut form, label, text);
        }

        match form.handle(key(KeyCode::Enter)) {
            FormAction::Save(entry) => Ok(entry),
            FormAction::None => Err(form.error.unwrap()),
            action => panic!("{:?}", action)
        }
    }

    fn screen(form: &mut FormState, width: u16, height: u16) -> Vec<String> {
        lines(draw(width, height, |frame| form.render(frame)).backend().buffer())
    }

    #[test]
    fn test_render_like_the_mockup() {
        for width in &[100_u16, 80] {
            let actual = screen(&mut FormState::new(&entry()), *width, 24);

            assert_eq!(actual[..12], [
                "Edit entry",
                "",
                "  Start     2020-12-22 09:47:31",
                "",
                "  End       2020-12-22 12:30:18",
                "",
                "  Activity  coding",
                "",
                "  Project   ceridian",
                "",
                "  Tags      +flutter +windows +time tracking module +ffi",
                ""
            ]);
            assert_eq!(actual[12], format!("  Comment   {}", &COMMENT[..usize::from(*width) - 14]).trim_end());
            assert_eq!(actual[13..22], [""; 9]);
            assert_eq!(actual[22], "─".repeat((*width).into()));
            assert_eq!(actual[23], "Enter save   Tab next field   Esc cancel");
        }
    }

    #[test]
    fn test_render_incomplete_entry() {
        let actual = screen(&mut FormState::new(&incomplete_entry()), 80, 24);

        assert_eq!(actual[0], "Edit incomplete entry");
        assert_eq!(actual[2], "  Start     2020-12-23 17:20:03");
        assert_eq!(actual[4], "  End");
        assert_eq!(actual[12], "  Comment");
    }

    #[test]
    fn test_render_fields_and_error() {
        let mut form = FormState::new(&entry());
        form.show_error("Overlaps work:customer documentation from 13:10:00 to 17:55:42 (04h 45m 42s)");
        let mut terminal = draw(100, 24, |frame| form.render(frame));

        assert_eq!(terminal.get_cursor_position().unwrap(), Position::new(31, 2));
        let buffer = terminal.backend().buffer();
        assert_eq!(lines(buffer)[14], "  error: Overlaps work:customer documentation from 13:10:00 to 17:55:42 (04h 45m 42s)");
        assert_eq!((buffer[(2, 14)].fg, buffer[(7, 14)].fg), (Color::Red, Color::Reset));

        // Each field is underlined over its full width.
        for x in 0..100 {
            assert_eq!(buffer[(x, 6)].modifier.contains(Modifier::UNDERLINED), (12..98).contains(&x), "{}", x);
        }

        // A long message uses the second line.
        assert!(screen(&mut form, 60, 24)[15].ends_with("(04h 45m 42s)"));
    }

    #[test]
    fn test_render_small_terminal() {
        let mut form = FormState::new(&entry());
        form.show_error("message");
        let actual = screen(&mut form, 80, 12);

        assert_eq!(actual[1], "  Start     2020-12-22 09:47:31");
        assert_eq!(actual[6][..20], *"  Comment   Compared");
        assert_eq!(actual[8], "  error: message");

        // Must not crash, no matter how small it is.
        for (width, height) in &[(1, 1), (13, 3), (14, 24), (80, 1), (15, 8)] {
            form.is_discarding = !form.is_discarding;
            screen(&mut form, *width, *height);
        }
    }

    #[test]
    fn test_modal() {
        let mut form = FormState::new(&entry());
        set(&mut form, "Project", "dlog");
        assert_eq!(form.handle(key(KeyCode::Esc)), FormAction::None);

        let actual = screen(&mut form, 80, 24);
        let border = "─".repeat(32);
        let row = |text: &str| format!("│   {:<29}│", text);
        let modal: Vec<String> = actual[6..13].iter().map(|line| line.chars().skip(23).take(34).collect()).collect();
        assert_eq!(modal, [
            format!("┌{}┐", border), row(""), row("Discard changes?"), row(""), row("y discard   n keep editing"), row(""), format!("└{}┘", border)
        ]);
        // The form stays visible around it.
        assert_eq!(actual[4], "  End       2020-12-22 12:30:18");

        // Typing doesn't reach the form.
        type_text(&mut form, "x");
        assert_eq!(form.handle(key(KeyCode::Enter)), FormAction::None);
        assert_eq!(form.fields[3].text, "dlog");

        for code in &[KeyCode::Char('n'), KeyCode::Esc] {
            form.is_discarding = true;
            assert_eq!(form.handle(key(*code)), FormAction::None);
            assert!(!form.is_discarding);
        }
        assert_eq!(form.fields[3].text, "dlog");

        form.handle(key(KeyCode::Esc));
        assert_eq!(form.handle(key(KeyCode::Char('y'))), FormAction::Cancel);
    }

    #[test]
    fn test_leaves_without_changes() {
        for code in &[KeyCode::Esc, KeyCode::Enter] {
            assert_eq!(FormState::new(&entry()).handle(key(*code)), FormAction::Cancel);

            // A change that was taken back is none.
            let mut form = FormState::new(&entry());
            type_text(&mut form, "x");
            form.handle(key(KeyCode::Backspace));
            assert_eq!(form.handle(key(*code)), FormAction::Cancel);
        }
    }

    #[test]
    fn test_ctrl_c_quits() {
        let mut form = FormState::new(&entry());
        type_text(&mut form, "x");
        assert_eq!(form.handle(ctrl('c')), FormAction::Quit);
        form.handle(key(KeyCode::Esc));
        assert_eq!(form.handle(ctrl('c')), FormAction::Quit);
    }

    #[test]
    fn test_focus() {
        let mut form = FormState::new(&entry());

        for (code, expected) in &[
            (KeyCode::Tab, 1), (KeyCode::Down, 2), (KeyCode::Up, 1), (KeyCode::BackTab, 0),
            (KeyCode::BackTab, 5), (KeyCode::Tab, 0), (KeyCode::Up, 5), (KeyCode::Down, 0)
        ] {
            form.handle(key(*code));
            assert_eq!(form.focused, *expected, "{:?}", code);
        }
    }

    #[test]
    fn test_editing_text() {
        let mut form = FormState::new(&incomplete_entry());
        set(&mut form, "Activity", "bcd");

        for (code, expected) in &[
            (KeyCode::Home, "bcd"), (KeyCode::Char('ä'), "äbcd"), (KeyCode::Delete, "äcd"),
            (KeyCode::Right, "äcd"), (KeyCode::Backspace, "äd"), (KeyCode::Backspace, "d"), (KeyCode::Backspace, "d"),
            (KeyCode::End, "d"), (KeyCode::Delete, "d"), (KeyCode::Right, "d"),
            (KeyCode::Left, "d"), (KeyCode::Left, "d"), (KeyCode::Char('日'), "日d")
        ] {
            form.handle(key(*code));
            assert_eq!(form.fields[2].text, *expected, "{:?}", code);
        }
    }

    #[test]
    fn test_paste() {
        let mut form = FormState::new(&incomplete_entry());
        set(&mut form, "Comment", "[]");
        form.handle(key(KeyCode::Left));
        form.paste("ä\r\nb\nc\rd");
        form.handle(key(KeyCode::Char('!')));
        assert_eq!(form.fields[5].text, "[ä b c d!]");

        form.is_discarding = true;
        form.paste("y");
        assert_eq!(form.fields[5].text, "[ä b c d!]");
        assert!(form.is_discarding);
    }

    #[test]
    fn test_character_of_several_chars_is_one_step() {
        // A combining accent, and a family of three
        let mut form = FormState::new(&Entry { activity: String::from("e\u{301}👨\u{200d}👩\u{200d}👧"), ..incomplete_entry() });
        form.focused = 2;

        form.handle(key(KeyCode::Left));
        form.handle(key(KeyCode::Char('x')));
        assert_eq!(form.fields[2].text, "e\u{301}x👨\u{200d}👩\u{200d}👧");
        form.handle(key(KeyCode::Delete));
        form.handle(key(KeyCode::Backspace));
        form.handle(key(KeyCode::Backspace));
        assert_eq!(form.fields[2].text, "");
    }

    #[test]
    fn test_modifiers() {
        let mut form = FormState::new(&incomplete_entry());
        set(&mut form, "Activity", "");

        for (modifiers, c) in &[
            (KeyModifiers::CONTROL, 'a'), (KeyModifiers::ALT, 'b'),
            (KeyModifiers::SHIFT, 'C'), (KeyModifiers::CONTROL | KeyModifiers::ALT, '@')
        ] {
            form.handle(KeyEvent::new(KeyCode::Char(*c), *modifiers));
        }
        assert_eq!(form.fields[2].text, "C@");
    }

    #[test]
    fn test_cursor_and_scrolling() {
        // Leaves ten columns for the text.
        let mut form = FormState::new(&Entry { comment: String::from("abcdefghijklmnop"), ..entry() });
        form.focused = 5;
        let mut step = |code| {
            form.handle(key(code));
            let mut terminal = draw(24, 24, |frame| form.render(frame));
            let cursor = terminal.get_cursor_position().unwrap();
            (lines(terminal.backend().buffer())[12][12..].to_owned(), cursor.x - 12)
        };

        assert_eq!(step(KeyCode::Null), (String::from("hijklmnop"), 9));
        assert_eq!(step(KeyCode::Left), (String::from("hijklmnop"), 8));
        assert_eq!(step(KeyCode::Home), (String::from("abcdefghij"), 0));
        assert_eq!(step(KeyCode::Right), (String::from("abcdefghij"), 1));
        assert_eq!(step(KeyCode::End), (String::from("hijklmnop"), 9));
        // Removing text at the end shows more of the start.
        assert_eq!(step(KeyCode::Backspace), (String::from("ghijklmno"), 9));
    }

    #[test]
    fn test_wide_characters() {
        let mut form = FormState::new(&Entry { activity: String::from("日本語"), ..incomplete_entry() });
        form.focused = 2;
        let mut cursor = |code| {
            form.handle(key(code));
            draw(80, 24, |frame| form.render(frame)).get_cursor_position().unwrap().x - 12
        };

        assert_eq!(cursor(KeyCode::Null), 6);
        assert_eq!(cursor(KeyCode::Left), 4);
        assert_eq!(cursor(KeyCode::Char('é')), 5);
        assert_eq!(cursor(KeyCode::Home), 0);
    }

    #[test]
    fn test_line_breaks_are_kept() {
        let with_breaks = Entry { comment: String::from("one\ntwo\r\n\u{85}three"), ..entry() };
        let mut form = FormState::new(&with_breaks);
        assert_eq!(screen(&mut form, 80, 24)[12], "  Comment   one two   \u{a0}three".replace("   \u{a0}", "  \u{a0}"));

        form.focused = 5;
        type_text(&mut form, "!");
        match form.handle(key(KeyCode::Enter)) {
            FormAction::Save(entry) => assert_eq!(entry.comment, with_breaks.comment + "!"),
            action => panic!("{:?}", action)
        }
    }

    #[test]
    fn test_save_changes_only_edited_fields() {
        // Values that would not survive being parsed again
        let odd = Entry {
            activity: String::from(" a:b "),
            tags: vec![String::from("a +b"), String::from(" c")],
            ..entry()
        };

        assert_eq!(save(&odd, &[("Project", " dlog ")]), Ok(Entry { project: String::from("dlog"), ..odd.clone() }));
        assert_eq!(save(&odd, &[("Project", ""), ("Comment", "")]), Ok(Entry { project: String::new(), comment: String::new(), ..odd }));
    }

    #[test]
    fn test_save_tags() {
        let tags = |text| save(&entry(), &[("Tags", text)]).map(|entry| entry.tags);

        assert_eq!(tags("+rust  +c++ +ticket:42 +multi word"), Ok(["rust", "c++", "ticket:42", "multi word"].iter().map(ToString::to_string).collect()));
        assert_eq!(tags(""), Ok(Vec::new()));
        assert_eq!(tags("rust +tests"), Err(String::from("Each tag must start with a +: rust")));
    }

    #[test]
    fn test_save_times() {
        let times = |changes: &[(&str, &str)]| save(&entry(), changes).map(|entry| (entry.from, entry.to));

        assert_eq!(times(&[("Start", "8:00")]), Ok((time(22, 8, 0, 0), entry().to)));
        assert_eq!(times(&[("End", "13:00:05")]), Ok((entry().from, time(22, 13, 0, 5))));
        assert_eq!(times(&[("End", "1:00")]), Ok((entry().from, time(23, 1, 0, 0))));
        assert_eq!(times(&[("Start", "2020-12-20 10:00"), ("End", "11:00")]), Ok((time(20, 10, 0, 0), time(20, 11, 0, 0))));

        let now = save(&incomplete_entry(), &[("End", "now")]).unwrap().to;
        assert!(now.nanosecond() == 0 && (Utc::now() - now).num_seconds() < 5);
    }

    #[test]
    fn test_save_invalid_times() {
        let error = |label, text| save(&entry(), &[(label, text)]).unwrap_err();

        assert_eq!(error("End", "yesterdya at 12:30"), "End is not a valid date-time: yesterdya at 12:30");
        assert_eq!(error("Start", "x"), "Start is not a valid date-time: x");
        assert!(error("End", "0 days ago").starts_with("End: No matching format found for \"0\"."));

        // An empty time is refused when saving, unless the entry has no end yet.
        assert_eq!(save(&entry(), &[("End", " ")]).unwrap().to.timestamp(), 0);
        assert!(save(&incomplete_entry(), &[("Activity", "coding")]).unwrap().is_incomplete());
    }

    #[test]
    fn test_error_keeps_input() {
        let mut form = FormState::new(&entry());
        set(&mut form, "End", "nonsense");
        assert_eq!(form.handle(key(KeyCode::Enter)), FormAction::None);

        let actual = screen(&mut form, 80, 24);
        assert_eq!(actual[4], "  End       nonsense");
        assert_eq!(actual[14], "  error: End is not a valid date-time: nonsense");
    }
}
