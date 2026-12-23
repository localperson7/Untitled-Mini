//! Project Claw & Order 2.0 — an automated JARVIS vs OpenClaw battle.
//!
//! Pure simulation driven by `update(dt)`: no threads, no sleeping, no I/O.
//! The renderer reads the public state; tests drive it with fixed seeds.

pub mod font;

use std::collections::VecDeque;

pub use crate::easter_egg::Speaker as Side;

pub const MAX_HP: i32 = 100;
pub const INTRO_LEN: f32 = 2.4;
pub const ACTION_LEN: f32 = 1.8;
pub const WINDUP_END: f32 = 0.35;
pub const IMPACT_AT: f32 = 0.95;
pub const INTERLUDE_LEN: f32 = 2.2;
pub const FLOATER_LIFE: f32 = 1.4;
/// Big frame gaps (suspended terminal, slow redraw) never skip whole moves.
const MAX_DT: f32 = 0.1;
const MAX_HEALS: u8 = 2;
const OVERTIME_ROUND: u32 = 10;
const LOG_LEN: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveStyle {
    Beam,
    Projectile,
    Melee,
    Taunt,
    Heal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Repulsor,
    Unibeam,
    Sarcasm,
    Firmware,
    ClawSnap,
    TideSlam,
    Bubbles,
    MoltShield,
}

