//! Rendering. Every function here is read-only over the state.

mod battle;
mod chat;
mod dashboard;
mod hub;
mod widgets;
mod wrap;

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};

use crate::app::{App, Confirm, Modal, Screen, ToastKind};
use crate::format;
use crate::launcher::LaunchManager;
use crate::metrics::Collector;
use crate::theme;

pub const MIN_WIDTH: u16 = 80;
pub const MIN_HEIGHT: u16 = 24;

pub struct View<'a> {
    pub app: &'a App,
    pub metrics: &'a Collector,
    pub launches: &'a LaunchManager,
    pub ollama_url: &'a str,
    pub config_path: &'a str,
    pub log_dir: &'a str,
}

/// Returns the visible chat scroll offset after accounting for the viewport.
pub fn draw(f: &mut Frame, v: &View) -> Option<usize> {
    let area = f.area();
    f.render_widget(Block::new().style(theme::base()), area);

    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        render_too_small(f, area);
        return None;
    }

    let [header, body, status, hints] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(area);

    render_header(f, header, v);
    let mut chat_scroll = None;
    match v.app.screen {
        Screen::Dashboard => dashboard::render(f, body, v),
        Screen::Chat => chat_scroll = Some(chat::render(f, body, v)),
        Screen::Hub => hub::render(f, body, v),
        Screen::Battle => battle::render(f, body, v),
    };
    render_status(f, status, v);
    render_hints(f, hints, v.app);

    match v.app.modal {
        Some(Modal::Help) => render_help(f, area),
        Some(Modal::Confirm(c)) => render_confirm(f, area, v, c),
        None => {}
    }
    chat_scroll
}

fn render_too_small(f: &mut Frame, area: Rect) {
    let msg = vec![
        Line::styled("[ ] Untitled Mini", theme::title()),
        Line::raw(""),
        Line::raw(format!("Terminal is {}×{}.", area.width, area.height)),
        Line::raw(format!(
            "Please resize to at least {MIN_WIDTH}×{MIN_HEIGHT}."
        )),
        Line::styled("q — quit", theme::dim()),
    ];
    let rect = widgets::centered(area, area.width, msg.len() as u16);
    f.render_widget(
        Paragraph::new(msg)
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true }),
        rect,
    );
}

fn render_header(f: &mut Frame, area: Rect, v: &View) {
    let mut left = vec![
        Span::styled(
            " [ ] Untitled ",
            Style::new().fg(theme::BG).bg(theme::INK).bold(),
        ),
        Span::styled(
            " Mini ",
            Style::new().fg(theme::INK).bg(theme::BORDER).bold(),
        ),
        Span::styled(concat!(" v", env!("CARGO_PKG_VERSION"), "  "), theme::dim()),
    ];
    for (i, screen) in Screen::TABS.iter().enumerate() {
        let label = format!(" {} {} ", i + 1, screen.title());
        if *screen == v.app.screen {
            left.push(Span::styled(label, theme::selected()));
        } else {
            left.push(Span::styled(label, Style::new().fg(theme::TEXT)));
        }
        left.push(Span::raw(" "));
    }
    if v.app.screen == Screen::Battle {
        left.push(Span::styled(
            " ✦ Classified ",
            Style::new().fg(theme::BG).bg(theme::AMBER).bold(),
        ));
    }

    let left_w: usize = left.iter().map(|s| s.content.chars().count()).sum();
    let host_w = v.metrics.host.hostname.chars().count() + 22;
    let mut right = Vec::new();
    if left_w + host_w + 12 <= area.width as usize {
        right.push(Span::styled(
            format!("{} ", v.metrics.host.hostname),
            Style::new().fg(theme::TEXT),
        ));
        right.push(Span::styled(
            format!(
                "· up {} ",
                v.metrics
                    .snapshot
                    .uptime_s
                    .map_or_else(|| "N/A".into(), format::uptime)
            ),
            theme::dim(),
        ));
    }
    if left_w + 11 <= area.width as usize {
        right.push(Span::styled(
            format!(" {} ", local_clock()),
            Style::new().fg(theme::ACCENT).bold(),
        ));
    }

    f.render_widget(Paragraph::new(Line::from(left)), area);
    f.render_widget(
        Paragraph::new(Line::from(right).alignment(Alignment::Right)),
        area,
    );
}

