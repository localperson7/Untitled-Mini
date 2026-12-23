//! Application Hub: a keyboard-navigable grid of app tiles plus details.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::View;
use super::widgets::{label_value, panel, tile};
use super::wrap::wrap;
use crate::app::hub_keys::{self, TILE_W};
use crate::format;
use crate::launcher::{Availability, LaunchManager, ProcState};
use crate::theme;

const TILE_H: u16 = 6;

/// Short status tag and colour for app `i`. Only states we can know reliably.
pub fn badge(launches: &LaunchManager, i: usize) -> (String, Color) {
    if launches.handed_off(i) {
        return ("↗ LAUNCHED".into(), theme::ACCENT);
    }
    match launches.state(i) {
        ProcState::Running { since, .. } => (
            format!("● RUNNING {}", format::uptime(since.elapsed().as_secs())),
            theme::OK,
        ),
        ProcState::Exited { code: Some(0), .. } => ("○ EXITED".into(), theme::DIM),
        ProcState::Exited { code: Some(c), .. } => (format!("○ EXITED ({c})"), theme::AMBER),
        ProcState::Exited { code: None, .. } => ("○ STOPPED".into(), theme::DIM),
        ProcState::Failed(_) => ("✕ FAILED".into(), theme::CRIT),
        ProcState::Reused => ("↗ OPENED".into(), theme::ACCENT),
        ProcState::Idle => match launches.specs()[i].availability() {
            Availability::Ready => ("◆ READY".into(), theme::VIOLET),
            Availability::Missing(_) => ("✕ UNAVAILABLE".into(), theme::CRIT),
        },
    }
}

pub fn render(f: &mut Frame, area: Rect, v: &View) {
    let (grid_area, detail_area) = if hub_keys::side_detail(area.width) {
        let [g, d] =
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(hub_keys::DETAIL_W)])
                .areas(area);
        (g, d)
    } else {
        let [g, d] = Layout::vertical([Constraint::Fill(1), Constraint::Length(9)]).areas(area);
        (g, d)
    };
    render_grid(f, grid_area, v);
    render_detail(f, detail_area, v);
}

fn render_grid(f: &mut Frame, area: Rect, v: &View) {
    let specs = v.launches.specs();
    let block = panel(&format!("Applications · {}", specs.len()));
    let inner = block.inner(area);
    f.render_widget(block, area);
    if specs.is_empty() {
        f.render_widget(
            Paragraph::new("No applications configured.").style(theme::dim()),
            inner,
        );
        return;
    }
    let cols = hub_keys::columns(v.app.term_width).max(1);
    let tile_w = (inner.width / cols as u16).clamp(16, TILE_W + 12);
    // Shrink tiles by one line when that fits a second row on short terminals.
    let tile_h = if inner.height < 2 * TILE_H && inner.height >= 2 * (TILE_H - 1) {
        TILE_H - 1
    } else {
        TILE_H
    };
    let desc_rows = usize::from(tile_h.saturating_sub(4)).max(1);
    let visible_rows = (inner.height / tile_h).max(1) as usize;
    let sel_row = v.app.hub_sel / cols;
    let first_row = sel_row.saturating_sub(visible_rows - 1);

    for (i, spec) in specs.iter().enumerate() {
        let row = i / cols;
        if row < first_row || row >= first_row + visible_rows {
            continue;
        }
        let x = inner.x + (i % cols) as u16 * tile_w;
        let y = inner.y + (row - first_row) as u16 * tile_h;
        let rect = Rect::new(x, y, tile_w.saturating_sub(1), tile_h).intersection(inner);
        let selected = i == v.app.hub_sel;
        let block = tile(&format!("{} {}", spec.icon, spec.name), selected);
        let tile_inner = block.inner(rect);
        f.render_widget(block, rect);
        let (tag, color) = badge(v.launches, i);
        let w = tile_inner.width as usize;
        let mut lines = vec![Line::styled(
            format::truncate(&tag, w),
            Style::new().fg(color).bold(),
        )];
        let desc = wrap(&spec.description, w);
        for (n, l) in desc.iter().take(desc_rows).enumerate() {
            let text = if n + 1 == desc_rows && desc.len() > desc_rows {
                format::truncate(&format!("{l}…"), w)
            } else {
                l.clone()
            };
            lines.push(Line::styled(text, theme::dim()));
        }
        while lines.len() < 1 + desc_rows {
            lines.push(Line::raw(""));
        }
        let program = spec
            .program
            .file_name()
            .map_or_else(|| "—".into(), |n| n.to_string_lossy().into_owned());
        lines.push(Line::styled(
            format::truncate(&format!("{} · {program}", spec.category), w),
            theme::faint(),
        ));
        f.render_widget(Paragraph::new(lines), tile_inner);
    }
    let total_rows = specs.len().div_ceil(cols);
    if total_rows > visible_rows {
        let note = format!(
            " rows {}-{} of {} · ↑↓ scroll ",
            first_row + 1,
            (first_row + visible_rows).min(total_rows),
            total_rows
        );
        f.buffer_mut().set_string(
            area.right().saturating_sub(note.chars().count() as u16 + 1),
            area.bottom().saturating_sub(1),
            note,
            theme::dim(),
        );
    }
}

