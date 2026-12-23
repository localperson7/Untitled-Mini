//! Renders Project Claw & Order 2.0. Pure function of the battle state:
//! positions and effects are derived from the phase and its elapsed time.

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use unicode_width::UnicodeWidthChar;

use super::View;
use super::widgets::panel;
use crate::battle::font::{banner, banner_width};
use crate::battle::{
    self, Battle, FloatKind, IMPACT_AT, INTRO_LEN, MAX_HP, MoveStyle, Outcome, Phase, Side,
    WINDUP_END, side_name,
};
use crate::easter_egg::{BANTER, CRAB_OPEN, CRAB_SNAP, DOSSIER, JARVIS_RING, Speaker};
use crate::theme;

const SPRITE_W: i32 = 19;

const TAUNTS: &[&str] = &[
    "\"Is that a claw or a cry for help?\"",
    "\"I've seen better pincers on a stapler.\"",
    "\"Sir would like you to scuttle off.\"",
    "\"Your shell is showing, old chap.\"",
];

const VICTORY_QUOTES: [(&str, &str); 2] = [
    (
        "JARVIS",
        "\"Crustacean neutralised. Shall I order lunch, sir?\"",
    ),
    (
        "OPENCLAW",
        "\"Snip first, ask later. *victorious clacking*\"",
    ),
];

/// Writes `text` at a possibly off-screen position, clipped to `area`.
/// Spaces are transparent so effects never erase what is behind them.
fn put(buf: &mut Buffer, area: Rect, x: i32, y: i32, text: &str, style: Style) {
    draw(buf, area, (x, y), text, style, false);
}

/// Like [`put`], but spaces *inside* the row are opaque — for sprites, so the
/// starfield never shows through a fighter's body.
fn put_sprite(buf: &mut Buffer, area: Rect, x: i32, y: i32, row: &str, style: Style) {
    let lead = row.chars().take_while(|c| *c == ' ').count() as i32;
    draw(buf, area, (x + lead, y), row.trim(), style, true);
}

fn draw(buf: &mut Buffer, area: Rect, (x, y): (i32, i32), text: &str, style: Style, opaque: bool) {
    if y < i32::from(area.y) || y >= i32::from(area.bottom()) {
        return;
    }
    let mut cx = x;
    for c in text.chars() {
        let w = c.width().unwrap_or(0) as i32;
        if (opaque || c != ' ') && cx >= i32::from(area.x) && cx + w <= i32::from(area.right()) {
            buf[(cx as u16, y as u16)].set_char(c).set_style(style);
        }
        cx += w.max(1);
    }
}

fn ease(p: f32) -> f32 {
    let p = p.clamp(0.0, 1.0);
    p * p * (3.0 - 2.0 * p)
}

pub fn render(f: &mut Frame, area: Rect, v: &View) {
    let b = &v.app.battle;
    let support = match b.support {
        Some(Side::Jarvis) => Span::styled(
            " ★ you back JARVIS ",
            Style::new().fg(theme::BG).bg(theme::JARVIS).bold(),
        ),
        Some(Side::Crab) => Span::styled(
            " ♥ you back OPENCLAW ",
            Style::new().fg(theme::BG).bg(theme::CRAB).bold(),
        ),
        None => Span::styled(" pick a side: J or C ", theme::dim()),
    };
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .border_style(Style::new().fg(theme::AMBER))
        .style(theme::panel())
        .title(Line::from(vec![
            Span::styled(
                " ⚠ CLASSIFIED ",
                Style::new().fg(theme::BG).bg(theme::AMBER).bold(),
            ),
            Span::styled(
                " PROJECT CLAW & ORDER 2.0 ",
                Style::new().fg(theme::AMBER).bold(),
            ),
        ]))
        .title_top(support.into_right_aligned_line());
    let inner = block.inner(area);
    f.render_widget(block, area);

    let show_panels = inner.height >= 22;
    let panel_h = if show_panels {
        inner.height.saturating_sub(20).clamp(6, 8)
    } else {
        0
    };
    let [hp, arena, comment, panels, hints] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(panel_h),
        Constraint::Length(1),
    ])
    .areas(inner);

    render_hp(f, hp, b);
    render_arena(f.buffer_mut(), arena, b);
    render_comment(f, comment, b);
    if show_panels {
        render_panels(f, panels, b);
    }
    render_hints(f, hints, b);
    if b.paused {
        render_pause(f, arena);
    }
}

