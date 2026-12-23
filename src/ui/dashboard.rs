//! Dashboard: compact, content-sized cards with live graphs.
//!
//! Card heights come from their content, never from "half the screen". Spare
//! height goes to the activity graphs, so there are no big empty boxes.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Sparkline};

use super::View;
use super::widgets::{label_value, level_char, meter, or_na, panel};
use crate::format;
use crate::metrics::{GpuInfo, History, Snapshot};
use crate::ollama::Status;
use crate::theme;

const CORE_CELL: usize = 6;
const MAX_CORE_ROWS: usize = 3;
const MAX_DISKS: usize = 4;
const ACTIVITY_MAX: u16 = 14;
const GRAPH_ROWS: u16 = 3;

/// Wide layouts get a third column with system info.
pub fn is_wide(width: u16) -> bool {
    width >= 110
}

fn core_rows(cores: usize, inner_w: u16) -> usize {
    let per_row = (inner_w as usize / CORE_CELL).max(1);
    cores.div_ceil(per_row).clamp(1, MAX_CORE_ROWS)
}

pub fn render(f: &mut Frame, area: Rect, v: &View) {
    let s = &v.metrics.snapshot;
    let wide = is_wide(area.width);
    let half_inner = (area.width / 2).saturating_sub(4);

    // Content rows + border + a fixed-height graph.
    let cpu_rows = 2 + core_rows(s.per_core.len(), half_inner) as u16;
    let gpu_rows = 3 * s.gpus.len().max(1) as u16;
    let top_min = 2 + cpu_rows.max(gpu_rows) + GRAPH_ROWS;
    let disk_rows = s.disks.len().clamp(1, MAX_DISKS) as u16;
    let mid_h = 2 + if wide { 5 } else { 3u16.max(disk_rows + 1) };

    let spare = area.height.saturating_sub(top_min + mid_h);
    let (top_h, activity_h) = if spare >= 5 {
        let act = spare.min(ACTIVITY_MAX);
        (top_min + spare - act, act)
    } else {
        (top_min + spare, 0)
    };
    let [top, mid, bottom] = Layout::vertical([
        Constraint::Length(top_h),
        Constraint::Length(mid_h),
        Constraint::Length(activity_h),
    ])
    .areas(area);

    let [cpu, gpu] = Layout::horizontal([Constraint::Fill(1), Constraint::Fill(1)]).areas(top);
    render_cpu(f, cpu, v);
    render_gpu(f, gpu, v);

    if wide {
        let [mem, disks, sys] = Layout::horizontal([Constraint::Fill(1); 3]).areas(mid);
        render_memory(f, mem, v);
        render_disks(f, disks, s);
        render_system(f, sys, v);
    } else {
        let [mem, disks] = Layout::horizontal([Constraint::Fill(1); 2]).areas(mid);
        render_memory(f, mem, v);
        render_disks(f, disks, s);
    }
    if activity_h > 0 {
        render_activity(f, bottom, v);
    }
}

/// Smallest of 10/25/50/100 % that fits the peak, so quiet systems still
/// show a readable graph. The scale is always labelled.
pub fn graph_scale(peak: u64) -> u64 {
    [10, 25, 50, 100]
        .into_iter()
        .find(|s| peak <= *s)
        .unwrap_or(100)
}

fn spark(f: &mut Frame, area: Rect, history: &History, color: Color) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let data = history.tail(area.width as usize);
    let scale = graph_scale(data.iter().copied().max().unwrap_or(0));
    // Faint baseline so an idle graph still reads as a graph.
    let base: String = "▁".repeat(area.width as usize);
    f.buffer_mut()
        .set_string(area.x, area.bottom() - 1, base, theme::faint());
    // Newest sample sits at the right edge, like any system monitor.
    let w = (data.len() as u16).min(area.width);
    let plot = Rect::new(area.right() - w, area.y, w, area.height);
    f.render_widget(
        Sparkline::default()
            .data(&data)
            .max(scale)
            .style(Style::new().fg(color)),
        plot,
    );
    if area.height >= 2 && area.width > 12 {
        let label = format!("0–{scale}%");
        let x = area.right() - label.chars().count() as u16;
        f.buffer_mut().set_string(x, area.y, label, theme::faint());
    }
}

