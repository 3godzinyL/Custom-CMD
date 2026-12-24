//! Jednowierszowe pole tekstowe.
use crate::tty::{Code, Key};

#[derive(Default, Clone)]
pub struct Edit { pub text: String, at: usize }

impl Edit {
    pub fn new(text: &str) -> Self {
        Self { text: text.into(), at: text.len() }
    }
    pub fn set(&mut self, text: &str) {
        *self = Self::new(text);
    }
    pub fn before(&self) -> &str {
        &self.text[..self.at]
    }
    fn prev(&self) -> usize {
        self.text[..self.at].char_indices().next_back().map_or(0, |(i, _)| i)
    }
    /// Zwraca `true`, gdy treść się zmieniła.
    pub fn insert(&mut self, s: &str) -> bool {
        let clean: String = s.chars().filter(|c| !c.is_control()).collect();
        self.text.insert_str(self.at, &clean);
        self.at += clean.len();
        !clean.is_empty()
    }
    /// `None`: klawisz nie dotyczy pola. `Some(zmiana)`: obsłużony.
    pub fn key(&mut self, k: Key) -> Option<bool> {
        if let Some(c) = k.typed() {
            return Some(self.insert(c.encode_utf8(&mut [0; 4])));
        }
        match k.code {
            Code::Back if self.at > 0 => {
                let mut from = self.prev();
                if k.ctrl {
                    let head = self.text[..self.at].trim_end_matches([' ', '\\', '/']);
                    from = head.rfind([' ', '\\', '/']).map_or(0, |i| i + 1);
                }
                self.text.replace_range(from..self.at, "");
                self.at = from;
                Some(true)
            }
            Code::Del if self.at < self.text.len() => {
                self.text.remove(self.at);
                Some(true)
            }
            Code::Back | Code::Del => Some(false),
            Code::Left => { self.at = self.prev(); Some(false) }
            Code::Right => {
                self.at += self.text[self.at..].chars().next().map_or(0, char::len_utf8);
                Some(false)
            }
            Code::Home => { self.at = 0; Some(false) }
            Code::End => { self.at = self.text.len(); Some(false) }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_respects_polish_letters_and_words() {
        let mut e = Edit::new("/cd C:\\źdźbło");
        let k = |c| Key::plain(c);
        e.key(k(Code::Back));
        assert_eq!(e.text, "/cd C:\\źdźbł");
        e.key(Key { ctrl: true, ..k(Code::Back) });
        assert_eq!(e.text, "/cd C:\\");
        e.key(k(Code::Left));
        e.key(k(Code::Char('ą')));
        assert_eq!((e.text.as_str(), e.before()), ("/cd C:ą\\", "/cd C:ą"));
        assert_eq!(e.key(k(Code::Up)), None);
    }
}
