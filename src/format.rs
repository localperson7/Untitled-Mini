//! Small, pure formatting helpers shared by the UI.

/// Formats a byte count using binary units (KiB, MiB, GiB, TiB).
pub fn bytes(value: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut size = value as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{value} B")
    } else if size >= 100.0 {
        format!("{size:.0} {}", UNITS[unit])
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

/// Formats a duration in seconds as a compact uptime string, e.g. `2d 03h 14m`.
pub fn uptime(seconds: u64) -> String {
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3_600;
    let minutes = (seconds % 3_600) / 60;
    if days > 0 {
        format!("{days}d {hours:02}h {minutes:02}m")
    } else if hours > 0 {
        format!("{hours}h {minutes:02}m")
    } else {
        format!("{minutes}m {:02}s", seconds % 60)
    }
}

/// Ratio `part / whole` as a percentage clamped to `0..=100`.
pub fn percent(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64 * 100.0).clamp(0.0, 100.0)
    }
}

/// Builds a text bar such as `██████░░░░` for a percentage and width.
pub fn bar(pct: f64, width: usize) -> (String, String) {
    let filled = ((pct.clamp(0.0, 100.0) / 100.0) * width as f64).round() as usize;
    let filled = filled.min(width);
    ("█".repeat(filled), "░".repeat(width - filled))
}

/// Shortens `text` to at most `max` characters, adding an ellipsis.
pub fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut out: String = text.chars().take(max - 1).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_with_binary_units() {
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(1536), "1.5 KiB");
        assert_eq!(bytes(32 * 1024 * 1024 * 1024), "32.0 GiB");
        assert_eq!(bytes(500 * 1024 * 1024 * 1024), "500 GiB");
    }

    #[test]
    fn formats_uptime_by_magnitude() {
        assert_eq!(uptime(42), "0m 42s");
        assert_eq!(uptime(3_725), "1h 02m");
        assert_eq!(uptime(2 * 86_400 + 3 * 3_600 + 14 * 60), "2d 03h 14m");
    }

    #[test]
    fn percent_is_clamped_and_safe_for_zero() {
        assert_eq!(percent(1, 0), 0.0);
        assert_eq!(percent(50, 200), 25.0);
        assert_eq!(percent(300, 200), 100.0);
    }

    #[test]
    fn bar_always_fills_exact_width() {
        for pct in [-5.0, 0.0, 33.3, 50.0, 99.9, 100.0, 150.0] {
            let (on, off) = bar(pct, 10);
            assert_eq!(on.chars().count() + off.chars().count(), 10);
        }
        assert_eq!(bar(50.0, 10).0.chars().count(), 5);
    }

    #[test]
    fn truncate_respects_char_boundaries() {
        assert_eq!(truncate("короткий", 20), "короткий");
        assert_eq!(truncate("абвгдеёж", 4), "абв…");
        assert_eq!(truncate("abc", 0), "");
    }
}
