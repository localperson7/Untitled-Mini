//! Keys and grid geometry for the Application Hub.

use crossterm::event::KeyCode;

use super::{App, Confirm, Effect, Modal};
use crate::input::{self, Press};

/// Width of one app tile, including its gap.
pub const TILE_W: u16 = 30;
/// Width of the side detail panel on wide terminals.
pub const DETAIL_W: u16 = 46;

pub fn side_detail(width: u16) -> bool {
    width >= 120
}

pub fn grid_width(width: u16) -> u16 {
    if side_detail(width) {
        width.saturating_sub(DETAIL_W)
    } else {
        width
    }
}

pub fn columns(width: u16) -> usize {
    usize::from((grid_width(width) / TILE_W).max(1))
}

impl App {
    pub(super) fn hub_key(&mut self, code: KeyCode, press: Press) -> Effect {
        let cols = columns(self.term_width) as i64;
        let step = match code {
            KeyCode::Left => Some(-1),
            KeyCode::Right => Some(1),
            KeyCode::Up => Some(-cols),
            KeyCode::Down => Some(cols),
            KeyCode::Home => Some(i64::MIN / 2),
            KeyCode::End => Some(i64::MAX / 2),
            _ => match input::shortcut(code) {
                Some('h') => Some(-1),
                Some('l') => Some(1),
                Some('k') => Some(-cols),
                Some('j') => Some(cols),
                _ => None,
            },
        };
        if let Some(step) = step {
            self.move_hub(step);
            return Effect::None;
        }
        if self.hub_count == 0 || press == Press::Repeat {
            return Effect::None;
        }
        if code == KeyCode::Enter {
            self.open_modal(Modal::Confirm(Confirm::Launch(self.hub_sel)));
        } else if input::shortcut(code) == Some('s') {
            self.open_modal(Modal::Confirm(Confirm::Stop(self.hub_sel)));
        }
        Effect::None
    }

    fn move_hub(&mut self, step: i64) {
        if self.hub_count == 0 {
            return;
        }
        let last = self.hub_count as i64 - 1;
        let target = self.hub_sel as i64 + step;
        // Moving down past the last row lands on the last tile instead of nowhere.
        self.hub_sel = target.clamp(0, last) as usize;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_columns_scale_with_width() {
        assert_eq!(columns(80), 2);
        assert_eq!(columns(119), 3);
        assert_eq!(columns(120), 2);
        assert_eq!(columns(200), 5);
        assert_eq!(columns(10), 1);
    }
}
