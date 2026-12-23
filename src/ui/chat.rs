//! AI Chat screen: Ollama status + model picker on the left, live
//! conversation and input on the right.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{List, ListItem, ListState, Paragraph};

use super::View;
use super::widgets::{card, label_value, panel};
use super::wrap::wrap;
use crate::app::App;
use crate::chat::{EntryKind, EntryStatus, MAX_PROMPT_BYTES};
use crate::format;
use crate::ollama::Status;
use crate::theme;

pub fn render(f: &mut Frame, area: Rect, v: &View) -> usize {
    let side_w = if area.width >= 110 { 36 } else { 28 };
    let [side, main] =
        Layout::horizontal([Constraint::Length(side_w), Constraint::Fill(1)]).areas(area);
    let [status, models, session] = Layout::vertical([
        Constraint::Length(7),
        Constraint::Fill(1),
        Constraint::Length(5),
    ])
    .areas(side);
    render_status(f, status, v);
    render_models(f, models, v.app);
    render_session(f, session, v.app);

    let [transcript, input, info] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(3),
        Constraint::Length(1),
    ])
    .areas(main);
    let scroll = render_transcript(f, transcript, v.app);
    render_input(f, input, v.app);
    render_info(f, info, v.app);
    scroll
}

fn render_status(f: &mut Frame, area: Rect, v: &View) {
    let block = panel("Ollama");
    let inner = block.inner(area);
    f.render_widget(block, area);
    let w = inner.width as usize;
    let mut lines = Vec::new();
    match &v.app.ollama {
        Status::Checking => {
            lines.push(Line::styled("◌ connecting…", Style::new().fg(theme::AMBER)))
        }
        Status::Online {
            version, loaded, ..
        } => {
            lines.push(Line::from(vec![
                Span::styled("● ONLINE", Style::new().fg(theme::OK).bold()),
                Span::styled(format!("  v{version}"), theme::dim()),
            ]));
            let mem = match loaded.first() {
                Some(m) => format!(
                    "{} · {}",
                    format::truncate(&m.name, w.saturating_sub(20)),
                    format::bytes(m.size_vram)
                ),
                None => "nothing loaded".into(),
            };
            lines.push(label_value("in VRAM", mem));
        }
        Status::Offline(why) => {
            lines.push(Line::styled(
                "● OFFLINE",
                Style::new().fg(theme::CRIT).bold(),
            ));
            lines.push(Line::styled(format::truncate(why, w), theme::dim()));
            lines.push(Line::styled(
                "start: ollama serve",
                Style::new().fg(theme::ACCENT),
            ));
        }
    }
    lines.push(label_value(
        "endpoint",
        format::truncate(&v.ollama_url.replace("http://", ""), w.saturating_sub(9)),
    ));
    if let Some(r) = &v.app.ollama_report {
        lines.push(label_value(
            "checked",
            format!(
                "{}s ago · {} ms",
                r.at.elapsed().as_secs(),
                r.latency.as_millis()
            ),
        ));
    }
    f.render_widget(Paragraph::new(lines), inner);
}

fn render_models(f: &mut Frame, area: Rect, app: &App) {
    let focused = !app.typing && app.modal.is_none();
    let block = card("Models", focused);
    let Status::Online { models, loaded, .. } = &app.ollama else {
        let inner = block.inner(area);
        f.render_widget(block, area);
        f.render_widget(
            Paragraph::new(vec![
                Line::styled("Model list appears when", theme::dim()),
                Line::styled("Ollama is online.", theme::dim()),
                Line::styled("r — check again", theme::faint()),
            ]),
            inner,
        );
        return;
    };
    if models.is_empty() {
        let inner = block.inner(area);
        f.render_widget(block, area);
        f.render_widget(
            Paragraph::new(vec![
                Line::styled("No local models installed.", theme::dim()),
                Line::styled("NEXUS Mini never downloads", theme::faint()),
                Line::styled("models for you.", theme::faint()),
            ]),
            inner,
        );
        return;
    }
    let inner_w = area.width.saturating_sub(6) as usize;
    let items: Vec<ListItem> = models
        .iter()
        .map(|m| {
            let active = app.chat_model.as_deref() == Some(m.name.as_str());
            let in_mem = loaded.iter().any(|l| l.name == m.name);
            let marker = if active {
                Span::styled("● ", Style::new().fg(theme::OK))
            } else {
                Span::styled("○ ", theme::faint())
            };
            let details = m
                .details
                .as_ref()
                .map(|d| format!("{} {}", d.parameter_size, d.quantization_level))
                .unwrap_or_default();
            let mut meta = format!("  {}", format::bytes(m.size));
            if !details.trim().is_empty() {
                meta.push_str(" · ");
                meta.push_str(details.trim());
            }
            if in_mem {
                meta.push_str(" · in VRAM");
            }
            ListItem::new(vec![
                Line::from(vec![
                    marker,
                    Span::styled(
                        format::truncate(&m.name, inner_w.saturating_sub(2)),
                        if active {
                            theme::value()
                        } else {
                            Style::new().fg(theme::TEXT)
                        },
                    ),
                ]),
                Line::styled(format::truncate(&meta, inner_w), theme::dim()),
            ])
        })
        .collect();
    let list = List::new(items)
        .block(block)
        .highlight_style(Style::new().bg(theme::BORDER))
        .highlight_symbol("▶");
    let mut state = ListState::default().with_selected(Some(app.model_sel));
    f.render_stateful_widget(list, area, &mut state);
}