fn render_hp(f: &mut Frame, area: Rect, b: &Battle) {
    let [left, mid, right] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(16),
        Constraint::Fill(1),
    ])
    .areas(area);
    let bar = |hp: i32, w: u16| -> (String, String) {
        let w = w as usize;
        let on = ((hp.max(0) as f32 / MAX_HP as f32) * w as f32).round() as usize;
        ("█".repeat(on.min(w)), "░".repeat(w - on.min(w)))
    };
    let jhp = b.hp(Side::Jarvis);
    let chp = b.hp(Side::Crab);
    let bar_w = left.width.saturating_sub(2);

    let (on, off) = bar(jhp, bar_w);
    f.render_widget(
        Paragraph::new(vec![
            Line::from(vec![
                Span::styled("J.A.R.V.I.S.", Style::new().fg(theme::JARVIS).bold()),
                Span::styled(
                    format!("  {jhp:>3}/{MAX_HP}"),
                    Style::new().fg(theme::hp_color(jhp)).bold(),
                ),
            ]),
            Line::from(vec![
                Span::styled(on, Style::new().fg(theme::hp_color(jhp))),
                Span::styled(off, theme::faint()),
            ]),
        ]),
        left,
    );
    let (on, off) = bar(chp, bar_w);
    f.render_widget(
        Paragraph::new(vec![
            Line::from(vec![
                Span::styled(
                    format!("{chp:>3}/{MAX_HP}  "),
                    Style::new().fg(theme::hp_color(chp)).bold(),
                ),
                Span::styled("OPENCLAW", Style::new().fg(theme::CRAB).bold()),
            ]),
            Line::from(vec![
                Span::styled(off, theme::faint()),
                Span::styled(on, Style::new().fg(theme::hp_color(chp))),
            ]),
        ])
        .alignment(Alignment::Right),
        right,
    );
    let status = match b.phase {
        Phase::Intro => "GET READY".to_string(),
        Phase::Victory(_) => "K.O.".to_string(),
        _ if b.round >= 10 => format!("ROUND {} · OT", b.round),
        _ => format!("ROUND {}", b.round),
    };
    f.render_widget(
        Paragraph::new(vec![
            Line::styled(status, Style::new().fg(theme::AMBER).bold()),
            Line::styled("VS", theme::dim()),
        ])
        .alignment(Alignment::Center),
        mid,
    );
}

struct Stage {
    jx: i32,
    cx: i32,
    floor: i32,
}

impl Stage {
    fn home(arena: Rect) -> Self {
        Self {
            jx: i32::from(arena.x) + 2,
            cx: i32::from(arena.right()) - 2 - SPRITE_W,
            floor: i32::from(arena.bottom()) - 1,
        }
    }

    fn gap(&self) -> i32 {
        (self.cx - (self.jx + SPRITE_W)).max(0)
    }

    fn x(&self, side: Side) -> i32 {
        match side {
            Side::Jarvis => self.jx,
            Side::Crab => self.cx,
        }
    }

    fn top(&self, side: Side) -> i32 {
        match side {
            Side::Jarvis => self.floor - JARVIS_RING.len() as i32,
            Side::Crab => self.floor - CRAB_OPEN.len() as i32,
        }
    }

    /// Column just in front of a fighter, facing the opponent.
    fn front(&self, side: Side) -> i32 {
        match side {
            Side::Jarvis => self.jx + SPRITE_W,
            Side::Crab => self.cx - 1,
        }
    }

