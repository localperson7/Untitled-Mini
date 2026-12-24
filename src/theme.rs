//! Untitled Mini palette: ink and fog only. Brightness carries the meaning, the more urgent the lighter.

use ratatui::style::{Color, Modifier, Style};

pub const BG: Color = Color::Rgb(11, 12, 14);
pub const PANEL: Color = Color::Rgb(20, 22, 26);
pub const BORDER: Color = Color::Rgb(58, 63, 69);
pub const BORDER_FOCUS: Color = Color::Rgb(233, 236, 238);
pub const TEXT: Color = Color::Rgb(233, 236, 238);
pub const DIM: Color = Color::Rgb(169, 176, 181);
pub const FAINT: Color = Color::Rgb(107, 114, 120);
/// Fog — values, bars, highlights.
pub const ACCENT: Color = Color::Rgb(169, 176, 181);
/// White ink — titles, selection, focus.
pub const INK: Color = Color::Rgb(245, 247, 248);
pub const AMBER: Color = Color::Rgb(216, 219, 221);
pub const OK: Color = Color::Rgb(169, 176, 181);
pub const CRIT: Color = Color::Rgb(255, 255, 255);
pub const JARVIS: Color = Color::Rgb(216, 219, 221);
pub const JARVIS_GLOW: Color = Color::Rgb(255, 255, 255);
pub const CRAB: Color = Color::Rgb(169, 176, 181);
pub const CRAB_GLOW: Color = Color::Rgb(245, 247, 248);

pub fn base() -> Style {
    Style::new().fg(TEXT).bg(BG)
}

pub fn panel() -> Style {
    Style::new().fg(TEXT).bg(PANEL)
}

pub fn dim() -> Style {
    Style::new().fg(DIM)
}

pub fn faint() -> Style {
    Style::new().fg(FAINT)
}

pub fn title() -> Style {
    Style::new().fg(INK).add_modifier(Modifier::BOLD)
}

pub fn value() -> Style {
    Style::new().fg(TEXT).add_modifier(Modifier::BOLD)
}

pub fn key() -> Style {
    Style::new().fg(BG).bg(INK).add_modifier(Modifier::BOLD)
}

pub fn selected() -> Style {
    Style::new().fg(BG).bg(INK).add_modifier(Modifier::BOLD)
}

/// Colour for a load-style percentage: calm, busy, hot.
pub fn load_color(pct: f64) -> Color {
    if pct >= 85.0 {
        CRIT
    } else if pct >= 60.0 {
        AMBER
    } else {
        ACCENT
    }
}

/// Colour for a temperature in °C.
pub fn temp_color(celsius: f32) -> Color {
    if celsius >= 85.0 {
        CRIT
    } else if celsius >= 70.0 {
        AMBER
    } else {
        OK
    }
}

/// Colour for remaining health, 0–100.
pub fn hp_color(hp: i32) -> Color {
    if hp > 60 {
        OK
    } else if hp > 30 {
        AMBER
    } else {
        CRIT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_colours_escalate() {
        assert_eq!(load_color(10.0), ACCENT);
        assert_eq!(load_color(60.0), AMBER);
        assert_eq!(load_color(99.0), CRIT);
    }

    #[test]
    fn temp_colours_escalate() {
        assert_eq!(temp_color(40.0), OK);
        assert_eq!(temp_color(75.0), AMBER);
        assert_eq!(temp_color(90.0), CRIT);
    }

    #[test]
    fn hp_colours_escalate() {
        assert_eq!(hp_color(100), OK);
        assert_eq!(hp_color(50), AMBER);
        assert_eq!(hp_color(10), CRIT);
    }
}
