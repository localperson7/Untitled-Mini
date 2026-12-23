//! Keyboard normalisation and a small single-line text editor.
//!
//! v0.1 bug: shortcuts were matched against the *character* the terminal sent.
//! With the owner's `us,ru` layout active, the Y/C/J keys arrive as `н`/`с`/`о`,
//! so letter shortcuts silently did nothing while Enter/Esc/Space still worked.
//! [`shortcut`] maps Cyrillic ЙЦУКЕН letters back to the Latin key in the same
//! physical position and folds case, so shortcuts work on either layout and
//! with Shift/Caps Lock.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use unicode_width::UnicodeWidthChar;

/// Russian ЙЦУКЕН letter → Latin QWERTY key at the same position.
fn latin_from_russian(c: char) -> Option<char> {
    let lower = c.to_lowercase().next()?;
    let latin = match lower {
        'й' => 'q',
        'ц' => 'w',
        'у' => 'e',
        'к' => 'r',
        'е' => 't',
        'н' => 'y',
        'г' => 'u',
        'ш' => 'i',
        'щ' => 'o',
        'з' => 'p',
        'ф' => 'a',
        'ы' => 's',
        'в' => 'd',
        'а' => 'f',
        'п' => 'g',
        'р' => 'h',
        'о' => 'j',
        'л' => 'k',
        'д' => 'l',
        'я' => 'z',
        'ч' => 'x',
        'с' => 'c',
        'м' => 'v',
        'и' => 'b',
        'т' => 'n',
        'ь' => 'm',
        _ => return None,
    };
    Some(latin)
}

