//! UI state and keyboard routing. Pure: side effects are returned as
//! [`Effect`] values and carried out by the main loop.
//!
//! Routing order for every key press:
//! 1. key releases are dropped; `Ctrl+C` always quits;
//! 2. an open modal gets the key exclusively;
//! 3. while the chat input has focus, the key is text (only Esc/Tab/Enter,
//!    editing and scroll keys are special) — no global shortcut can fire;
//! 4. the hidden battle screen has its own keys;
//! 5. otherwise global navigation, then the current screen's keys.
//!
//! Letter shortcuts go through [`input::shortcut`], so they work with the
//! Russian layout active and regardless of Shift/Caps Lock.

mod battle_keys;
mod chat_keys;
pub mod hub_keys;
#[cfg(test)]
mod tests;

use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent};

use crate::battle::{self, Battle};
use crate::chat::{ChatSession, Request};
use crate::easter_egg::{SecretDetector, SecretKey};
use crate::input::{self, Press, TextInput};
use crate::ollama::{Report, Status};

const TOAST_TTL: Duration = Duration::from_secs(6);
/// Confirmation dialogs ignore keys for this long after opening, so a held
/// Enter (terminal auto-repeat) cannot open *and* confirm in one motion.
pub const CONFIRM_GUARD: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Dashboard,
    Chat,
    Hub,
    Battle,
}

impl Screen {
    /// Screens shown in the tab bar. The battle stays hidden.
    pub const TABS: [Screen; 3] = [Screen::Dashboard, Screen::Chat, Screen::Hub];