    fn center(&self, side: Side) -> i32 {
        self.x(side) + SPRITE_W / 2
    }
}

fn render_arena(buf: &mut Buffer, arena: Rect, b: &Battle) {
    if arena.height < 6 || arena.width < 50 {
        let msg = "Enlarge the terminal to watch the fight (≥ 80×24).";
        put(
            buf,
            arena,
            i32::from(arena.x) + 1,
            i32::from(arena.y),
            msg,
            theme::dim(),
        );
        return;
    }
    let mut st = Stage::home(arena);
    starfield(buf, arena, st.floor, b.clock);
    // Ground with a faint grid.
    let ground: String = (0..arena.width)
        .map(|i| if i % 4 == 0 { '┴' } else { '─' })
        .collect();
    put(
        buf,
        arena,
        i32::from(arena.x),
        st.floor,
        &ground,
        theme::faint(),
    );

    let t = b.t;
    let clock = b.clock;
    let mut j_dy = if (clock * 2.0) as i32 % 2 == 0 { 0 } else { -1 }; // hover
    let mut c_dy = 0;
    let mut j_style = Style::new().fg(theme::JARVIS);
    let mut c_style = Style::new().fg(theme::CRAB);
    let mut crab_frame = if (clock / 0.4) as i32 % 2 == 0 {
        CRAB_OPEN
    } else {
        CRAB_SNAP
    };
    let mut effects: Vec<(i32, i32, String, Style)> = Vec::new();

    match b.phase {
        Phase::Action(a) => {
            let atk = a.attacker;
            let def = battle::other(atk);
            let dir = if atk == Side::Jarvis { 1 } else { -1 };
            let travel = ease((t - WINDUP_END) / (IMPACT_AT - WINDUP_END));
            let after = t >= IMPACT_AT;
            let recover = ease((t - IMPACT_AT) / (battle::ACTION_LEN - IMPACT_AT));
            let glow = |s: Side| match s {
                Side::Jarvis => Style::new().fg(theme::JARVIS_GLOW).bold(),
                Side::Crab => Style::new().fg(theme::CRAB_GLOW).bold(),
            };
            if t < WINDUP_END {
                match atk {
                    Side::Jarvis => j_style = glow(atk),
                    Side::Crab => c_style = glow(atk),
                }
                let charge = if a.mv.style() == MoveStyle::Heal {
                    "✚ rebooting…"
                } else {
                    "!"
                };
                effects.push((
                    st.center(atk) - 1,
                    st.top(atk) - 2,
                    charge.into(),
                    Style::new().fg(theme::AMBER).bold(),
                ));
            }
            let missed = matches!(a.outcome, Outcome::Miss);
            match a.mv.style() {
                MoveStyle::Projectile if t >= WINDUP_END && !after => {
                    let from = st.front(atk);
                    let to = st.front(def);
                    let x = from + ((to - from) as f32 * travel) as i32;
                    let (glyph, color) = match atk {
                        Side::Jarvis => ("≡≡≡▶", theme::JARVIS_GLOW),
                        Side::Crab => (
                            if (clock * 8.0) as i32 % 2 == 0 {
                                "o O o"
                            } else {
                                "O o O"
                            },
                            theme::ACCENT,
                        ),
                    };
                    let gx = if dir > 0 { x - 3 } else { x };
                    effects.push((
                        gx,
                        st.floor - 3,
                        glyph.into(),
                        Style::new().fg(color).bold(),
                    ));
                }
                MoveStyle::Beam if (WINDUP_END..IMPACT_AT + 0.3).contains(&t) => {
                    let from = st.front(atk);
                    let to = st.front(def);
                    let reach = if after {
                        to
                    } else {
                        from + ((to - from) as f32 * travel) as i32
                    };
                    let (lo, hi) = (from.min(reach), from.max(reach));
                    let beam: String = "━".repeat((hi - lo).max(0) as usize);
                    let pulse = if (clock * 12.0) as i32 % 2 == 0 {
                        theme::JARVIS_GLOW
                    } else {
                        theme::OK
                    };
                    effects.push((lo, st.top(atk) + 2, beam, Style::new().fg(pulse).bold()));
                    effects.push((
                        reach,
                        st.top(atk) + 2,
                        "◉".into(),
                        Style::new().fg(theme::JARVIS_GLOW).bold(),
                    ));
                }
                MoveStyle::Melee => {
                    let reach = st.gap() - 1;
                    let off = if after {
                        ((1.0 - recover) * reach as f32) as i32
                    } else if t >= WINDUP_END {
                        (travel * reach as f32) as i32
                    } else {
                        0
                    };
                    match atk {
                        Side::Jarvis => st.jx += off,
                        Side::Crab => st.cx -= off,
                    }
                    if atk == Side::Crab && t >= WINDUP_END && !after {
                        crab_frame = CRAB_SNAP;
                    }
                }
                MoveStyle::Taunt if t >= WINDUP_END => {
                    let quote = TAUNTS[b.round as usize % TAUNTS.len()];
                    let shown: String = quote
                        .chars()
                        .take(((t - WINDUP_END) * 40.0) as usize)
                        .collect();
                    let x = (st.center(atk) - 4).max(i32::from(arena.x));
                    effects.push((
                        x,
                        st.top(atk) - 2,
                        shown,
                        Style::new()
                            .fg(theme::JARVIS_GLOW)
                            .add_modifier(Modifier::ITALIC),
                    ));
                }
                MoveStyle::Heal if t >= WINDUP_END => {
                    for k in 0..4 {
                        let phase = clock * 6.0 + k as f32 * 1.57;
                        let x = st.center(atk) + (phase.cos() * 10.0) as i32;
                        let y = st.top(atk) + 2 + (phase.sin() * 2.0) as i32;
                        effects.push((x, y, "✚".into(), Style::new().fg(theme::OK).bold()));
                    }
                }
                _ => {}
            }
            // Dodge: defender hops out of the way.
            if missed && (WINDUP_END + 0.2..IMPACT_AT + 0.3).contains(&t) {
                match def {
                    Side::Jarvis => j_dy = -2,
                    Side::Crab => c_dy = -2,
                }
            }
            // Impact: flash, shake, sound effect.
            if after && t < IMPACT_AT + 0.45 && !missed && a.mv.style() != MoveStyle::Heal {
                let crit = matches!(a.outcome, Outcome::Hit { crit: true, .. });
                let shake = if (t * 30.0) as i32 % 2 == 0 { 1 } else { -1 };
                let flash = if (t * 20.0) as i32 % 2 == 0 {
                    Style::new().fg(Color::White).bold()
                } else {
                    Style::new().fg(theme::CRIT).bold()
                };
                match def {
                    Side::Jarvis => {
                        st.jx += shake;
                        j_style = flash;
                    }
                    Side::Crab => {
                        st.cx += shake;
                        c_style = flash;
                    }
                }
                let word = a.mv.impact_word();
                let wx = st.center(def) - word.chars().count() as i32 / 2;
                let wy = st.top(def) - 2;
                effects.push((
                    wx - 2,
                    wy,
                    format!("✶ {word} ✶"),
                    Style::new().fg(theme::AMBER).bold(),
                ));
                if crit {
                    effects.push((
                        st.center(def) - 4,
                        wy - 1,
                        "CRITICAL!".into(),
                        Style::new()
                            .fg(theme::CRIT)
                            .bold()
                            .add_modifier(Modifier::REVERSED),
                    ));
                }
            }
        }
        Phase::Interlude => {
            let (first, opener, reply) = BANTER[b.banter % BANTER.len()];
            let (speaker, text) = if b.t < battle::INTERLUDE_LEN / 2.0 {
                (first, opener)
            } else {
                (
                    if first == Speaker::Jarvis {
                        Speaker::Crab
                    } else {
                        Speaker::Jarvis
                    },
                    reply,
                )
            };
            let max = (arena.width as usize).saturating_sub(4);
            let text: String = text.chars().take(max).collect();
            let len = text.chars().count() as i32;
            let x = match speaker {
                Side::Jarvis => st.jx,
                Side::Crab => (st.cx + SPRITE_W - len).max(i32::from(arena.x) + 1),
            };
            let color = if speaker == Side::Jarvis {
                theme::JARVIS_GLOW
            } else {
                theme::CRAB_GLOW
            };
            effects.push((
                x,
                i32::from(arena.y),
                format!("« {text} »"),
                Style::new().fg(color).add_modifier(Modifier::ITALIC),
            ));
        }
        Phase::Victory(winner) => {
            let loser = battle::other(winner);
            let bounce = if (b.t * 4.0) as i32 % 2 == 0 { 0 } else { -1 };
            match winner {
                Side::Jarvis => j_dy = bounce,
                Side::Crab => c_dy = bounce,
            }
            match loser {
                Side::Jarvis => {
                    j_style = theme::faint();
                    j_dy = 0;
                }
                Side::Crab => {
                    c_style = theme::faint();
                    crab_frame = CRAB_OPEN;
                }
            }
            effects.push((
                st.center(loser) - 2,
                st.top(loser) - 1,
                "x_x".into(),
                theme::dim(),
            ));
            confetti(&mut effects, arena, b.t);
        }
        Phase::Intro => {}
    }

    // Fighters.
    for (i, row) in JARVIS_RING.iter().enumerate() {
        put_sprite(
            buf,
            arena,
            st.jx,
            st.top(Side::Jarvis) + i as i32 + j_dy,
            row,
            j_style,
        );
    }
    for (i, row) in crab_frame.iter().enumerate() {
        put_sprite(
            buf,
            arena,
            st.cx,
            st.top(Side::Crab) + i as i32 + c_dy,
            row,
            c_style,
        );
    }
    for (x, y, text, style) in effects {
        put(buf, arena, x, y, &text, style);
    }
    // Floating numbers rise and fade.
    for fl in &b.floaters {
        let color = match fl.kind {
            FloatKind::Damage => theme::AMBER,
            FloatKind::Crit => theme::CRIT,
            FloatKind::Miss => theme::DIM,
            FloatKind::Heal => theme::OK,
            FloatKind::Cheer => theme::VIOLET,
        };
        let mut style = Style::new().fg(color).bold();
        if fl.age > battle::FLOATER_LIFE * 0.7 {
            style = Style::new().fg(theme::FAINT);
        }
        let x = st.center(fl.side) - fl.text.chars().count() as i32 / 2;
        let y = st.top(fl.side) - 2 - (fl.age * 2.5) as i32;
        put(buf, arena, x, y.max(i32::from(arena.y)), &fl.text, style);
    }
    // Big banners.
    match b.phase {
        Phase::Intro => {
            let text = if b.t < INTRO_LEN * 0.25 {
                "3"
            } else if b.t < INTRO_LEN * 0.5 {
                "2"
            } else if b.t < INTRO_LEN * 0.75 {
                "1"
            } else {
                "FIGHT!"
            };
            draw_banner(buf, arena, text, theme::AMBER);
        }
        Phase::Victory(w) => {
            let text = format!("{} WINS!", side_name(w));
            let color = if (b.t * 3.0) as i32 % 2 == 0 {
                theme::AMBER
            } else if w == Side::Jarvis {
                theme::JARVIS
            } else {
                theme::CRAB
            };
            draw_banner(buf, arena, &text, color);
        }
        _ => {}
    }
}