fn render_session(f: &mut Frame, area: Rect, app: &App) {
    if area.height < 4 {
        return;
    }
    let block = panel("Session");
    let inner = block.inner(area);
    f.render_widget(block, area);
    let turns = app
        .chat
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::User)
        .count();
    let lines = vec![
        label_value("prompts", turns.to_string()),
        label_value("limit", format!("{MAX_PROMPT_BYTES} bytes/prompt")),
        Line::styled("N = new conversation", theme::faint()),
    ];
    f.render_widget(Paragraph::new(lines), inner);
}

/// Builds every transcript line for a given text width.
pub fn transcript_lines(app: &App, width: usize) -> Vec<Line<'static>> {
    let body_w = width.saturating_sub(2).max(10);
    let mut lines: Vec<Line> = Vec::new();
    for e in &app.chat.entries {
        match e.kind {
            EntryKind::User => {
                lines.push(Line::styled("▍You", Style::new().fg(theme::VIOLET).bold()));
                for l in wrap(&e.text, body_w) {
                    lines.push(Line::styled(format!("  {l}"), Style::new().fg(theme::TEXT)));
                }
            }
            EntryKind::Assistant => {
                let (tag, tag_style) = match e.status {
                    EntryStatus::Streaming => (" ● typing", Style::new().fg(theme::OK)),
                    EntryStatus::Done => ("", theme::dim()),
                    EntryStatus::Stopped => (" ■ stopped", Style::new().fg(theme::AMBER)),
                    EntryStatus::Incomplete => (" ◐ incomplete", Style::new().fg(theme::AMBER)),
                    EntryStatus::Failed => (" ✖ failed", Style::new().fg(theme::CRIT)),
                };
                lines.push(Line::from(vec![
                    Span::styled(
                        format!(
                            "▍{}",
                            format::truncate(
                                &e.model,
                                width.saturating_sub(tag.chars().count() + 1)
                            )
                        ),
                        Style::new().fg(theme::ACCENT).bold(),
                    ),
                    Span::styled(tag, tag_style),
                ]));
                let mut in_code = false;
                let mut body = Vec::new();
                for raw in e.text.split('\n') {
                    if raw.trim_start().starts_with("```") {
                        in_code = !in_code;
                        body.push(Line::styled(format!("  {}", raw.trim()), theme::faint()));
                        continue;
                    }
                    let style = if in_code {
                        Style::new().fg(theme::AMBER)
                    } else if raw.starts_with('#') {
                        theme::value()
                    } else {
                        Style::new().fg(theme::TEXT)
                    };
                    for l in wrap(raw, body_w) {
                        body.push(Line::styled(format!("  {l}"), style));
                    }
                }
                if e.status == EntryStatus::Streaming {
                    let cursor = Span::styled(
                        "▌",
                        Style::new()
                            .fg(theme::OK)
                            .add_modifier(Modifier::SLOW_BLINK),
                    );
                    match body.last_mut() {
                        Some(last) if e.text.is_empty() => {
                            *last = Line::from(vec![
                                Span::styled("  thinking… ", theme::dim()),
                                cursor,
                            ]);
                        }
                        Some(last) => last.spans.push(cursor),
                        None => body.push(Line::from(cursor)),
                    }
                }
                lines.extend(body);
            }
            EntryKind::Notice => {
                for l in wrap(&format!("⚠ {}", e.text), body_w) {
                    lines.push(Line::styled(l, Style::new().fg(theme::AMBER)));
                }
            }
        }
        lines.push(Line::raw(""));
    }
    lines
}

