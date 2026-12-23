//! Regression tests for keyboard routing (v0.1 bugs reported by the owner).

use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use super::*;
use crate::battle::{Phase, Side};
use crate::ollama::{LoadedModel, Model};

fn app(hub: usize) -> App {
    let mut a = App::new(hub);
    a.confirm_guard = Duration::ZERO;
    a
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn press(a: &mut App, code: KeyCode) -> Effect {
    a.handle_key(key(code))
}

fn ch(a: &mut App, c: char) -> Effect {
    let mods = if c.is_uppercase() {
        KeyModifiers::SHIFT
    } else {
        KeyModifiers::NONE
    };
    a.handle_key(KeyEvent::new(KeyCode::Char(c), mods))
}

fn type_str(a: &mut App, s: &str) {
    for c in s.chars() {
        ch(a, c);
    }
}

fn online(names: &[&str], loaded: &[&str]) -> Report {
    Report {
        status: Status::Online {
            version: "1".into(),
            models: names
                .iter()
                .map(|n| Model {
                    name: (*n).into(),
                    size: 0,
                    modified_at: String::new(),
                    details: None,
                })
                .collect(),
            loaded: loaded
                .iter()
                .map(|n| LoadedModel {
                    name: (*n).into(),
                    size_vram: 0,
                })
                .collect(),
        },
        at: Instant::now(),
        latency: Duration::ZERO,
    }
}

fn open_launch_confirm(a: &mut App) {
    ch(a, '3');
    assert_eq!(a.screen, Screen::Hub);
    press(a, KeyCode::Enter);
    assert_eq!(a.modal, Some(Modal::Confirm(Confirm::Launch(0))));
}

// ── Confirmation dialog ────────────────────────────────────────────────

#[test]
fn y_confirms_launch_in_every_form() {
    // Latin, Shift/Caps, and the Y key while the Russian layout is active.
    for c in ['y', 'Y', 'н', 'Н'] {
        let mut a = app(2);
        open_launch_confirm(&mut a);
        assert!(matches!(ch(&mut a, c), Effect::Launch(0)), "key {c:?}");
        assert_eq!(a.modal, None);
    }
}

#[test]
fn c_cancels_launch_in_every_form() {
    for c in ['c', 'C', 'с', 'С', 'n', 'N', 'т'] {
        let mut a = app(2);
        open_launch_confirm(&mut a);
        assert!(matches!(ch(&mut a, c), Effect::None), "key {c:?}");
        assert_eq!(a.modal, None, "key {c:?} must close the dialog");
    }
}

#[test]
fn confirmation_letters_and_escape_work_immediately() {
    for (code, confirms) in [
        (KeyCode::Char('Н'), true),
        (KeyCode::Char('С'), false),
        (KeyCode::Esc, false),
    ] {
        let mut a = app(1);
        a.confirm_guard = Duration::from_secs(30);
        open_launch_confirm(&mut a);
        assert_eq!(matches!(press(&mut a, code), Effect::Launch(0)), confirms);
        assert_eq!(a.modal, None);
    }
}

#[test]
fn enter_confirms_and_escape_cancels() {
    let mut a = app(1);
    open_launch_confirm(&mut a);
    assert!(matches!(press(&mut a, KeyCode::Enter), Effect::Launch(0)));
    open_launch_confirm(&mut a);
    assert!(matches!(press(&mut a, KeyCode::Esc), Effect::None));
    assert_eq!(a.modal, None);
}

#[test]
fn unrelated_keys_keep_dialog_open() {
    let mut a = app(1);
    open_launch_confirm(&mut a);
    for c in ['x', 'q', '1', ' '] {
        assert!(matches!(ch(&mut a, c), Effect::None));
    }
    assert!(a.modal.is_some(), "q must not quit or cancel silently");
}

#[test]
fn stop_dialog_uses_same_keys() {
    let mut a = app(2);
    ch(&mut a, '3');
    press(&mut a, KeyCode::Right);
    ch(&mut a, 's');
    assert_eq!(a.modal, Some(Modal::Confirm(Confirm::Stop(1))));
    assert!(matches!(ch(&mut a, 'Y'), Effect::Stop(1)));
}

#[test]
fn held_enter_cannot_open_and_confirm() {
    let mut a = App::new(1); // real guard window
    ch(&mut a, '3');
    press(&mut a, KeyCode::Enter);
    // Auto-repeat arriving immediately after opening is ignored.
    assert!(matches!(press(&mut a, KeyCode::Enter), Effect::None));
    let mut repeat = key(KeyCode::Enter);
    repeat.kind = KeyEventKind::Repeat;
    a.confirm_guard = Duration::ZERO;
    assert!(matches!(a.handle_key(repeat), Effect::None));
    assert!(a.modal.is_some());
    assert!(matches!(ch(&mut a, 'y'), Effect::Launch(0)));
}

#[test]
fn key_release_events_are_ignored() {
    let mut a = app(1);
    let mut q = key(KeyCode::Char('q'));
    q.kind = KeyEventKind::Release;
    assert!(matches!(a.handle_key(q), Effect::None));
}

#[test]
fn hub_does_not_open_dialog_without_entries() {
    let mut a = app(0);
    ch(&mut a, '3');
    press(&mut a, KeyCode::Enter);
    assert_eq!(a.modal, None);
}

// ── Easter egg ─────────────────────────────────────────────────────────

fn enter_battle(a: &mut App) {
    type_str(a, "jarvis");
    assert_eq!(a.screen, Screen::Battle);
}

#[test]
fn secret_word_works_on_both_layouts() {
    let mut a = app(1);
    enter_battle(&mut a);
    let mut b = app(1);
    type_str(&mut b, "офкмшы"); // "jarvis" typed with the ru layout active
    assert_eq!(b.screen, Screen::Battle);
}

#[test]
fn konami_code_opens_battle() {
    let mut a = app(1);
    for code in [
        KeyCode::Up,
        KeyCode::Up,
        KeyCode::Down,
        KeyCode::Down,
        KeyCode::Left,
        KeyCode::Right,
        KeyCode::Left,
        KeyCode::Right,
        KeyCode::Char('b'),
        KeyCode::Char('a'),
    ] {
        press(&mut a, code);
    }
    assert_eq!(a.screen, Screen::Battle);
}

#[test]
fn j_and_c_pick_sides_in_every_form() {
    for (c, side) in [
        ('j', Side::Jarvis),
        ('J', Side::Jarvis),
        ('о', Side::Jarvis),
        ('c', Side::Crab),
        ('C', Side::Crab),
        ('с', Side::Crab),
    ] {
        let mut a = app(1);
        enter_battle(&mut a);
        ch(&mut a, c);
        assert_eq!(a.battle.support, Some(side), "key {c:?}");
        let toast = a.toast.as_ref().unwrap().text.clone();
        assert!(toast.contains("You back"), "visible confirmation for {c:?}");
    }
}

#[test]
fn arrows_pick_sides_in_battle() {
    let mut a = app(1);
    enter_battle(&mut a);
    press(&mut a, KeyCode::Left);
    assert_eq!(a.battle.support, Some(Side::Jarvis));
    press(&mut a, KeyCode::Right);
    assert_eq!(a.battle.support, Some(Side::Crab));
}

#[test]
fn battle_advances_without_key_presses() {
    let mut a = app(1);
    enter_battle(&mut a);
    for _ in 0..(30 * 12) {
        a.update(Duration::from_millis(33));
    }
    assert!(a.battle.round >= 2, "round {}", a.battle.round);
}

#[test]
fn space_pauses_and_resumes_r_restarts_esc_leaves() {
    let mut a = app(1);
    ch(&mut a, '2');
    enter_battle(&mut a);
    for _ in 0..200 {
        a.update(Duration::from_millis(33));
    }
    ch(&mut a, ' ');
    assert!(a.battle.paused);
    let clock = a.battle.clock;
    a.update(Duration::from_millis(500));
    assert_eq!(a.battle.clock, clock);
    // Auto-repeat of Space must not toggle again.
    let mut held = key(KeyCode::Char(' '));
    held.kind = KeyEventKind::Repeat;
    a.handle_key(held);
    assert!(a.battle.paused);
    ch(&mut a, ' ');
    assert!(!a.battle.paused);

    ch(&mut a, 'R');
    assert_eq!(a.battle.round, 0);
    assert_eq!(a.battle.phase, Phase::Intro);

    press(&mut a, KeyCode::Esc);
    assert_eq!(a.screen, Screen::Chat, "returns where the code was typed");
}

#[test]
fn battle_screen_is_hidden_from_tabs() {
    assert!(!Screen::TABS.contains(&Screen::Battle));
}

// ── Chat focus ─────────────────────────────────────────────────────────

fn chat_ready() -> App {
    let mut a = app(2);
    a.set_ollama(online(
        &["gemma3:4b", "qwen2.5-coder:7b"],
        &["qwen2.5-coder:7b"],
    ));
    ch(&mut a, '2');
    a
}

#[test]
fn loaded_model_is_preselected() {
    let a = chat_ready();
    assert_eq!(a.chat_model.as_deref(), Some("qwen2.5-coder:7b"));
    assert_eq!(a.model_sel, 1);
}

#[test]
fn typing_never_triggers_global_shortcuts() {
    let mut a = chat_ready();
    press(&mut a, KeyCode::Enter); // focus input
    assert!(a.typing);
    let sentence = "q? 1 2 3 jarvis r s n p Привет, мир";
    for c in sentence.chars() {
        assert!(matches!(ch(&mut a, c), Effect::None), "key {c:?}");
    }
    assert_eq!(a.screen, Screen::Chat);
    assert_eq!(a.modal, None);
    assert_eq!(a.input.text(), sentence);
    // Tab inside the input leaves the field instead of switching screens.
    press(&mut a, KeyCode::Tab);
    assert!(!a.typing);
    assert_eq!(a.screen, Screen::Chat);
}

#[test]
fn enter_sends_and_builds_request() {
    let mut a = chat_ready();
    press(&mut a, KeyCode::Enter);
    type_str(&mut a, "Hello there");
    let Effect::SendChat(req) = press(&mut a, KeyCode::Enter) else {
        panic!("expected SendChat");
    };
    assert_eq!(req.model, "qwen2.5-coder:7b");
    assert_eq!(req.messages.last().unwrap().content, "Hello there");
    assert!(a.input.text().is_empty());
    assert!(a.chat.is_generating());
    // A second Enter while answering does not send again.
    type_str(&mut a, "more");
    assert!(matches!(press(&mut a, KeyCode::Enter), Effect::None));
    // Esc stops the generation but keeps the focus in the input.
    press(&mut a, KeyCode::Esc);
    assert!(!a.chat.is_generating());
    assert!(a.typing);
    press(&mut a, KeyCode::Esc);
    assert!(!a.typing);
}

#[test]
fn enter_on_model_list_switches_model() {
    let mut a = chat_ready();
    press(&mut a, KeyCode::Up);
    press(&mut a, KeyCode::Enter);
    assert_eq!(a.chat_model.as_deref(), Some("gemma3:4b"));
    assert!(a.typing);
}

#[test]
fn offline_send_shows_friendly_error() {
    let mut a = app(1);
    ch(&mut a, '2');
    press(&mut a, KeyCode::Enter);
    type_str(&mut a, "hi");
    assert!(matches!(press(&mut a, KeyCode::Enter), Effect::None));
    assert_eq!(a.toast.as_ref().unwrap().kind, ToastKind::Error);
    assert_eq!(a.input.text(), "hi", "text is kept for a retry");
}

#[test]
fn oversized_russian_draft_can_be_edited_for_retry() {
    let mut a = chat_ready();
    press(&mut a, KeyCode::Enter);
    let limit = crate::chat::MAX_PROMPT_BYTES;
    let draft = "я".repeat(limit / 2 + 1);
    a.handle_paste(&draft);
    assert!(matches!(press(&mut a, KeyCode::Enter), Effect::None));
    assert_eq!(a.input.text(), draft);
    assert!(a.chat.entries.is_empty());
    assert!(a.toast.as_ref().unwrap().text.contains("bytes"));
    press(&mut a, KeyCode::Backspace);
    let Effect::SendChat(req) = press(&mut a, KeyCode::Enter) else {
        panic!("expected edited draft to be sent");
    };
    assert_eq!(req.messages.last().unwrap().content.len(), limit);
}

#[test]
fn paste_only_lands_in_focused_input() {
    let mut a = chat_ready();
    a.handle_paste("ignored");
    assert!(a.input.text().is_empty());
    press(&mut a, KeyCode::Enter);
    a.handle_paste("line one\nline two");
    assert_eq!(a.input.text(), "line one line two");
}

#[test]
fn ctrl_c_quits_even_while_typing() {
    let mut a = chat_ready();
    press(&mut a, KeyCode::Enter);
    let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert!(matches!(a.handle_key(ctrl_c), Effect::Quit));
}

#[test]
fn chat_scroll_keys() {
    let mut a = chat_ready();
    press(&mut a, KeyCode::PageUp);
    assert_eq!(a.chat_scroll, 10);
    press(&mut a, KeyCode::End);
    assert_eq!(a.chat_scroll, 0);
}

// ── Navigation ─────────────────────────────────────────────────────────

#[test]
fn number_keys_and_tab_navigate_on_both_layouts() {
    let mut a = app(2);
    ch(&mut a, '3');
    assert_eq!(a.screen, Screen::Hub);
    press(&mut a, KeyCode::Tab);
    assert_eq!(a.screen, Screen::Dashboard);
    press(&mut a, KeyCode::BackTab);
    assert_eq!(a.screen, Screen::Hub);
    assert!(matches!(ch(&mut a, 'й'), Effect::Quit), "q on ru layout");
}

#[test]
fn hub_grid_arrows_move_by_row_and_column() {
    let mut a = app(7);
    a.term_width = 100; // 3 columns
    ch(&mut a, '3');
    press(&mut a, KeyCode::Right);
    assert_eq!(a.hub_sel, 1);
    press(&mut a, KeyCode::Down);
    assert_eq!(a.hub_sel, 4);
    press(&mut a, KeyCode::Down);
    assert_eq!(a.hub_sel, 6, "clamps to the last tile");
    press(&mut a, KeyCode::Up);
    assert_eq!(a.hub_sel, 3);
    ch(&mut a, 'h');
    assert_eq!(a.hub_sel, 2);
    press(&mut a, KeyCode::Home);
    assert_eq!(a.hub_sel, 0);
}

#[test]
fn help_closes_on_any_key() {
    let mut a = app(0);
    ch(&mut a, '?');
    assert_eq!(a.modal, Some(Modal::Help));
    ch(&mut a, 'x');
    assert_eq!(a.modal, None);
}

#[test]
fn dashboard_pause_toggle() {
    let mut a = app(0);
    ch(&mut a, 'P');
    assert!(a.paused);
    ch(&mut a, 'з'); // p on ru layout
    assert!(!a.paused);
}