/// The layout- and case-independent shortcut letter for a key, if any.
pub fn shortcut(code: KeyCode) -> Option<char> {
    match code {
        KeyCode::Char(c) => {
            Some(latin_from_russian(c).unwrap_or_else(|| c.to_lowercase().next().unwrap_or(c)))
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// A fresh key press.
    First,
    /// Auto-repeat while the key is held (only some terminals report it).
    Repeat,
}

/// Classifies an event; `None` for key releases, which are always ignored.
pub fn press_kind(key: &KeyEvent) -> Option<Press> {
    match key.kind {
        KeyEventKind::Press => Some(Press::First),
        KeyEventKind::Repeat => Some(Press::Repeat),
        KeyEventKind::Release => None,
    }
}

pub fn is_ctrl(key: &KeyEvent, letter: char) -> bool {
    key.modifiers.contains(KeyModifiers::CONTROL) && shortcut(key.code) == Some(letter)
}

pub const MAX_INPUT_CHARS: usize = 4000;

/// Single-line editor with a character cursor.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextInput {
    chars: Vec<char>,
    cursor: usize,
}

impl TextInput {
    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn is_blank(&self) -> bool {
        self.chars.iter().all(|c| c.is_whitespace())
    }

    pub fn insert(&mut self, c: char) {
        if c.is_control() || self.chars.len() >= MAX_INPUT_CHARS {
            return;
        }
        self.chars.insert(self.cursor, c);
        self.cursor += 1;
    }

    /// Inserts pasted text; newlines and tabs become spaces.
    pub fn insert_str(&mut self, s: &str) {
        for c in s.chars() {
            if self.chars.len() == MAX_INPUT_CHARS {
                break;
            }
            self.insert(if c == '\n' || c == '\r' || c == '\t' {
                ' '
            } else {
                c
            });
        }
    }

    pub fn backspace(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            self.chars.remove(self.cursor);
        }
    }

    pub fn delete(&mut self) {
        if self.cursor < self.chars.len() {
            self.chars.remove(self.cursor);
        }
    }

    pub fn delete_word(&mut self) {
        while self.cursor > 0 && self.chars[self.cursor - 1].is_whitespace() {
            self.backspace();
        }
        while self.cursor > 0 && !self.chars[self.cursor - 1].is_whitespace() {
            self.backspace();
        }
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

    pub fn clear(&mut self) {
        self.chars.clear();
        self.cursor = 0;
    }

    /// The visible slice for a box `width` cells wide, and the cursor column.
    pub fn view(&self, width: usize) -> (String, usize) {
        let width = width.max(1);
        let w = |c: &char| c.width().unwrap_or(0);
        // Scroll so the cursor stays visible, keeping one spare cell for it.
        let mut start = 0;
        let mut used: usize = self.chars[..self.cursor].iter().map(w).sum();
        while used >= width && start < self.cursor {
            used -= w(&self.chars[start]);
            start += 1;
        }
        let mut out = String::new();
        let mut total = 0;
        for c in &self.chars[start..] {
            let cw = w(c);
            if total + cw > width {
                break;
            }
            out.push(*c);
            total += cw;
        }
        (out, used)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin_letters_fold_case() {
        assert_eq!(shortcut(KeyCode::Char('Y')), Some('y'));
        assert_eq!(shortcut(KeyCode::Char('c')), Some('c'));
        assert_eq!(shortcut(KeyCode::Enter), None);
    }

    #[test]
    fn russian_layout_maps_to_physical_keys() {
        // Y, C, J, R, Q pressed while the ru layout is active.
        assert_eq!(shortcut(KeyCode::Char('н')), Some('y'));
        assert_eq!(shortcut(KeyCode::Char('Н')), Some('y'));
        assert_eq!(shortcut(KeyCode::Char('с')), Some('c'));
        assert_eq!(shortcut(KeyCode::Char('С')), Some('c'));
        assert_eq!(shortcut(KeyCode::Char('о')), Some('j'));
        assert_eq!(shortcut(KeyCode::Char('к')), Some('r'));
        assert_eq!(shortcut(KeyCode::Char('й')), Some('q'));
    }

    #[test]
    fn digits_and_symbols_pass_through() {
        assert_eq!(shortcut(KeyCode::Char('2')), Some('2'));
        assert_eq!(shortcut(KeyCode::Char('?')), Some('?'));
        assert_eq!(shortcut(KeyCode::Char(' ')), Some(' '));
    }

    #[test]
    fn releases_are_ignored() {
        let mut k = KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE);
        assert_eq!(press_kind(&k), Some(Press::First));
        k.kind = KeyEventKind::Repeat;
        assert_eq!(press_kind(&k), Some(Press::Repeat));
        k.kind = KeyEventKind::Release;
        assert_eq!(press_kind(&k), None);
    }

    #[test]
    fn editing_operations() {
        let mut t = TextInput::default();
        for c in "helo".chars() {
            t.insert(c);
        }
        t.left();
        t.insert('l');
        assert_eq!(t.text(), "hello");
        t.home();
        t.delete();
        assert_eq!(t.text(), "ello");
        t.end();
        t.backspace();
        assert_eq!(t.text(), "ell");
        t.insert_str(" big\nworld");
        assert_eq!(t.text(), "ell big world");
        t.delete_word();
        assert_eq!(t.text(), "ell big ");
        t.clear();
        assert!(t.is_blank());
    }

    #[test]
    fn cyrillic_text_is_typed_verbatim() {
        let mut t = TextInput::default();
        t.insert_str("Привет, мир");
        assert_eq!(t.text(), "Привет, мир");
    }

    #[test]
    fn control_chars_and_overflow_rejected() {
        let mut t = TextInput::default();
        t.insert('\u{7}');
        assert!(t.text().is_empty());
        t.insert_str(&"x".repeat(MAX_INPUT_CHARS + 10));
        assert_eq!(t.text().chars().count(), MAX_INPUT_CHARS);
    }

    #[test]
    fn view_scrolls_to_keep_cursor_visible() {
        let mut t = TextInput::default();
        t.insert_str("abcdefghij");
        let (visible, col) = t.view(5);
        assert!(visible.ends_with('j') || col < 5);
        assert!(col < 5);
        t.home();
        let (visible, col) = t.view(5);
        assert_eq!(visible, "abcde");
        assert_eq!(col, 0);
    }
}