/// Faint twinkling stars above the ground; positions are fixed per arena size.
fn starfield(buf: &mut Buffer, arena: Rect, floor: i32, clock: f32) {
    let sky = (floor - i32::from(arena.y) - 1).max(0) as u32;
    if sky == 0 {
        return;
    }
    let count = (u32::from(arena.width) * sky / 90).max(4);
    for i in 0..count {
        let seed = (i + 7).wrapping_mul(2_246_822_519);
        let x = i32::from(arena.x) + (seed % u32::from(arena.width)) as i32;
        let y = i32::from(arena.y) + ((seed >> 11) % sky) as i32;
        let twinkle = ((clock * 1.5) as u32 + (seed >> 5)).is_multiple_of(7);
        let (glyph, style) = if twinkle {
            ("✦", Style::new().fg(theme::DIM))
        } else {
            ("·", theme::faint())
        };
        put(buf, arena, x, y, glyph, style);
    }
}

fn draw_banner(buf: &mut Buffer, arena: Rect, text: &str, color: Color) {
    let w = banner_width(text) as i32;
    let x = i32::from(arena.x) + (i32::from(arena.width) - w) / 2;
    if w + 2 > i32::from(arena.width) {
        let plain = format!("★ {text} ★");
        let px = i32::from(arena.x) + (i32::from(arena.width) - plain.chars().count() as i32) / 2;
        put(
            buf,
            arena,
            px,
            i32::from(arena.y) + 1,
            &plain,
            Style::new().fg(color).bold(),
        );
        return;
    }
    for (i, row) in banner(text).iter().enumerate() {
        put(
            buf,
            arena,
            x,
            i32::from(arena.y) + i as i32,
            row,
            Style::new().fg(color).bold(),
        );
    }
}

