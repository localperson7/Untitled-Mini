//! Keys on the hidden battle screen.

use crossterm::event::KeyCode;

use super::{App, Effect, Modal, Screen, ToastKind};
use crate::battle::{self, Phase, Side};
use crate::input::{self, Press};

impl App {
    pub(super) fn battle_key(&mut self, code: KeyCode, press: Press) -> Effect {
        match code {
            KeyCode::Esc | KeyCode::Backspace => {
                self.leave_battle();
                return Effect::None;
            }
            KeyCode::Left => {
                self.back(Side::Jarvis);
                return Effect::None;
            }
            KeyCode::Right => {
                self.back(Side::Crab);
                return Effect::None;
            }
            KeyCode::Enter if matches!(self.battle.phase, Phase::Victory(_)) => {
                self.restart_battle();
                return Effect::None;
            }
            KeyCode::Tab | KeyCode::BackTab => {
                self.leave_battle();
                return Effect::None;
            }
            KeyCode::F(1) => {
                self.open_modal(Modal::Help);
                return Effect::None;
            }
            _ => {}
        }
        match input::shortcut(code) {
            // A held Space must not flicker pause on and off.
            Some(' ') if press == Press::First => {
                let paused = self.battle.toggle_pause();
                let msg = if paused {
                    "⏸ Battle paused — Space to resume."
                } else {
                    "▶ Battle resumed."
                };
                self.notify(ToastKind::Info, msg);
            }
            Some('r') if press == Press::First => self.restart_battle(),
            Some('j') => self.back(Side::Jarvis),
            Some('c') => self.back(Side::Crab),
            Some('q') => return Effect::Quit,
            Some('?') => self.open_modal(Modal::Help),
            Some('1') => self.go(Screen::Dashboard),
            Some('2') => self.go(Screen::Chat),
            Some('3') => self.go(Screen::Hub),
            _ => {}
        }
        Effect::None
    }

    fn back(&mut self, side: Side) {
        self.battle.set_support(side);
        let msg = match side {
            Side::Jarvis => "★ You back JARVIS. The crowd chants J-A-R-V-I-S! (cheering only)",
            Side::Crab => "♥ You back OPENCLAW. The crowd goes CLACK CLACK! (cheering only)",
        };
        self.notify(ToastKind::Success, msg);
    }

    fn restart_battle(&mut self) {
        self.battle.restart(battle::time_seed());
        self.notify(ToastKind::Info, "↻ New battle. Fighters, to your corners!");
    }
}
