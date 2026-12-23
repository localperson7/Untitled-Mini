//! Keys on the AI Chat screen: navigation mode and text-input mode.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{App, Effect, ToastKind};
use crate::chat::MAX_PROMPT_BYTES;
use crate::input;

const PAGE: usize = 10;

impl App {
    /// Navigation mode: pick a model, scroll, start typing.
    pub(super) fn chat_nav_key(&mut self, key: KeyEvent) -> Effect {
        match key.code {
            KeyCode::Up => self.move_model(-1),
            KeyCode::Down => self.move_model(1),
            KeyCode::Enter => {
                if let Some(name) = self.model_names().get(self.model_sel).cloned() {
                    if self.chat_model.as_deref() != Some(&name) {
                        self.notify(ToastKind::Success, format!("Chatting with {name}."));
                    }
                    self.chat_model = Some(name);
                }
                self.typing = true;
            }
            KeyCode::PageUp => self.chat_scroll += PAGE,
            KeyCode::PageDown => self.chat_scroll = self.chat_scroll.saturating_sub(PAGE),
            KeyCode::End => self.chat_scroll = 0,
            KeyCode::Esc => self.stop_generation(),
            _ => match input::shortcut(key.code) {
                Some('k') => self.move_model(-1),
                Some('j') => self.move_model(1),
                Some('/') => self.typing = true,
                Some('s') => self.stop_generation(),
                Some('r') => return self.refresh_ollama(),
                Some('n') => self.new_conversation(),
                _ => {}
            },
        }
        Effect::None
    }

    /// Text-input mode: everything printable is text. No shortcut can fire.
    pub(super) fn chat_input_key(&mut self, key: KeyEvent) -> Effect {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Esc => {
                if self.chat.is_generating() {
                    self.stop_generation();
                } else {
                    self.typing = false;
                }
            }
            KeyCode::Tab | KeyCode::BackTab => self.typing = false,
            KeyCode::Enter => return self.submit(),
            KeyCode::Backspace if ctrl || alt => self.input.delete_word(),
            KeyCode::Backspace => self.input.backspace(),
            KeyCode::Delete => self.input.delete(),
            KeyCode::Left => self.input.left(),
            KeyCode::Right => self.input.right(),
            KeyCode::Home => self.input.home(),
            KeyCode::End => self.input.end(),
            KeyCode::Up => self.chat_scroll += 1,
            KeyCode::Down => self.chat_scroll = self.chat_scroll.saturating_sub(1),
            KeyCode::PageUp => self.chat_scroll += PAGE,
            KeyCode::PageDown => self.chat_scroll = self.chat_scroll.saturating_sub(PAGE),
            KeyCode::Char(_) if ctrl => match input::shortcut(key.code) {
                Some('u') => self.input.clear(),
                Some('w') => self.input.delete_word(),
                Some('a') => self.input.home(),
                Some('e') => self.input.end(),
                Some('l') => self.new_conversation(),
                _ => {}
            },
            KeyCode::Char(_) if alt => {}
            KeyCode::Char(c) => self.input.insert(c),
            _ => {}
        }
        Effect::None
    }

    fn submit(&mut self) -> Effect {
        if self.chat.is_generating() {
            self.notify(
                ToastKind::Info,
                "Still answering — press Esc to stop it first.",
            );
            return Effect::None;
        }
        if self.input.is_blank() {
            return Effect::None;
        }
        if !self.ollama_online() {
            self.notify(
                ToastKind::Error,
                "Ollama is offline. Start it (ollama serve), then press Esc and r.",
            );
            return Effect::None;
        }
        let Some(model) = self.chat_model.clone() else {
            self.notify(
                ToastKind::Error,
                "No local model installed — nothing to chat with.",
            );
            return Effect::None;
        };
        let draft = self.input.text();
        let prompt = draft.trim();
        if prompt.len() > MAX_PROMPT_BYTES {
            self.notify(
                ToastKind::Error,
                format!(
                    "Message is {} bytes. Shorten it to {MAX_PROMPT_BYTES} bytes.",
                    prompt.len()
                ),
            );
            return Effect::None;
        }
        let Some(request) = self.chat.begin(&model, prompt) else {
            return Effect::None;
        };
        self.input.clear();
        self.chat_scroll = 0;
        Effect::SendChat(request)
    }

    fn stop_generation(&mut self) {
        if self.chat.stop() {
            self.notify(ToastKind::Info, "■ Generation stopped.");
        }
    }

    fn new_conversation(&mut self) {
        self.chat.clear();
        self.chat_scroll = 0;
        self.notify(ToastKind::Info, "New conversation — context cleared.");
    }

    fn move_model(&mut self, step: i32) {
        let len = self.model_names().len();
        if len == 0 {
            self.model_sel = 0;
            return;
        }
        let target = self.model_sel as i64 + i64::from(step);
        self.model_sel = target.clamp(0, len as i64 - 1) as usize;
    }
}
