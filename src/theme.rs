//! NEXUS dark palette: deep indigo base, violet and electric-blue accents.

use ratatui::style::{Color, Modifier, Style};

pub const BG: Color = Color::Rgb(8, 8, 17);
pub const PANEL: Color = Color::Rgb(13, 13, 26);
pub const BORDER: Color = Color::Rgb(46, 42, 78);
pub const BORDER_FOCUS: Color = Color::Rgb(150, 110, 255);
pub const TEXT: Color = Color::Rgb(214, 216, 236);
pub const DIM: Color = Color::Rgb(112, 112, 150);
pub const FAINT: Color = Color::Rgb(62, 60, 96);
/// Electric blue — values, bars, highlights.
pub const ACCENT: Color = Color::Rgb(72, 170, 255);
/// NEXUS violet — titles, selection, focus.
pub const VIOLET: Color = Color::Rgb(160, 118, 255);
pub const AMBER: Color = Color::Rgb(255, 186, 72);
pub const OK: Color = Color::Rgb(90, 232, 160);
pub const CRIT: Color = Color::Rgb(255, 86, 112);
pub const JARVIS: Color = Color::Rgb(90, 200, 255);
pub const JARVIS_GLOW: Color = Color::Rgb(190, 240, 255);
pub const CRAB: Color = Color::Rgb(255, 104, 72);
pub const CRAB_GLOW: Color = Color::Rgb(255, 190, 150);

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
    Style::new().fg(VIOLET).add_modifier(Modifier::BOLD)
}

pub fn value() -> Style {
    Style::new().fg(TEXT).add_modifier(Modifier::BOLD)
}

pub fn key() -> Style {
    Style::new().fg(BG).bg(VIOLET).add_modifier(Modifier::BOLD)
}

pub fn selected() -> Style {
    Style::new().fg(BG).bg(VIOLET).add_modifier(Modifier::BOLD)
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