fn render_status(f: &mut Frame, area: Rect, v: &View) {
    let line = if let Some(toast) = &v.app.toast {
        let (icon, color) = match toast.kind {
            ToastKind::Info => ("ℹ", theme::ACCENT),
            ToastKind::Success => ("✔", theme::OK),
            ToastKind::Error => ("✖", theme::CRIT),
        };
        Line::from(vec![
            Span::styled(format!(" {icon} "), Style::new().fg(color).bold()),
            Span::styled(toast.text.clone(), Style::new().fg(color)),
        ])
    } else {
        let mut spans = vec![Span::styled(
            format!(" {} · {}", v.metrics.host.os, v.metrics.host.kernel),
            theme::faint(),
        )];
        if v.app.paused {
            spans.push(Span::styled(
                "  ⏸ metrics paused",
                Style::new().fg(theme::AMBER),
            ));
        }
        let running = v.launches.running_count();
        if running > 0 {
            spans.push(Span::styled(
                format!("  ● {running} app(s) started from the Hub are running"),
                Style::new().fg(theme::OK),
            ));
        }
        Line::from(spans)
    };
    f.render_widget(Paragraph::new(line), area);
}

/// Hints describe exactly what the key router does in the current mode.
pub fn hint_pairs(app: &App) -> &'static [(&'static str, &'static str)] {
    if let Some(modal) = app.modal {
        return match modal {
            Modal::Help => &[("any key", "close")],
            Modal::Confirm(_) => &[("Y/Н · Enter", "confirm"), ("C/С · Esc", "cancel")],
        };
    }
    match app.screen {
        Screen::Dashboard => &[
            ("1-3 Tab", "screens"),
            ("P", "pause metrics"),
            ("R", "check Ollama"),
            ("F2", "AI setup"),
            ("?", "help"),
            ("Q", "quit"),
        ],
        Screen::Chat if app.typing => &[
            ("Enter", "send"),
            ("Esc", "stop / unfocus"),
            ("Tab", "unfocus"),
            ("↑↓ PgUp/Dn", "scroll"),
            ("Ctrl+L", "new chat"),
        ],
        Screen::Chat => &[
            ("Enter", "use model"),
            ("↑↓", "pick model"),
            ("PgUp/Dn", "scroll"),
            ("N", "new chat"),
            ("Esc", "stop"),
            ("R", "refresh"),
        ],
        Screen::Hub => &[
            ("←↑↓→", "select"),
            ("Enter", "launch"),
            ("S", "stop"),
            ("1-3 Tab", "screens"),
            ("Q", "quit"),
        ],
        Screen::Battle => &[("Esc", "leave battle"), ("Q", "quit app"), ("?", "help")],
    }
}