fn render_cpu(f: &mut Frame, area: Rect, v: &View) {
    let s = &v.metrics.snapshot;
    let brand = short_brand(&v.metrics.host.cpu_brand);
    let title = if brand.is_empty() {
        "Processor".to_string()
    } else {
        format!("Processor · {brand}")
    };
    let block = panel(&title);
    let inner = block.inner(area);
    f.render_widget(block, area);

    let rows = core_rows(s.per_core.len(), inner.width);
    let clock = if s.cpu_freq_mhz > 0 {
        format!("{:.2} GHz", s.cpu_freq_mhz as f64 / 1000.0)
    } else {
        "N/A".into()
    };
    let mut lines = vec![
        if s.per_core.is_empty() {
            label_value("usage", "N/A")
        } else {
            meter(
                "usage",
                s.cpu_pct,
                "",
                inner.width,
                theme::load_color(s.cpu_pct),
            )
        },
        Line::from(vec![
            Span::styled("clock ", theme::dim()),
            Span::styled(clock, theme::value()),
            Span::styled("  temp ", theme::dim()),
            Span::styled(
                or_na(s.cpu_temp_c, |t| format!("{t:.0}°C")),
                Style::new()
                    .fg(s.cpu_temp_c.map_or(theme::DIM, theme::temp_color))
                    .bold(),
            ),
            Span::styled("  load ", theme::dim()),
            Span::styled(
                s.load_avg.map_or_else(
                    || "N/A".into(),
                    |l| format!("{:.2} {:.2} {:.2}", l[0], l[1], l[2]),
                ),
                theme::value(),
            ),
        ]),
    ];
    let per_row = (inner.width as usize / CORE_CELL).max(1);
    for chunk in s.per_core.chunks(per_row).take(rows) {
        let mut spans = Vec::new();
        for pct in chunk {
            let color = theme::load_color(*pct);
            spans.push(Span::styled(
                level_char(*pct).to_string(),
                Style::new().fg(color),
            ));
            spans.push(Span::styled(format!("{pct:>3.0}% "), theme::dim()));
        }
        lines.push(Line::from(spans));
    }
    let text_h = lines.len() as u16;
    let [text, chart] =
        Layout::vertical([Constraint::Length(text_h), Constraint::Fill(1)]).areas(inner);
    f.render_widget(Paragraph::new(lines), text);
    spark(f, chart, &v.metrics.cpu_history, theme::ACCENT);
}