/// Deterministic confetti: positions derive from the particle index and time.
fn confetti(effects: &mut Vec<(i32, i32, String, Style)>, arena: Rect, t: f32) {
    const GLYPHS: [&str; 5] = ["*", "✦", "·", "+", "°"];
    const COLORS: [Color; 5] = [
        theme::AMBER,
        theme::VIOLET,
        theme::ACCENT,
        theme::OK,
        theme::CRAB,
    ];
    let h = i32::from(arena.height).max(1);
    for i in 0..28u32 {
        let seed = i.wrapping_mul(2_654_435_761);
        let x = i32::from(arena.x) + (seed % u32::from(arena.width.max(1))) as i32;
        let speed = 2.0 + (seed >> 8) as f32 % 4.0;
        let y = i32::from(arena.y) + ((t * speed + (seed >> 4) as f32 % h as f32) as i32 % h);
        effects.push((
            x,
            y,
            GLYPHS[(seed >> 3) as usize % GLYPHS.len()].into(),
            Style::new().fg(COLORS[(seed >> 5) as usize % COLORS.len()]),
        ));
    }
}

fn render_comment(f: &mut Frame, area: Rect, b: &Battle) {
    let line = match b.phase {
        Phase::Intro => Line::styled(
            "Systems online. Claws sharpened. Spectators seated.",
            theme::dim(),
        ),
        Phase::Action(a) => {
            let who = side_name(a.attacker);
            let color = if a.attacker == Side::Jarvis {
                theme::JARVIS
            } else {
                theme::CRAB
            };
            if b.impact_done() {
                Line::styled(
                    b.log.back().cloned().unwrap_or_default(),
                    Style::new().fg(color).bold(),
                )
            } else {
                Line::from(vec![
                    Span::styled(format!("{who} "), Style::new().fg(color).bold()),
                    Span::styled("uses ", theme::dim()),
                    Span::styled(a.mv.name(), theme::value()),
                    Span::styled("!", theme::dim()),
                ])
            }
        }
        Phase::Interlude => Line::styled(
            "— round break: the fighters exchange pleasantries —",
            theme::dim(),
        ),
        Phase::Victory(w) => {
            let (_, quote) = VICTORY_QUOTES[usize::from(w == Side::Crab)];
            let verdict = match b.support {
                Some(s) if s == w => "  ✔ your pick won!",
                Some(_) => "  ✖ your pick lost — R for a rematch",
                None => "",
            };
            Line::from(vec![
                Span::styled(quote, Style::new().fg(theme::AMBER).bold()),
                Span::styled(verdict, Style::new().fg(theme::OK).bold()),
            ])
        }
    };
    f.render_widget(Paragraph::new(line.alignment(Alignment::Center)), area);
}

