//! Single-line text input with a character-based cursor.

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Input {
    chars: Vec<char>,
    cursor: usize,
}

impl Input {
    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn chars(&self) -> &[char] {
        &self.chars
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    pub fn insert(&mut self, c: char) {
        self.chars.insert(self.cursor, c);
        self.cursor += 1;
    }

    pub fn backspace(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            self.chars.remove(self.cursor);
        }
    }

    /// Delete the character under the cursor (vim `x`, readline `Del`).
    pub fn delete(&mut self) {
        if self.cursor < self.chars.len() {
            self.chars.remove(self.cursor);
        }
        self.clamp_normal_if_past_end();
    }

    pub fn left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn right(&mut self) {
        self.cursor = (self.cursor + 1).min(self.chars.len());
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.chars.len();
    }

    /// Delete the word before the cursor (`Ctrl+W`); separators are
    /// whitespace and `/`.
    pub fn delete_word(&mut self) {
        let is_sep = |c: char| c.is_whitespace() || c == '/';
        let mut start = self.cursor;
        while start > 0 && is_sep(self.chars[start - 1]) {
            start -= 1;
        }
        while start > 0 && !is_sep(self.chars[start - 1]) {
            start -= 1;
        }
        self.chars.drain(start..self.cursor);
        self.cursor = start;
    }

    /// Delete everything before the cursor (`Ctrl+U`).
    pub fn delete_to_start(&mut self) {
        self.chars.drain(..self.cursor);
        self.cursor = 0;
    }

    /// Delete from the cursor to the end (vim `D`, readline `Ctrl+K`).
    pub fn delete_to_end(&mut self) {
        self.chars.truncate(self.cursor);
    }

    pub fn clear(&mut self) {
        self.chars.clear();
        self.cursor = 0;
    }

    /// Vim word motion `w`: start of the next word.
    pub fn word_forward(&mut self) {
        let n = self.chars.len();
        let mut i = self.cursor;
        let class = |c: char| c.is_alphanumeric() || c == '_';
        if i < n {
            let start_class = class(self.chars[i]);
            while i < n && class(self.chars[i]) == start_class && !self.chars[i].is_whitespace() {
                i += 1;
            }
        }
        while i < n && self.chars[i].is_whitespace() {
            i += 1;
        }
        self.cursor = i;
    }

    /// Vim word motion `b`: start of the previous word.
    pub fn word_backward(&mut self) {
        let class = |c: char| c.is_alphanumeric() || c == '_';
        let mut i = self.cursor;
        while i > 0 && self.chars[i - 1].is_whitespace() {
            i -= 1;
        }
        if i > 0 {
            let c = class(self.chars[i - 1]);
            while i > 0 && class(self.chars[i - 1]) == c && !self.chars[i - 1].is_whitespace() {
                i -= 1;
            }
        }
        self.cursor = i;
    }

    /// In vim normal mode the cursor sits *on* a character, never past the end.
    pub fn clamp_normal(&mut self) {
        if self.cursor >= self.chars.len() {
            self.cursor = self.chars.len().saturating_sub(1);
        }
    }

    fn clamp_normal_if_past_end(&mut self) {
        if self.cursor > self.chars.len() {
            self.cursor = self.chars.len();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(s: &str) -> Input {
        let mut i = Input::default();
        s.chars().for_each(|c| i.insert(c));
        i
    }

    #[test]
    fn editing() {
        let mut i = input("hello");
        i.left();
        i.backspace();
        assert_eq!(i.text(), "helo");
        i.home();
        i.delete();
        assert_eq!(i.text(), "elo");
        i.end();
        i.insert('!');
        assert_eq!(i.text(), "elo!");
    }

    #[test]
    fn ctrl_w_and_ctrl_u() {
        let mut i = input("src/foo bar");
        i.delete_word();
        assert_eq!(i.text(), "src/foo ");
        i.delete_word();
        assert_eq!(i.text(), "src/");
        i.delete_word();
        assert_eq!(i.text(), "");
        let mut i = input("abc def");
        i.left();
        i.left();
        i.delete_to_start();
        assert_eq!((i.text().as_str(), i.cursor()), ("ef", 0));
    }

    #[test]
    fn word_motions() {
        let mut i = input("foo bar/baz");
        i.home();
        i.word_forward();
        assert_eq!(i.cursor(), 4);
        i.word_forward();
        assert_eq!(i.cursor(), 7);
        i.end();
        i.word_backward();
        assert_eq!(i.cursor(), 8);
    }

    #[test]
    fn unicode_is_char_based() {
        let mut i = input("café");
        i.backspace();
        assert_eq!(i.text(), "caf");
    }
}