impl Move {
    pub fn name(self) -> &'static str {
        match self {
            Move::Repulsor => "Repulsor Blast",
            Move::Unibeam => "Unibeam",
            Move::Sarcasm => "Weaponised Sarcasm",
            Move::Firmware => "Emergency Firmware Update",
            Move::ClawSnap => "Claw Snap",
            Move::TideSlam => "Tide Pool Slam",
            Move::Bubbles => "Bubble Barrage",
            Move::MoltShield => "Molt Shield",
        }
    }

    pub fn style(self) -> MoveStyle {
        match self {
            Move::Unibeam => MoveStyle::Beam,
            Move::Repulsor | Move::Bubbles => MoveStyle::Projectile,
            Move::ClawSnap | Move::TideSlam => MoveStyle::Melee,
            Move::Sarcasm => MoveStyle::Taunt,
            Move::Firmware | Move::MoltShield => MoveStyle::Heal,
        }
    }

    /// Sound effect shown on impact.
    pub fn impact_word(self) -> &'static str {
        match self {
            Move::Repulsor => "ZZAP!",
            Move::Unibeam => "KA-BOOM!",
            Move::Sarcasm => "OOF.",
            Move::ClawSnap => "SNIP!",
            Move::TideSlam => "SPLASH!",
            Move::Bubbles => "BLUB BLUB!",
            Move::Firmware | Move::MoltShield => "+HP",
        }
    }

    /// Damage (or heal) range and miss chance in percent.
    /// The two move sets mirror each other, so the fight is fair.
    fn stats(self) -> (i32, i32, u64) {
        match self {
            Move::Repulsor | Move::ClawSnap => (8, 14, 12),
            Move::Sarcasm | Move::Bubbles => (5, 10, 0),
            Move::Unibeam | Move::TideSlam => (15, 23, 25),
            Move::Firmware | Move::MoltShield => (10, 16, 0),
        }
    }

    /// (move, weight) choices for an attack.
    fn attacks(side: Side) -> [(Move, u64); 3] {
        match side {
            Side::Jarvis => [
                (Move::Repulsor, 45),
                (Move::Sarcasm, 30),
                (Move::Unibeam, 25),
            ],
            Side::Crab => [
                (Move::ClawSnap, 45),
                (Move::Bubbles, 30),
                (Move::TideSlam, 25),
            ],
        }
    }

    fn heal(side: Side) -> Move {
        match side {
            Side::Jarvis => Move::Firmware,
            Side::Crab => Move::MoltShield,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Hit { dmg: i32, crit: bool },
    Miss,
    Heal(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Action {
    pub attacker: Side,
    pub mv: Move,
    pub outcome: Outcome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Intro,
    Action(Action),
    Interlude,
    Victory(Side),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloatKind {
    Damage,
    Crit,
    Miss,
    Heal,
    Cheer,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Floater {
    pub text: String,
    pub side: Side,
    pub age: f32,
    pub kind: FloatKind,
}

pub fn other(side: Side) -> Side {
    match side {
        Side::Jarvis => Side::Crab,
        Side::Crab => Side::Jarvis,
    }
}

fn idx(side: Side) -> usize {
    match side {
        Side::Jarvis => 0,
        Side::Crab => 1,
    }
}

pub fn side_name(side: Side) -> &'static str {
    match side {
        Side::Jarvis => "JARVIS",
        Side::Crab => "OPENCLAW",
    }
}

/// xorshift64* — small, fast, good enough for a crab fight.
#[derive(Debug, Clone)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed ^ 0x9E37_79B9_7F4A_7C15 | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }

    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + self.below((hi - lo + 1) as u64) as i32
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

#[derive(Debug, Clone)]
pub struct Battle {
    pub phase: Phase,
    /// Seconds spent in the current phase.
    pub t: f32,
    /// Total running time, for idle animations.
    pub clock: f32,
    hp: [i32; 2],
    heals: [u8; 2],
    pub round: u32,
    acted: u8,
    pub paused: bool,
    pub support: Option<Side>,
    /// Remaining seconds of the crowd-cheer effect.
    pub cheer: f32,
    pub log: VecDeque<String>,
    pub floaters: Vec<Floater>,
    pub banter: usize,
    applied: bool,
    rng: Rng,
}

impl Battle {
    pub fn new(seed: u64) -> Self {
        let mut b = Self {
            phase: Phase::Intro,
            t: 0.0,
            clock: 0.0,
            hp: [MAX_HP; 2],
            heals: [0; 2],
            round: 0,
            acted: 0,
            paused: false,
            support: None,
            cheer: 0.0,
            log: VecDeque::new(),
            floaters: Vec::new(),
            banter: 0,
            applied: false,
            rng: Rng::new(seed),
        };
        b.push_log("Systems online. Claws sharpened. Spectators seated.".into());
        b
    }

    /// Fresh battle with a new seed; the chosen side stays chosen.
    pub fn restart(&mut self, seed: u64) {
        let support = self.support;
        *self = Battle::new(seed);
        self.support = support;
    }

    pub fn hp(&self, side: Side) -> i32 {
        self.hp[idx(side)]
    }

    #[cfg(test)]
    pub fn winner(&self) -> Option<Side> {
        match self.phase {
            Phase::Victory(w) => Some(w),
            _ => None,
        }
    }

    pub fn toggle_pause(&mut self) -> bool {
        self.paused = !self.paused;
        self.paused
    }

    /// Picks a side to cheer for. Purely presentational: it never touches the RNG.
    pub fn set_support(&mut self, side: Side) {
        self.support = Some(side);
        self.cheer = 1.5;
        self.floaters.push(Floater {
            text: match side {
                Side::Jarvis => "★ GO JARVIS ★".into(),
                Side::Crab => "♥ CLACK CLACK ♥".into(),
            },
            side,
            age: 0.0,
            kind: FloatKind::Cheer,
        });
    }

    pub fn update(&mut self, dt: f32) {
        if self.paused {
            return;
        }
        let dt = dt.clamp(0.0, MAX_DT);
        self.clock += dt;
        self.t += dt;
        self.cheer = (self.cheer - dt).max(0.0);
        for f in &mut self.floaters {
            f.age += dt;
        }
        self.floaters.retain(|f| f.age < FLOATER_LIFE);

        match self.phase {
            Phase::Intro if self.t >= INTRO_LEN => self.start_round(),
            Phase::Action(action) => {
                if !self.applied && self.t >= IMPACT_AT {
                    self.applied = true;
                    self.apply(action);
                }
                if self.t >= ACTION_LEN {
                    self.after_action(action);
                }
            }
            Phase::Interlude if self.t >= INTERLUDE_LEN => self.start_round(),
            _ => {}
        }
    }

    /// Whether the current action has already landed.
    pub fn impact_done(&self) -> bool {
        self.applied
    }

    fn start_round(&mut self) {
        self.round += 1;
        self.acted = 0;
        if self.round == OVERTIME_ROUND {
            self.push_log("⚠ OVERTIME — all damage ×1.5".into());
        }
        let first = if self.rng.chance(50) {
            Side::Jarvis
        } else {
            Side::Crab
        };
        self.begin_action(first);
    }

    fn begin_action(&mut self, attacker: Side) {
        let action = self.choose(attacker);
        self.phase = Phase::Action(action);
        self.t = 0.0;
        self.applied = false;
    }

    fn choose(&mut self, side: Side) -> Action {
        let i = idx(side);
        if self.hp[i] < 45 && self.heals[i] < MAX_HEALS && self.rng.chance(30) {
            self.heals[i] += 1;
            let mv = Move::heal(side);
            let (lo, hi, _) = mv.stats();
            return Action {
                attacker: side,
                mv,
                outcome: Outcome::Heal(self.rng.range(lo, hi)),
            };
        }
        let options = Move::attacks(side);
        let total: u64 = options.iter().map(|(_, w)| w).sum();
        let mut roll = self.rng.below(total);
        let mut mv = options[0].0;
        for (m, w) in options {
            if roll < w {
                mv = m;
                break;
            }
            roll -= w;
        }
        let (lo, hi, miss) = mv.stats();
        let outcome = if self.rng.chance(miss) {
            Outcome::Miss
        } else {
            let mut dmg = self.rng.range(lo, hi) as f32;
            let crit = self.rng.chance(15);
            if crit {
                dmg *= 1.6;
            }
            if self.round >= OVERTIME_ROUND {
                dmg *= 1.5;
            }
            Outcome::Hit {
                dmg: dmg.round() as i32,
                crit,
            }
        };
        Action {
            attacker: side,
            mv,
            outcome,
        }
    }

    fn apply(&mut self, a: Action) {
        let target = other(a.attacker);
        let who = side_name(a.attacker);
        let (text, side, kind, log) = match a.outcome {
            Outcome::Hit { dmg, crit } => {
                let t = idx(target);
                self.hp[t] = (self.hp[t] - dmg).max(0);
                let crit_txt = if crit { " CRITICAL!" } else { "" };
                (
                    if crit {
                        format!("CRIT -{dmg}")
                    } else {
                        format!("-{dmg}")
                    },
                    target,
                    if crit {
                        FloatKind::Crit
                    } else {
                        FloatKind::Damage
                    },
                    format!(
                        "R{} {who} ▸ {} — {dmg} dmg{crit_txt}",
                        self.round,
                        a.mv.name()
                    ),
                )
            }
            Outcome::Miss => (
                "MISS".into(),
                target,
                FloatKind::Miss,
                format!(
                    "R{} {who} ▸ {} — dodged by {}!",
                    self.round,
                    a.mv.name(),
                    side_name(target)
                ),
            ),
            Outcome::Heal(h) => {
                let i = idx(a.attacker);
                self.hp[i] = (self.hp[i] + h).min(MAX_HP);
                (
                    format!("+{h}"),
                    a.attacker,
                    FloatKind::Heal,
                    format!("R{} {who} ▸ {} — +{h} HP", self.round, a.mv.name()),
                )
            }
        };
        self.floaters.push(Floater {
            text,
            side,
            age: 0.0,
            kind,
        });
        self.push_log(log);
    }

    fn after_action(&mut self, a: Action) {
        for side in [Side::Jarvis, Side::Crab] {
            if self.hp(side) == 0 {
                let winner = other(side);
                self.phase = Phase::Victory(winner);
                self.t = 0.0;
                self.push_log(format!(
                    "★ {} WINS after {} rounds ★",
                    side_name(winner),
                    self.round
                ));
                return;
            }
        }
        self.acted += 1;
        if self.acted == 1 {
            self.begin_action(other(a.attacker));
        } else {
            self.phase = Phase::Interlude;
            self.t = 0.0;
            self.banter = self.rng.below(crate::easter_egg::BANTER.len() as u64) as usize;
        }
    }

    fn push_log(&mut self, line: String) {
        self.log.push_back(line);
        while self.log.len() > LOG_LEN {
            self.log.pop_front();
        }
    }
}

/// Seed from the wall clock; only used for fresh, non-test battles.
pub fn time_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0x5EED, |d| d.as_nanos() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_to_end(b: &mut Battle) -> f32 {
        let mut elapsed = 0.0;
        while b.winner().is_none() {
            b.update(1.0 / 30.0);
            elapsed += 1.0 / 30.0;
            assert!(elapsed < 600.0, "battle never ended");
        }
        elapsed
    }

    #[test]
    fn battle_progresses_automatically_to_a_winner() {
        let mut b = Battle::new(7);
        let secs = run_to_end(&mut b);
        assert!(b.round >= 2, "too short: {} rounds", b.round);
        assert!(secs > INTRO_LEN + ACTION_LEN);
        let w = b.winner().unwrap();
        assert_eq!(b.hp(other(w)), 0);
        assert!(b.hp(w) > 0);
        assert!(b.log.back().unwrap().contains("WINS"));
    }

    #[test]
    fn outcomes_are_random_but_reproducible() {
        let mut jarvis = 0;
        for seed in 0..200 {
            let mut a = Battle::new(seed);
            let mut b = Battle::new(seed);
            run_to_end(&mut a);
            run_to_end(&mut b);
            assert_eq!(a.winner(), b.winner());
            assert_eq!(a.round, b.round);
            if a.winner() == Some(Side::Jarvis) {
                jarvis += 1;
            }
        }
        // Mirrored move sets: both sides must win a fair share.
        assert!((60..=140).contains(&jarvis), "JARVIS won {jarvis}/200");
    }

    #[test]
    fn support_does_not_rig_the_outcome() {
        for seed in 0..50 {
            let mut neutral = Battle::new(seed);
            let mut fan = Battle::new(seed);
            fan.set_support(Side::Crab);
            run_to_end(&mut neutral);
            run_to_end(&mut fan);
            assert_eq!(neutral.winner(), fan.winner());
            assert_eq!(fan.support, Some(Side::Crab));
        }
    }

    #[test]
    fn pause_freezes_time_and_resume_continues() {
        let mut b = Battle::new(1);
        b.update(0.05);
        assert!(b.toggle_pause());
        let (t, clock) = (b.t, b.clock);
        for _ in 0..100 {
            b.update(0.05);
        }
        assert_eq!((b.t, b.clock), (t, clock));
        assert!(!b.toggle_pause());
        b.update(0.05);
        assert!(b.clock > clock);
    }

    #[test]
    fn restart_resets_but_keeps_support() {
        let mut b = Battle::new(3);
        b.set_support(Side::Jarvis);
        run_to_end(&mut b);
        b.restart(4);
        assert_eq!(b.phase, Phase::Intro);
        assert_eq!(b.round, 0);
        assert_eq!(b.hp(Side::Jarvis), MAX_HP);
        assert_eq!(b.hp(Side::Crab), MAX_HP);
        assert_eq!(b.support, Some(Side::Jarvis));
    }

    #[test]
    fn huge_frame_gap_does_not_skip_the_fight() {
        let mut b = Battle::new(9);
        b.update(1000.0);
        assert_eq!(b.phase, Phase::Intro);
    }

    #[test]
    fn rounds_have_two_actions_then_interlude() {
        let mut b = Battle::new(11);
        let mut saw_interlude = false;
        let mut attackers = Vec::new();
        while !saw_interlude && b.winner().is_none() {
            if let Phase::Action(a) = b.phase
                && attackers.last() != Some(&a.attacker)
            {
                attackers.push(a.attacker);
            }
            saw_interlude = b.phase == Phase::Interlude;
            b.update(0.05);
        }
        assert!(saw_interlude);
        assert_eq!(attackers.len(), 2);
        assert_ne!(attackers[0], attackers[1]);
    }

    #[test]
    fn impact_spawns_floater() {
        let mut b = Battle::new(5);
        while !matches!(b.phase, Phase::Action(_)) || !b.impact_done() {
            b.update(0.05);
        }
        assert!(!b.floaters.is_empty());
    }
}