fn render_panels(f: &mut Frame, area: Rect, b: &Battle) {
    let [log_area, crowd_area] =
        Layout::horizontal([Constraint::Fill(3), Constraint::Fill(2)]).areas(area);
    let log = panel("Battle log");
    let inner = log.inner(log_area);
    f.render_widget(log, log_area);
    let lines: Vec<Line> = b
        .log
        .iter()
        .rev()
        .take(inner.height as usize)
        .rev()
        .map(|l| {
            let style = if l.contains("JARVIS ▸") {
                Style::new().fg(theme::JARVIS)
            } else if l.contains("OPENCLAW ▸") {
                Style::new().fg(theme::CRAB)
            } else {
                Style::new().fg(theme::AMBER)
            };
            Line::styled(l.clone(), style)
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);

    let crowd = panel("Crowd");
    let inner = crowd.inner(crowd_area);
    f.render_widget(crowd, crowd_area);
    let chant = match (b.support, b.cheer > 0.0) {
        (Some(Side::Jarvis), true) => Line::styled(
            "J-A-R-V-I-S! J-A-R-V-I-S!",
            Style::new().fg(theme::JARVIS).bold(),
        ),
        (Some(Side::Crab), true) => Line::styled(
            "CLACK CLACK! CLACK CLACK!",
            Style::new().fg(theme::CRAB).bold(),
        ),
        (Some(s), false) => Line::styled(format!("You back {}.", side_name(s)), theme::value()),
        (None, _) => Line::styled("Pick a side: J for JARVIS, C for the crab.", theme::dim()),
    };
    let mut lines = vec![
        chant,
        Line::styled("Cheering never rigs the fight.", theme::faint()),
    ];
    let (field, j, c) = DOSSIER[(b.clock / 4.0) as usize % DOSSIER.len()];
    lines.push(Line::from(vec![
        Span::styled(format!("{field}: "), theme::dim()),
        Span::styled(j, Style::new().fg(theme::JARVIS)),
        Span::styled(" vs ", theme::faint()),
        Span::styled(c, Style::new().fg(theme::CRAB)),
    ]));
    f.render_widget(
        Paragraph::new(lines).wrap(ratatui::widgets::Wrap { trim: true }),
        inner,
    );
}

fn render_hints(f: &mut Frame, area: Rect, b: &Battle) {
    let pause = if b.paused { " resume " } else { " pause " };
    let rematch = if matches!(b.phase, Phase::Victory(_)) {
        (" Enter/R ", " rematch ")
    } else {
        (" R ", " restart ")
    };
    let spans = vec![
        Span::styled(" Space ", theme::key()),
        Span::styled(pause, theme::dim()),
        Span::styled(rematch.0, theme::key()),
        Span::styled(rematch.1, theme::dim()),
        Span::styled(" J/О/← ", theme::key()),
        Span::styled(" JARVIS ", theme::dim()),
        Span::styled(" C/С/→ ", theme::key()),
        Span::styled(" crab ", theme::dim()),
        Span::styled(" Esc ", theme::key()),
        Span::styled(" exit", theme::dim()),
    ];
    f.render_widget(
        Paragraph::new(Line::from(spans)).alignment(Alignment::Center),
        area,
    );
}

fn render_pause(f: &mut Frame, arena: Rect) {
    let rect = super::widgets::centered(arena, 34, 3);
    f.render_widget(Clear, rect);
    f.render_widget(
        Paragraph::new("⏸  PAUSED — Space to resume")
            .alignment(Alignment::Center)
            .style(Style::new().fg(theme::AMBER).bg(theme::BG).bold())
            .block(Block::bordered().border_style(Style::new().fg(theme::AMBER))),
        rect,
    );
}
