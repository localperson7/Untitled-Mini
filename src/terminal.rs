//! Terminal setup/teardown and signal handling.
//!
//! The terminal is restored on normal exit, on error, on panic (hook) and on
//! SIGTERM/SIGHUP/SIGINT (the loop sees the flag and exits cleanly).

use std::io::{self, Stdout, stdout};
use std::sync::atomic::{AtomicBool, Ordering};

use crossterm::event::{DisableBracketedPaste, EnableBracketedPaste};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

pub type Term = Terminal<CrosstermBackend<Stdout>>;

static STOP: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn on_signal(_: libc::c_int) {
    // Only an atomic store: async-signal-safe.
    STOP.store(true, Ordering::SeqCst);
}

#[cfg(unix)]
pub fn install_signal_handlers() {
    for sig in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT] {
        // SAFETY: the handler only performs an atomic store, which is
        // async-signal-safe; `signal` itself has no memory-safety concerns.
        unsafe {
            libc::signal(sig, on_signal as *const () as libc::sighandler_t);
        }
    }
}

#[cfg(not(unix))]
pub fn install_signal_handlers() {}

pub fn stop_requested() -> bool {
    STOP.load(Ordering::SeqCst)
}

pub fn setup() -> io::Result<Term> {
    enable_raw_mode()?;
    if let Err(e) = execute!(stdout(), EnterAlternateScreen) {
        restore();
        return Err(e);
    }
    // Older Windows consoles can reject bracketed paste; the UI remains usable.
    let _ = execute!(stdout(), EnableBracketedPaste);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore();
        previous(info);
    }));
    let result = Terminal::new(CrosstermBackend::new(stdout())).and_then(|mut term| {
        term.clear()?;
        Ok(term)
    });
    if result.is_err() {
        restore();
    }
    result
}

/// Best-effort restore; safe to call more than once.
pub fn restore() {
    let _ = disable_raw_mode();
    // Failure to disable an optional feature must not prevent restoration.
    let _ = execute!(stdout(), DisableBracketedPaste);
    let _ = execute!(stdout(), LeaveAlternateScreen, crossterm::cursor::Show);
}
