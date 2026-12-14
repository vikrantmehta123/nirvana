use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers};
use unicode_width::UnicodeWidthStr;

/// The cursor is always a UTF-8 boundary. Display columns are computed
/// independently so that wide identifiers don't displace the terminal cursor.
pub struct Editor {
    pub text: String,
    cursor: usize,
}
impl Editor {
    pub fn new(text: String) -> Self {
        Self { text, cursor: 0 }
    }
    pub fn position(&self) -> (usize, usize) {
        let before = &self.text[..self.cursor];
        (
            before.matches('\n').count(),
            before
                .rsplit('\n')
                .next()
                .unwrap()
                .replace('\t', "    ")
                .width(),
        )
    }
    pub fn insert(&mut self, s: &str) {
        let s = s.replace("\r\n", "\n").replace('\r', "\n");
        self.text.insert_str(self.cursor, &s);
        self.cursor += s.len();
    }
    pub fn key(&mut self, key: KeyEvent) {
        let before = &self.text[..self.cursor];
        let after = &self.text[self.cursor..];
        let start = before.rfind('\n').map_or(0, |n| n + 1);
        let end = self.cursor + after.find('\n').unwrap_or(after.len());
        let prev = before.char_indices().next_back().map_or(0, |(i, _)| i);
        let next = self.cursor + after.chars().next().map_or(0, char::len_utf8);
        match key.code {
            Char('a') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.text.clear();
                self.cursor = 0;
            }
            Char(c)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.insert(&c.to_string())
            }
            Tab => self.insert("    "),
            Enter => self.insert("\n"),
            Home => self.cursor = start,
            End => self.cursor = end,
            Left => self.cursor = prev,
            Right => self.cursor = next,
            Up | Down => {
                let column = before[start..].chars().count();
                let (a, b) = if key.code == Up && start > 0 {
                    (
                        before[..start - 1].rfind('\n').map_or(0, |n| n + 1),
                        start - 1,
                    )
                } else if key.code == Down && end < self.text.len() {
                    (
                        end + 1,
                        self.text[end + 1..]
                            .find('\n')
                            .map_or(self.text.len(), |i| end + 1 + i),
                    )
                } else {
                    return;
                };
                self.cursor = self.text[a..b]
                    .char_indices()
                    .nth(column)
                    .map_or(b, |(i, _)| a + i);
            }
            Backspace => {
                self.text.drain(prev..self.cursor);
                self.cursor = prev;
            }
            Delete => {
                self.text.drain(self.cursor..next);
            }
            _ => {}
        }
    }
}