    pub fn title(self) -> &'static str {
        match self {
            Screen::Dashboard => "Dashboard",
            Screen::Chat => "AI Chat",
            Screen::Hub => "Apps",
            Screen::Battle => "Classified",
        }
    }

    fn tab_index(self) -> Option<usize> {
        Self::TABS.iter().position(|s| *s == self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    Launch(usize),
    Stop(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modal {
    Help,
    Confirm(Confirm),
}

#[derive(Debug)]
pub enum Effect {
    None,
    Quit,
    Launch(usize),
    Stop(usize),
    RefreshOllama,
    SendChat(Request),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub at: Instant,
}

pub struct App {
    pub screen: Screen,
    pub modal: Option<Modal>,
    modal_opened: Instant,
    pub confirm_guard: Duration,
    pub paused: bool,
    pub ollama: Status,
    pub ollama_report: Option<Report>,
    /// Cursor in the model list.
    pub model_sel: usize,
    /// Model used for new chat messages.
    pub chat_model: Option<String>,
    pub chat: ChatSession,
    pub input: TextInput,
    /// Chat input has keyboard focus.
    pub typing: bool,
    /// Transcript lines scrolled up from the newest line.
    pub chat_scroll: usize,
    pub hub_sel: usize,
    pub hub_count: usize,
    /// Last known terminal width (for grid navigation).
    pub term_width: u16,
    pub toast: Option<Toast>,
    pub battle: Battle,
    return_to: Screen,
    secret: SecretDetector,
}

impl App {
    pub fn new(hub_count: usize) -> Self {
        Self {
            screen: Screen::Dashboard,
            modal: None,
            modal_opened: Instant::now(),
            confirm_guard: CONFIRM_GUARD,
            paused: false,
            ollama: Status::Checking,
            ollama_report: None,
            model_sel: 0,
            chat_model: None,
            chat: ChatSession::default(),
            input: TextInput::default(),
            typing: false,
            chat_scroll: 0,
            hub_sel: 0,
            hub_count,
            term_width: 120,
            toast: None,
            battle: Battle::new(battle::time_seed()),
            return_to: Screen::Dashboard,
            secret: SecretDetector::default(),
        }
    }

    pub fn notify(&mut self, kind: ToastKind, text: impl Into<String>) {
        self.toast = Some(Toast {
            text: text.into(),
            kind,
            at: Instant::now(),
        });
    }

    /// Advances animations. `dt` is the real time since the previous frame.
    pub fn update(&mut self, dt: Duration) {
        if self.screen == Screen::Battle {
            self.battle.update(dt.as_secs_f32());
        }
        if self
            .toast
            .as_ref()
            .is_some_and(|t| t.at.elapsed() > TOAST_TTL)
        {
            self.toast = None;
        }
    }

    /// How long the main loop may sleep before the next frame.
    pub fn frame_interval(&self) -> Duration {
        let animating =
            (self.screen == Screen::Battle && !self.battle.paused) || self.chat.is_generating();
        if animating {
            Duration::from_millis(33)
        } else {
            Duration::from_millis(250)
        }
    }

    pub fn set_ollama(&mut self, report: Report) {
        self.ollama = report.status.clone();
        self.ollama_report = Some(report);
        if !self.ollama_online() {
            return;
        }
        let names = self.model_names();
        if self.model_sel >= names.len() {
            self.model_sel = names.len().saturating_sub(1);
        }
        let still_installed = self.chat_model.as_ref().is_some_and(|m| names.contains(m));
        if !still_installed {
            // Prefer a model already loaded in memory: it answers instantly.
            let loaded = match &self.ollama {
                Status::Online { loaded, .. } => loaded.first().map(|l| l.name.clone()),
                _ => None,
            };
            self.chat_model = loaded
                .filter(|l| names.contains(l))
                .or_else(|| names.first().cloned());
            if let Some(m) = &self.chat_model {
                self.model_sel = names.iter().position(|n| n == m).unwrap_or(0);
            }
        }
    }

    pub fn model_names(&self) -> Vec<String> {
        match &self.ollama {
            Status::Online { models, .. } => models.iter().map(|m| m.name.clone()).collect(),
            _ => Vec::new(),
        }
    }

    pub fn ollama_online(&self) -> bool {
        matches!(self.ollama, Status::Online { .. })
    }

    /// Bracketed paste: only ever lands in the chat input.
    pub fn handle_paste(&mut self, text: &str) {
        if self.screen == Screen::Chat && self.typing && self.modal.is_none() {
            self.input.insert_str(text);
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> Effect {
        let Some(press) = input::press_kind(&key) else {
            return Effect::None;
        };
        if input::is_ctrl(&key, 'c') {
            return Effect::Quit;
        }
        if let Some(modal) = self.modal {
            return self.modal_key(modal, key.code, press);
        }
        if self.screen == Screen::Chat && self.typing {
            return self.chat_input_key(key);
        }
        if self.screen == Screen::Battle {
            return self.battle_key(key.code, press);
        }
        if let Some(secret) = secret_key(key.code)
            && self.secret.feed(secret)
        {
            self.enter_battle();
            return Effect::None;
        }
        if let Some(effect) = self.global_key(key.code) {
            return effect;
        }
        match self.screen {
            Screen::Dashboard => self.dashboard_key(key.code),
            Screen::Chat => self.chat_nav_key(key),
            Screen::Hub => self.hub_key(key.code, press),
            Screen::Battle => Effect::None,
        }
    }

    fn open_modal(&mut self, modal: Modal) {
        self.modal = Some(modal);
        self.modal_opened = Instant::now();
    }

    fn modal_key(&mut self, modal: Modal, code: KeyCode, press: Press) -> Effect {
        match modal {
            Modal::Help => {
                if press == Press::First {
                    self.modal = None;
                }
                Effect::None
            }
            Modal::Confirm(action) => {
                // On terminals without repeat reporting, guard the same
                // Enter key that opened the launch dialog.
                if press == Press::Repeat
                    || (matches!(action, Confirm::Launch(_))
                        && code == KeyCode::Enter
                        && self.modal_opened.elapsed() < self.confirm_guard)
                {
                    return Effect::None;
                }
                let yes = code == KeyCode::Enter || input::shortcut(code) == Some('y');
                let no = code == KeyCode::Esc || matches!(input::shortcut(code), Some('c' | 'n'));
                if yes {
                    self.modal = None;
                    match action {
                        Confirm::Launch(i) => Effect::Launch(i),
                        Confirm::Stop(i) => Effect::Stop(i),
                    }
                } else if no {
                    self.modal = None;
                    self.notify(
                        ToastKind::Info,
                        "Cancelled — nothing was started or stopped.",
                    );
                    Effect::None
                } else {
                    Effect::None
                }
            }
        }
    }

    /// Keys that mean the same thing on every non-typing screen.
    fn global_key(&mut self, code: KeyCode) -> Option<Effect> {
        match code {
            KeyCode::Tab => self.cycle_tab(1),
            KeyCode::BackTab => self.cycle_tab(-1),
            KeyCode::F(1) => self.open_modal(Modal::Help),
            _ => match input::shortcut(code)? {
                'q' => return Some(Effect::Quit),
                '?' => self.open_modal(Modal::Help),
                '1' => self.go(Screen::Dashboard),
                '2' => self.go(Screen::Chat),
                '3' => self.go(Screen::Hub),
                _ => return None,
            },
        }
        Some(Effect::None)
    }

    fn dashboard_key(&mut self, code: KeyCode) -> Effect {
        match input::shortcut(code) {
            Some('p' | ' ') => {
                self.paused = !self.paused;
                let what = if self.paused { "paused" } else { "resumed" };
                self.notify(ToastKind::Info, format!("Live metrics {what}."));
                Effect::None
            }
            Some('r') => self.refresh_ollama(),
            _ => Effect::None,
        }
    }

    fn refresh_ollama(&mut self) -> Effect {
        self.notify(ToastKind::Info, "Checking Ollama…");
        Effect::RefreshOllama
    }

    pub fn go(&mut self, screen: Screen) {
        if self.screen == Screen::Battle && screen != Screen::Battle {
            self.battle.paused = true;
        }
        self.screen = screen;
        self.typing = false;
    }

    fn cycle_tab(&mut self, step: i32) {
        let len = Screen::TABS.len() as i32;
        let current = self.screen.tab_index().unwrap_or(0) as i32;
        let next = (current + step).rem_euclid(len);
        self.go(Screen::TABS[next as usize]);
    }

    fn enter_battle(&mut self) {
        self.return_to = self.screen;
        self.screen = Screen::Battle;
        self.typing = false;
        self.battle.restart(battle::time_seed());
        self.notify(
            ToastKind::Success,
            "Access granted. JARVIS: \"Sir, we have a… crustacean situation.\"",
        );
    }

    fn leave_battle(&mut self) {
        self.battle.paused = true;
        self.screen = self.return_to;
    }
}

fn secret_key(code: KeyCode) -> Option<SecretKey> {
    match code {
        KeyCode::Up => Some(SecretKey::Up),
        KeyCode::Down => Some(SecretKey::Down),
        KeyCode::Left => Some(SecretKey::Left),
        KeyCode::Right => Some(SecretKey::Right),
        _ => input::shortcut(code).map(SecretKey::Char),
    }
}
