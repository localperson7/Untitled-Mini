//! A tiny 5-row block font for dramatic banners.

const HEIGHT: usize = 5;

fn glyph(c: char) -> Option<[&'static str; HEIGHT]> {
    Some(match c.to_ascii_uppercase() {
        'A' => [" █ ", "█ █", "███", "█ █", "█ █"],
        'C' => [" ██", "█  ", "█  ", "█  ", " ██"],
        'E' => ["███", "█  ", "██ ", "█  ", "███"],
        'F' => ["███", "█  ", "██ ", "█  ", "█  "],
        'G' => [" ██", "█  ", "█ █", "█ █", " ██"],
        'H' => ["█ █", "█ █", "███", "█ █", "█ █"],
        'I' => ["███", " █ ", " █ ", " █ ", "███"],
        'J' => ["  █", "  █", "  █", "█ █", " █ "],
        'L' => ["█  ", "█  ", "█  ", "█  ", "███"],
        'N' => ["█  █", "██ █", "█ ██", "█  █", "█  █"],
        'O' => [" █ ", "█ █", "█ █", "█ █", " █ "],
        'P' => ["██ ", "█ █", "██ ", "█  ", "█  "],
        'R' => ["██ ", "█ █", "██ ", "█ █", "█ █"],
        'S' => [" ██", "█  ", " █ ", "  █", "██ "],
        'T' => ["███", " █ ", " █ ", " █ ", " █ "],
        'V' => ["█ █", "█ █", "█ █", "█ █", " █ "],
        'W' => ["█   █", "█   █", "█ █ █", "█ █ █", " █ █ "],
        '!' => ["█", "█", "█", " ", "█"],
        '1' => [" █ ", "██ ", " █ ", " █ ", "███"],
        '2' => ["██ ", "  █", " █ ", "█  ", "███"],
        '3' => ["██ ", "  █", " █ ", "  █", "██ "],
        ' ' => ["  ", "  ", "  ", "  ", "  "],
        _ => return None,
    })
}

/// Renders `text` as five lines of block letters. Unknown characters are skipped.
pub fn banner(text: &str) -> Vec<String> {
    let mut rows = vec![String::new(); HEIGHT];
    let mut first = true;
    for g in text.chars().filter_map(glyph) {
        for (row, part) in rows.iter_mut().zip(g) {
            if !first {
                row.push(' ');
            }
            row.push_str(part);
        }
        first = false;
    }
    rows
}

pub fn banner_width(text: &str) -> usize {
    banner(text).first().map_or(0, |r| r.chars().count())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_has_equal_width() {
        for text in ["JARVIS WINS!", "OPENCLAW WINS!", "FIGHT!", "3", "2", "1"] {
            let rows = banner(text);
            assert_eq!(rows.len(), HEIGHT);
            let w = rows[0].chars().count();
            assert!(w > 0, "{text}");
            assert!(rows.iter().all(|r| r.chars().count() == w), "{text}");
        }
    }

    #[test]
    fn banners_fit_an_80_column_terminal() {
        assert!(banner_width("OPENCLAW WINS!") <= 76);
    }

    #[test]
    fn all_glyph_rows_are_consistent() {
        for c in "ACEFGHIJLNOPRSTVW!123 ".chars() {
            let g = glyph(c).unwrap();
            let w = g[0].chars().count();
            assert!(g.iter().all(|r| r.chars().count() == w), "{c}");
        }
    }
}
