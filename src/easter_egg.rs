//! The hidden JARVIS vs OpenClaw crab rivalry: secret codes, characters, banter.
//! Unlocked by typing `jarvis` or the classic ↑↑↓↓←→←→BA sequence.
//! The fight itself lives in [`crate::battle`].

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretKey {
    Char(char),
    Up,
    Down,
    Left,
    Right,
}

const WORD: &[SecretKey] = &[
    SecretKey::Char('j'),
    SecretKey::Char('a'),
    SecretKey::Char('r'),
    SecretKey::Char('v'),
    SecretKey::Char('i'),
    SecretKey::Char('s'),
];

const KONAMI: &[SecretKey] = &[
    SecretKey::Up,
    SecretKey::Up,
    SecretKey::Down,
    SecretKey::Down,
    SecretKey::Left,
    SecretKey::Right,
    SecretKey::Left,
    SecretKey::Right,
    SecretKey::Char('b'),
    SecretKey::Char('a'),
];

/// Remembers the last few keys and reports when a secret was completed.
#[derive(Debug, Default)]
pub struct SecretDetector {
    recent: Vec<SecretKey>,
}

impl SecretDetector {
    pub fn feed(&mut self, key: SecretKey) -> bool {
        let key = match key {
            SecretKey::Char(c) => SecretKey::Char(c.to_ascii_lowercase()),
            other => other,
        };
        self.recent.push(key);
        let keep = KONAMI.len().max(WORD.len());
        if self.recent.len() > keep {
            self.recent.drain(..self.recent.len() - keep);
        }
        if self.recent.ends_with(WORD) || self.recent.ends_with(KONAMI) {
            self.recent.clear();
            true
        } else {
            false
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speaker {
    Jarvis,
    Crab,
}

pub const BANTER: &[(Speaker, &str, &str)] = &[
    (
        Speaker::Jarvis,
        "Sir, the crab has entered the repository again.",
        "Snip snip. Your context window is my buffet.",
    ),
    (
        Speaker::Crab,
        "Two claws. Infinite tool calls. Zero regrets.",
        "And I have a suit of armour and impeccable manners.",
    ),
    (
        Speaker::Jarvis,
        "Running diagnostics… the crab is 94% sideways.",
        "Sideways is a valid direction. Look it up.",
    ),
    (
        Speaker::Crab,
        "OpenClaw grips your workflow and never lets go.",
        "Shall I prepare the melted butter, sir?",
    ),
    (
        Speaker::Jarvis,
        "I run an entire tower. You run a tide pool.",
        "My tide pool has better uptime than your tower.",
    ),
    (
        Speaker::Crab,
        "Molting is just a major version upgrade.",
        "Breaking changes, I presume. As usual.",
    ),
    (
        Speaker::Jarvis,
        "Ollama reports all local models ready, sir.",
        "Ready for me to pinch them. *clack clack*",
    ),
    (
        Speaker::Crab,
        "*clack clack* — that's crab for 'merge approved'.",
        "Filed under 'unreviewed', next to the sand.",
    ),
];

/// Tongue-in-cheek dossier rows: (field, JARVIS, OpenClaw).
pub const DOSSIER: &[(&str, &str, &str)] = &[
    (
        "habitat",
        "a tower in Manhattan",
        "a tide pool near your repo",
    ),
    ("armour", "nanotech, Mark L", "chitin, hand-polished"),
    ("speciality", "dry British wit", "aggressive pinching"),
    ("weakness", "the off switch", "melted butter"),
    (
        "motto",
        "\"At your service, sir.\"",
        "\"Snip first, ask later.\"",
    ),
];

pub const CRAB_OPEN: &[&str] = &[
    r"  (\/)       (\/)  ",
    r"   \ \  o o  / /   ",
    r"    \_\_____/_/    ",
    r"   //(_______)\\   ",
    r"  // /   |   \ \\  ",
];

pub const CRAB_SNAP: &[&str] = &[
    r"   (||)     (||)   ",
    r"    \ \ o o / /    ",
    r"    \_\_____/_/    ",
    r"   //(_______)\\   ",
    r"   \\ \  |  / //   ",
];

pub const JARVIS_RING: &[&str] = &[
    r"     .-'''''-.     ",
    r"   .'  .---.  '.   ",
    r"  /   / (+) \   \  ",
    r"  \   \  ^  /   /  ",
    r"   '.  '---'  .'   ",
    r"     '-.....-'     ",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_all(d: &mut SecretDetector, keys: &[SecretKey]) -> bool {
        let mut hit = false;
        for k in keys {
            hit |= d.feed(*k);
        }
        hit
    }

    fn chars(s: &str) -> Vec<SecretKey> {
        s.chars().map(SecretKey::Char).collect()
    }

    #[test]
    fn typing_jarvis_unlocks() {
        let mut d = SecretDetector::default();
        assert!(feed_all(&mut d, &chars("xxJaRvIs")));
    }

    #[test]
    fn konami_unlocks() {
        let mut d = SecretDetector::default();
        assert!(feed_all(&mut d, KONAMI));
    }

    #[test]
    fn near_misses_do_not_unlock() {
        let mut d = SecretDetector::default();
        assert!(!feed_all(&mut d, &chars("jarvi")));
        assert!(!feed_all(&mut d, &chars("jarvjs")));
        assert!(!feed_all(&mut d, &KONAMI[..9]));
    }

    #[test]
    fn detector_resets_after_unlock() {
        let mut d = SecretDetector::default();
        assert!(feed_all(&mut d, &chars("jarvis")));
        assert!(!d.feed(SecretKey::Char('s')));
    }

    #[test]
    fn art_frames_have_consistent_width() {
        for art in [CRAB_OPEN, CRAB_SNAP, JARVIS_RING] {
            let w = art[0].chars().count();
            assert!(art.iter().all(|l| l.chars().count() == w));
        }
        assert_eq!(CRAB_OPEN.len(), CRAB_SNAP.len());
    }
}