/// "AMD Ryzen 7 9800X3D 8-Core Processor" → "Ryzen 7 9800X3D".
fn short_brand(brand: &str) -> String {
    brand
        .split_whitespace()
        .filter(|w| {
            !matches!(*w, "AMD" | "Intel(R)" | "Processor" | "CPU") && !w.ends_with("-Core")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn gpu_lines(g: &GpuInfo, width: u16) -> Vec<Line<'static>> {
    let name = g.name.strip_prefix(g.vendor).unwrap_or(&g.name).trim();
    let compact = width < 40;
    let mut facts = vec![or_na(g.temp_c, |t| format!("{t:.0}°C"))];
    if g.vendor == "NVIDIA" || g.power_w.is_some() {
        let unit = if compact { "W" } else { " W" };
        facts.push(or_na(g.power_w, |p| format!("{p:.0}{unit}")));
    }
    if let Some(fan) = g.fan_pct {
        facts.push(format!("fan {fan}%"));
    }
    let facts = facts.join(if compact { " " } else { " · " });
    let gap = if compact { " " } else { "  " };
    let name_w =
        (width as usize).saturating_sub(facts.chars().count() + g.vendor.len() + 1 + gap.len());
    let name = if name.chars().count() > name_w {
        name.strip_prefix("GeForce ").unwrap_or(name)
    } else {
        name
    };
    let temp_color = g.temp_c.map_or(theme::DIM, theme::temp_color);

    let mut out = vec![Line::from(vec![
        Span::styled(
            format!("{} ", g.vendor),
            Style::new().fg(theme::VIOLET).bold(),
        ),
        Span::styled(format::truncate(name, name_w), theme::value()),
        Span::raw(gap),
        Span::styled(facts, Style::new().fg(temp_color)),
    ])];
    out.push(match g.util_pct {
        Some(u) => {
            let clock = g
                .clock_mhz
                .map(|mhz| format!("{:.2} GHz", f64::from(mhz) / 1000.0))
                .unwrap_or_default();
            meter("load", u, &clock, width, theme::load_color(u))
        }
        None => label_value("load", "N/A"),
    });
    out.push(match (g.vram_used, g.vram_total) {
        (Some(used), Some(total)) if total > 0 => {
            let pct = format::percent(used, total);
            let detail = format!("{}/{}", format::bytes(used), format::bytes(total));
            meter("vram", pct, &detail, width, theme::load_color(pct))
        }
        _ => label_value("vram", "N/A"),
    });
    out
}

fn render_gpu(f: &mut Frame, area: Rect, v: &View) {
    let gpus = &v.metrics.snapshot.gpus;
    let title = match gpus.len() {
        0 => "Graphics".to_string(),
        1 => "Graphics · 1 GPU".to_string(),
        n => format!("Graphics · {n} GPUs"),
    };
    let block = panel(&title);
    let inner = block.inner(area);
    f.render_widget(block, area);

    if gpus.is_empty() {
        f.render_widget(
            Paragraph::new(vec![
                Line::styled("No GPU telemetry available (N/A).", theme::dim()),
                Line::styled("NVIDIA needs the driver's NVML library;", theme::faint()),
                Line::styled(
                    if cfg!(target_os = "linux") {
                        "AMD is read from /sys/class/drm."
                    } else {
                        "Other GPU sensors may not be available."
                    },
                    theme::faint(),
                ),
            ]),
            inner,
        );
        return;
    }
    let lines: Vec<Line> = gpus
        .iter()
        .flat_map(|g| gpu_lines(g, inner.width))
        .collect();
    let text_h = (lines.len() as u16).min(inner.height);
    let [text, chart] =
        Layout::vertical([Constraint::Length(text_h), Constraint::Fill(1)]).areas(inner);
    f.render_widget(Paragraph::new(lines), text);
    spark(f, chart, &v.metrics.gpu_history, theme::VIOLET);
}

fn render_memory(f: &mut Frame, area: Rect, v: &View) {
    let s = &v.metrics.snapshot;
    let block = panel("Memory");
    let inner = block.inner(area);
    f.render_widget(block, area);
    if s.mem_total == 0 {
        f.render_widget(Paragraph::new("Memory telemetry unavailable (N/A)."), inner);
        return;
    }
    let pct = format::percent(s.mem_used, s.mem_total);
    let mut lines = vec![
        meter(
            "RAM",
            pct,
            &format::bytes(s.mem_used),
            inner.width,
            theme::load_color(pct),
        ),
        Line::from(vec![
            Span::styled(format!("{:<6}", "avail"), theme::dim()),
            Span::styled(
                format::bytes(s.mem_available),
                Style::new().fg(theme::OK).bold(),
            ),
            Span::styled(" of ", theme::dim()),
            Span::styled(format::bytes(s.mem_total), theme::value()),
        ]),
    ];
    if s.swap_total > 0 {
        let sp = format::percent(s.swap_used, s.swap_total);
        lines.push(meter(
            "swap",
            sp,
            &format::bytes(s.swap_used),
            inner.width,
            theme::load_color(sp),
        ));
    } else {
        lines.push(label_value("swap", "none"));
    }
    let text_h = (lines.len() as u16).min(inner.height);
    let [text, chart] =
        Layout::vertical([Constraint::Length(text_h), Constraint::Fill(1)]).areas(inner);
    f.render_widget(Paragraph::new(lines), text);
    spark(f, chart, &v.metrics.mem_history, theme::AMBER);
}

/// Short label for a mount point: `/`, `boot`, `Trans…`.
fn mount_label(mount: &str) -> String {
    if mount == "/" {
        return "/".into();
    }
    let last = mount
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(mount);
    format::truncate(last, 6)
}

fn render_disks(f: &mut Frame, area: Rect, s: &Snapshot) {
    let block = panel("Storage");
    let inner = block.inner(area);
    f.render_widget(block, area);
    if s.disks.is_empty() {
        f.render_widget(
            Paragraph::new("No disks reported (N/A).").style(theme::dim()),
            inner,
        );
        return;
    }
    let room = inner.height as usize;
    let show_total = room > s.disks.len();
    let mut lines: Vec<Line> = s
        .disks
        .iter()
        .take(room)
        .map(|d| {
            let pct = format::percent(d.used(), d.total);
            meter(
                &mount_label(&d.mount),
                pct,
                &format!("{} free", format::bytes(d.available)),
                inner.width,
                theme::load_color(pct),
            )
        })
        .collect();
    if show_total {
        let total: u64 = s.disks.iter().map(|d| d.total).sum();
        let free: u64 = s.disks.iter().map(|d| d.available).sum();
        lines.push(Line::from(vec![
            Span::styled(format!("{:<6}", "total"), theme::dim()),
            Span::styled(format::bytes(total), theme::value()),
            Span::styled(" · ", theme::faint()),
            Span::styled(format::bytes(free), Style::new().fg(theme::OK).bold()),
            Span::styled(" free", theme::dim()),
        ]));
    }
    f.render_widget(Paragraph::new(lines), inner);
}

fn render_system(f: &mut Frame, area: Rect, v: &View) {
    let block = panel("System");
    let inner = block.inner(area);
    f.render_widget(block, area);
    let host = &v.metrics.host;
    let (dot, ollama) = match &v.app.ollama {
        Status::Online { models, .. } => (
            Span::styled("● ", Style::new().fg(theme::OK)),
            format!(
                "online · {} model{}",
                models.len(),
                if models.len() == 1 { "" } else { "s" }
            ),
        ),
        Status::Offline(_) => (
            Span::styled("● ", Style::new().fg(theme::CRIT)),
            "offline".into(),
        ),
        Status::Checking => (
            Span::styled("◌ ", Style::new().fg(theme::AMBER)),
            "checking…".into(),
        ),
    };
    let w = (inner.width as usize).saturating_sub(9);
    let running = v.launches.running_count();
    let lines = vec![
        label_value("host", format::truncate(&host.hostname, w)),
        label_value("os", format::truncate(&host.os, w)),
        label_value("kernel", format::truncate(&host.kernel, w)),
        Line::from(vec![
            Span::styled(format!("{:<9}", "ollama"), theme::dim()),
            dot,
            Span::raw(ollama),
        ]),
        label_value(
            "apps",
            if running == 0 {
                "none launched from Hub".to_string()
            } else {
                format!("{running} running from Hub")
            },
        ),
    ];
    f.render_widget(Paragraph::new(lines), inner);
}

fn render_activity(f: &mut Frame, area: Rect, v: &View) {
    let block = panel("Activity");
    let inner = block.inner(area);
    f.render_widget(block, area);
    let m = v.metrics;
    let s = &m.snapshot;
    let gpu_now = s.gpus.iter().filter_map(|g| g.util_pct).reduce(f64::max);
    let series: [(&str, &History, Color, Option<f64>); 3] = [
        (
            "CPU",
            &m.cpu_history,
            theme::ACCENT,
            (!s.per_core.is_empty()).then_some(s.cpu_pct),
        ),
        ("GPU", &m.gpu_history, theme::VIOLET, gpu_now),
        (
            "RAM",
            &m.mem_history,
            theme::AMBER,
            (s.mem_total > 0).then(|| format::percent(s.mem_used, s.mem_total)),
        ),
    ];
    let cols = Layout::horizontal([Constraint::Fill(1); 3])
        .spacing(2)
        .split(inner);
    for ((label, hist, color, now), col) in series.into_iter().zip(cols.iter()) {
        let [head, chart] =
            Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(*col);
        let window = hist.tail(col.width as usize);
        let peak = window.iter().copied().max().unwrap_or(0);
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(format!("{label} "), Style::new().fg(color).bold()),
                Span::styled(
                    now.map_or_else(|| "N/A".to_owned(), |n| format!("{n:.0}%")),
                    theme::value(),
                ),
                Span::styled(
                    if now.is_some() {
                        format!("  peak {peak}%")
                    } else {
                        String::new()
                    },
                    theme::dim(),
                ),
                Span::styled(format!("  last {}s", window.len()), theme::faint()),
            ])),
            head,
        );
        if now.is_some() {
            spark(f, chart, hist, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_scale_picks_smallest_fit() {
        assert_eq!(graph_scale(0), 10);
        assert_eq!(graph_scale(10), 10);
        assert_eq!(graph_scale(11), 25);
        assert_eq!(graph_scale(70), 100);
        assert_eq!(graph_scale(250), 100);
    }

    #[test]
    fn short_brand_drops_noise() {
        assert_eq!(
            short_brand("AMD Ryzen 7 9800X3D 8-Core Processor"),
            "Ryzen 7 9800X3D"
        );
    }

    #[test]
    fn mount_labels_are_short() {
        assert_eq!(mount_label("/"), "/");
        assert_eq!(mount_label("/boot"), "boot");
        assert_eq!(mount_label("/run/media/user/Transcend"), "Trans…");
    }

    #[test]
    fn core_rows_are_capped() {
        assert_eq!(core_rows(16, 56), 2);
        assert_eq!(core_rows(16, 36), 3);
        assert_eq!(core_rows(64, 36), MAX_CORE_ROWS);
        assert_eq!(core_rows(0, 36), 1);
    }

    #[test]
    fn missing_gpu_sensors_show_na() {
        let g = GpuInfo {
            name: "Radeon (card1)".into(),
            vendor: "AMD",
            util_pct: None,
            vram_used: None,
            vram_total: None,
            temp_c: None,
            power_w: None,
            fan_pct: None,
            clock_mhz: None,
        };
        let text: String = gpu_lines(&g, 50)
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect();
        assert!(text.contains("N/A"));
        assert!(!text.contains("0%"), "no invented zero readings: {text}");
    }

    #[test]
    fn compact_gpu_heading_keeps_the_model_and_sensor_values() {
        let g = GpuInfo {
            name: "NVIDIA GeForce RTX 5070 Ti".into(),
            vendor: "NVIDIA",
            util_pct: None,
            vram_used: None,
            vram_total: None,
            temp_c: Some(45.0),
            power_w: Some(152.0),
            fan_pct: Some(42),
            clock_mhz: None,
        };
        let lines = gpu_lines(&g, 36);
        assert_eq!(lines[0].to_string(), "NVIDIA RTX 5070 Ti 45°C 152W fan 42%");
        assert_eq!(lines[0].width(), 36);
    }
}