fn render_hints(f: &mut Frame, area: Rect, app: &App) {
    let mut spans = Vec::new();
    for (k, label) in hint_pairs(app) {
        spans.extend(widgets::key_hint(k, label));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn modal_frame(f: &mut Frame, area: Rect, title: &str, w: u16, h: u16) -> Rect {
    let rect = widgets::centered(area, w, h);
    f.render_widget(Clear, rect);
    let block = widgets::card(title, true);
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    inner
}

fn render_help(f: &mut Frame, area: Rect) {
    let inner = modal_frame(f, area, "Keyboard", 66, 22);
    let rows: &[(&str, &str)] = &[
        ("1 2 3 · Tab", "Dashboard · AI Chat · Apps"),
        ("← ↑ ↓ →  hjkl", "select app · ↑ ↓ pick chat model"),
        ("Enter", "confirmable app launch · focus chat input"),
        ("Y/Н · C/С", "confirm · cancel"),
        ("S", "stop an app started from the Hub"),
        ("Esc", "stop AI answer · leave input · close dialog"),
        ("R", "re-check Ollama"),
        ("P", "pause live metrics (Dashboard)"),
        ("N / Ctrl+L", "new chat conversation"),
        ("PgUp PgDn End", "scroll the conversation"),
        ("?  F1", "this help"),
        ("Q  Ctrl+C", "quit and restore the terminal"),
    ];
    let mut lines: Vec<Line> = rows
        .iter()
        .map(|(k, d)| {
            Line::from(vec![
                Span::styled(format!("{k:>14}  "), Style::new().fg(theme::ACCENT).bold()),
                Span::raw(*d),
            ])
        })
        .collect();
    lines.push(Line::raw(""));
    lines.push(Line::styled(
        "Letter keys work on the Latin and Russian layouts alike.",
        theme::dim(),
    ));
    lines.push(Line::styled(
        "While typing a message, letters are just text.",
        theme::dim(),
    ));
    lines.push(Line::raw(""));
    lines.push(Line::styled(
        "Some doors only open for those who ask by name.",
        Style::new().fg(theme::FAINT).italic(),
    ));
    lines.push(Line::styled("press any key to close", theme::dim()).alignment(Alignment::Center));
    f.render_widget(Paragraph::new(lines), inner);
}

fn render_confirm(f: &mut Frame, area: Rect, v: &View, confirm: Confirm) {
    let (idx, verb) = match confirm {
        Confirm::Launch(i) => (i, "Launch"),
        Confirm::Stop(i) => (i, "Stop"),
    };
    let Some(spec) = v.launches.specs().get(idx) else {
        return;
    };
    let inner = modal_frame(f, area, &format!("{verb} {}?", spec.name), 72, 11);
    let mut lines = match confirm {
        Confirm::Launch(_) => vec![
            Line::styled("This will run:", theme::dim()),
            Line::styled(
                format::truncate(&spec.command_line(), inner.width as usize),
                Style::new().fg(theme::ACCENT),
            ),
            Line::styled(
                format!(
                    "in {}",
                    spec.cwd
                        .as_ref()
                        .map_or_else(|| "the current folder".into(), |c| c.display().to_string())
                ),
                theme::dim(),
            ),
            Line::styled(
                "Started directly (no shell, no sudo) in its own process group.",
                theme::faint(),
            ),
        ],
        Confirm::Stop(_) => vec![
            Line::raw(format!(
                "Send SIGTERM to {} and its child processes?",
                spec.name
            )),
            Line::styled(
                "Only processes started from this Hub can be stopped.",
                theme::dim(),
            ),
            Line::raw(""),
            Line::raw(""),
        ],
    };
    lines.push(Line::raw(""));
    lines.push(Line::from(vec![
        Span::styled(" Y ", Style::new().fg(theme::BG).bg(theme::OK).bold()),
        Span::raw(format!(" / Н  {verb}  (Enter)     ")),
        Span::styled(" C ", Style::new().fg(theme::BG).bg(theme::CRIT).bold()),
        Span::raw(" / С  Cancel  (Esc)"),
    ]));
    f.render_widget(Paragraph::new(lines), inner);
}

/// Local wall-clock time as `HH:MM:SS`, via libc (no extra dependency).
#[cfg(unix)]
fn local_clock() -> String {
    // SAFETY: `time` accepts null; `localtime_r` writes into our zeroed `tm`
    // and is thread-safe. Both are plain libc calls with no aliasing.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&raw const now, &raw mut tm).is_null() {
            return "--:--:--".into();
        }
        format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
    }
}

#[cfg(not(unix))]
fn local_clock() -> String {
    "--:--:--".into()
}

#[cfg(test)]
mod tests;