/// Last few lines of a launched app's own log file (read-only).
fn log_tail(path: &std::path::Path, n: usize) -> Vec<String> {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(8 * 1024);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    if file.read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<String> = text
        .lines()
        .map(|l| l.chars().filter(|c| !c.is_control()).collect::<String>())
        .filter(|l| !l.trim().is_empty())
        .collect();
    lines[lines.len().saturating_sub(n)..].to_vec()
}

fn render_detail(f: &mut Frame, area: Rect, v: &View) {
    let block = panel("Details");
    let inner = block.inner(area);
    f.render_widget(block, area);
    let Some(spec) = v.launches.specs().get(v.app.hub_sel) else {
        return;
    };
    let i = v.app.hub_sel;
    let w = inner.width as usize;
    let (tag, color) = badge(v.launches, i);
    let mut lines = vec![
        Line::from(vec![
            Span::styled(format!("{} {}", spec.icon, spec.name), theme::title()),
            Span::raw("  "),
            Span::styled(tag, Style::new().fg(color).bold()),
        ]),
        Line::styled(spec.description.clone(), theme::dim()),
    ];
    let mut field = |label: &str, value: String| {
        lines.push(label_value(
            label,
            format::truncate(&value, w.saturating_sub(9)),
        ));
    };
    field("command", spec.command_line());
    if let Some(cwd) = &spec.cwd {
        field("folder", cwd.display().to_string());
    }
    if let Some(url) = &spec.url {
        field("opens", url.clone());
    }
    if let Availability::Missing(why) = spec.availability() {
        lines.push(Line::styled(
            format!("Unavailable: {why}"),
            Style::new().fg(theme::CRIT),
        ));
        lines.push(Line::styled(
            format!("Fix it in {}", v.config_path),
            theme::faint(),
        ));
    }
    match v.launches.state(i) {
        ProcState::Running { pid, .. } => lines.push(Line::styled(
            format!("Started here as pid {pid}. S stops it (asks first)."),
            Style::new().fg(theme::OK),
        )),
        ProcState::Failed(why) => {
            lines.push(Line::styled(why.clone(), Style::new().fg(theme::CRIT)));
        }
        ProcState::Reused => lines.push(Line::styled(
            "Server was already up — opened it in the browser.",
            Style::new().fg(theme::ACCENT),
        )),
        _ if v.launches.handed_off(i) => lines.push(Line::styled(
            "Launcher handed off to the app and exited.",
            theme::dim(),
        )),
        _ => {}
    }
    let used = lines.len() as u16;
    let [text, output] =
        Layout::vertical([Constraint::Length(used), Constraint::Fill(1)]).areas(inner);
    f.render_widget(Paragraph::new(lines), text);

    if output.height >= 3 && !matches!(v.launches.state(i), ProcState::Idle) {
        let tail = log_tail(&v.launches.log_path(i), output.height as usize - 1);
        let mut out = vec![Line::styled(
            format!("output · {}/{}.log", v.log_dir, spec.id),
            theme::faint(),
        )];
        if tail.is_empty() {
            out.push(Line::styled("(no output yet)", theme::faint()));
        }
        out.extend(
            tail.into_iter()
                .map(|l| Line::styled(format::truncate(&l, w), theme::dim())),
        );
        f.render_widget(Paragraph::new(out), output);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_tail_returns_last_non_empty_lines() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("x.log");
        std::fs::write(&p, "a\n\nb\x1b[31m\nc\n").unwrap();
        assert_eq!(log_tail(&p, 2), vec!["b[31m", "c"]);
        assert!(log_tail(&tmp.path().join("missing"), 3).is_empty());
    }
}
