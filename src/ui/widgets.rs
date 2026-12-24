//! Reusable building blocks for the Untitled Mini look.

use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Padding};

use crate::format;
use crate::theme;

/// Rounded card with a violet `◆ TITLE` header.
pub fn panel(title: &str) -> Block<'static> {
    card(title, false)
}

/// Card whose border lights up when it has focus or is selected.
pub fn card(title: &str, focused: bool) -> Block<'static> {
    let (border, border_type) = if focused {
        (theme::BORDER_FOCUS, BorderType::Thick)
    } else {
        (theme::BORDER, BorderType::Rounded)
    };
    Block::new()
        .borders(Borders::ALL)
        .border_type(border_type)
        .border_style(Style::new().fg(border))
        .style(theme::panel())
        .padding(Padding::horizontal(1))
        .title(Line::from(vec![
            Span::styled(" ◆ ", Style::new().fg(theme::ACCENT)),
            Span::styled(title.to_uppercase(), theme::title()),
            Span::raw(" "),
        ]))
}

/// App tile: like a card, but the title is used verbatim (it carries its own icon).
pub fn tile(title: &str, selected: bool) -> Block<'static> {
    let (border, border_type, title_style) = if selected {
        (theme::BORDER_FOCUS, BorderType::Thick, theme::selected())
    } else {
        (theme::BORDER, BorderType::Rounded, theme::title())
    };
    Block::new()
        .borders(Borders::ALL)
        .border_type(border_type)
        .border_style(Style::new().fg(border))
        .style(theme::panel())
        .padding(Padding::horizontal(1))
        .title(Span::styled(format!(" {title} "), title_style))
}

/// `LABEL ████████░░░░  42%  detail` sized to exactly `width` cells.
pub fn meter(label: &str, pct: f64, detail: &str, width: u16, color: Color) -> Line<'static> {
    const LABEL_W: usize = 6;
    let pct_text = format!(" {:>4}", format!("{:.0}%", pct.clamp(0.0, 999.0)));
    let detail_text = if detail.is_empty() {
        String::new()
    } else {
        format!("  {detail}")
    };
    let fixed = LABEL_W + pct_text.chars().count() + detail_text.chars().count();
    let bar_w = (width as usize).saturating_sub(fixed).max(3);
    let (on, off) = format::bar(pct, bar_w);
    Line::from(vec![
        Span::styled(format!("{label:<LABEL_W$}"), theme::dim()),
        Span::styled(on, Style::new().fg(color)),
        Span::styled(off, theme::faint()),
        Span::styled(pct_text, Style::new().fg(color).bold()),
        Span::styled(detail_text, Style::new().fg(theme::TEXT)),
    ])
}

/// One block character per value, e.g. per-core load: `▁▃█▅`.
pub fn level_char(v: f64) -> char {
    const LEVELS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    LEVELS[((v.clamp(0.0, 100.0) / 100.0) * 7.0).round() as usize]
}

pub fn key_hint(key: &str, label: &str) -> Vec<Span<'static>> {
    vec![
        Span::styled(format!(" {key} "), theme::key()),
        Span::styled(format!(" {label}  "), theme::dim()),
    ]
}

pub fn label_value(label: &str, value: impl Into<String>) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("{label:<9}"), theme::dim()),
        Span::styled(value.into(), Style::new().fg(theme::TEXT)),
    ])
}

/// `"N/A"` for missing telemetry — never a made-up number.
pub fn or_na<T>(v: Option<T>, f: impl FnOnce(T) -> String) -> String {
    v.map_or_else(|| "N/A".to_string(), f)
}

/// A rectangle of at most `w`×`h` centred in `area`.
pub fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let [row] = Layout::vertical([Constraint::Length(h.min(area.height))])
        .flex(Flex::Center)
        .areas(area);
    let [cell] = Layout::horizontal([Constraint::Length(w.min(area.width))])
        .flex(Flex::Center)
        .areas(row);
    cell
}

#[cfg(test)]
mod tests {
    use super::*;

    fn width(line: &Line) -> usize {
        line.spans.iter().map(|s| s.content.chars().count()).sum()
    }

    #[test]
    fn meter_fits_requested_width() {
        for w in [30, 50, 80] {
            let line = meter("CPU", 42.0, "4.8 GHz", w, theme::ACCENT);
            assert_eq!(width(&line), w as usize);
        }
    }

    #[test]
    fn level_chars_map_extremes() {
        assert_eq!(level_char(0.0), '▁');
        assert_eq!(level_char(100.0), '█');
        assert_eq!(level_char(250.0), '█');
    }

    #[test]
    fn na_for_missing_values() {
        assert_eq!(or_na(None::<f32>, |t| format!("{t}°C")), "N/A");
        assert_eq!(or_na(Some(52.0), |t| format!("{t:.0}°C")), "52°C");
    }

    #[test]
    fn centered_rect_is_inside_area() {
        let area = Rect::new(0, 0, 100, 40);
        let r = centered(area, 60, 10);
        assert_eq!((r.width, r.height), (60, 10));
        assert_eq!((r.x, r.y), (20, 15));
        let clipped = centered(Rect::new(0, 0, 20, 5), 60, 10);
        assert_eq!((clipped.width, clipped.height), (20, 5));
    }
}