fn render_transcript(f: &mut Frame, area: Rect, app: &App) -> usize {
    let title = match &app.chat_model {
        Some(m) => format!("Conversation · {m}"),
        None => "Conversation".into(),
    };
    let block = panel(&title);
    let inner = block.inner(area);
    f.render_widget(block, area);

    if app.chat.entries.is_empty() {
        let mut intro = vec![
            Line::styled("Talk to your local model.", theme::value()),
            Line::raw(""),
            Line::styled(
                "Everything stays on this PC — 127.0.0.1:11434.",
                theme::dim(),
            ),
            Line::styled("Answers are only displayed, never executed.", theme::dim()),
            Line::raw(""),
            Line::styled("Try:", theme::dim()),
            Line::styled(
                "  • Explain what a Rust lifetime is in two sentences",
                Style::new().fg(theme::ACCENT),
            ),
            Line::styled(
                "  • Придумай название для моего проекта",
                Style::new().fg(theme::ACCENT),
            ),
            Line::raw(""),
        ];
        intro.push(if app.typing {
            Line::styled("Type and press Enter to send.", Style::new().fg(theme::OK))
        } else {
            Line::styled(
                "Press Enter (or /) to start typing.",
                Style::new().fg(theme::OK),
            )
        });
        f.render_widget(
            Paragraph::new(intro).wrap(ratatui::widgets::Wrap { trim: false }),
            inner,
        );
        return 0;
    }

    let lines = transcript_lines(app, inner.width as usize);
    let height = inner.height as usize;
    let max_scroll = lines.len().saturating_sub(height);
    let scroll = app.chat_scroll.min(max_scroll);
    let end = lines.len() - scroll;
    let start = end.saturating_sub(height);
    let visible: Vec<Line> = lines[start..end].to_vec();
    f.render_widget(Paragraph::new(visible), inner);

    if scroll > 0 {
        let note = format!(" ↑ {scroll} lines up · PgDn to return ");
        let x = inner.right().saturating_sub(note.chars().count() as u16);
        f.buffer_mut().set_string(
            x,
            area.bottom().saturating_sub(1),
            note,
            Style::new().fg(theme::AMBER).bg(theme::PANEL),
        );
    }
    scroll
}

fn render_input(f: &mut Frame, area: Rect, app: &App) {
    let focused = app.typing && app.modal.is_none();
    let title = if focused {
        "Message · typing"
    } else {
        "Message"
    };
    let block = card(title, focused);
    let inner = block.inner(area);
    f.render_widget(block, area);

    if !focused && app.input.text().is_empty() {
        f.render_widget(
            Paragraph::new(Line::styled(
                "Press Enter to type a message…",
                theme::faint(),
            )),
            inner,
        );
        return;
    }
    let prompt = "❯ ";
    let (visible, cursor_col) = app.input.view((inner.width as usize).saturating_sub(2));
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(prompt, Style::new().fg(theme::VIOLET).bold()),
            Span::styled(visible, Style::new().fg(theme::TEXT)),
        ])),
        inner,
    );
    if focused {
        f.set_cursor_position(Position::new(inner.x + 2 + cursor_col as u16, inner.y));
    }
}

fn render_info(f: &mut Frame, area: Rect, app: &App) {
    let line = if let Some(active) = &app.chat.active {
        let spin = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
        let i = (active.started.elapsed().as_millis() / 90) as usize % spin.len();
        Line::from(vec![
            Span::styled(
                format!(" {} generating ", spin[i]),
                Style::new().fg(theme::OK).bold(),
            ),
            Span::styled(
                format!(
                    "{:.1}s · {} chunks  ",
                    active.started.elapsed().as_secs_f32(),
                    active.chunks
                ),
                theme::dim(),
            ),
            Span::styled(" Esc ", theme::key()),
            Span::styled(" stop", theme::dim()),
        ])
    } else if let Some(s) = app.chat.last_stats {
        Line::from(vec![
            Span::styled(" last answer ", theme::dim()),
            Span::styled(format!("{} tokens", s.tokens), theme::value()),
            Span::styled(
                format!(
                    " · {:.1} tok/s · {:.1}s",
                    s.tokens_per_s,
                    s.elapsed.as_secs_f32()
                ),
                theme::dim(),
            ),
        ])
    } else {
        Line::styled(
            " History for this session · recent complete turns",
            theme::faint(),
        )
    };
    f.render_widget(Paragraph::new(line), area);
}
