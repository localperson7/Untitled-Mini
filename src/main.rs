//! NEXUS Mini Edition — a native Rust terminal command center.

mod app;
mod battle;
mod chat;
mod config;
mod easter_egg;
mod format;
mod input;
mod launcher;
mod metrics;
mod ollama;
mod setup;
mod terminal;
mod theme;
mod ui;

use std::io::{self, IsTerminal};
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event};

use app::{App, Effect, ToastKind};
use chat::{StreamEvent, StreamKind};
use launcher::{LaunchManager, LaunchOutcome};
use metrics::Collector;

const METRICS_EVERY: Duration = Duration::from_secs(1);

const HELP: &str = concat!(
    "NEXUS Mini Edition v",
    env!("CARGO_PKG_VERSION"),
    " — native terminal command center

USAGE:
    nexus-mini            start the interactive dashboard
    nexus-mini --help     show this text
    nexus-mini --version  show the version

SCREENS:
    1 Dashboard   live CPU / GPU / RAM / disk telemetry
    2 AI Chat     streaming chat with your local Ollama (127.0.0.1:11434)
    3 Apps        launch JNE, CubeLab and detected apps (always asks first)

CONFIG (optional):
    ~/.config/nexus-mini/config.toml — see config.example.toml

Inside the app press ? for keyboard help, q to quit."
);

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("-h" | "--help") => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Some("-V" | "--version") => {
            println!("nexus-mini {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some(other) => {
            eprintln!("nexus-mini: unknown option '{other}'. Try --help.");
            return ExitCode::from(2);
        }
        None => {}
    }

    if !io::stdout().is_terminal() || !io::stdin().is_terminal() {
        eprintln!("nexus-mini: needs an interactive terminal (stdin/stdout are not a TTY).");
        return ExitCode::from(1);
    }

    let env = config::Env::from_process();
    let cfg = config::load(&env);
    let state_dir = config::state_dir(&env.home);
    let log_dir = state_dir.join("logs");

    terminal::install_signal_handlers();
    let mut term = match terminal::setup() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("nexus-mini: could not prepare the terminal: {e}");
            return ExitCode::from(1);
        }
    };
    let result = run(&mut term, &cfg, log_dir);
    terminal::restore();

    match result {
        Ok(still_running) => {
            println!("◆ NEXUS Mini closed. Terminal restored.");
            if !still_running.is_empty() {
                println!(
                    "  Still running (started from the Hub): {}",
                    still_running.join(", ")
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("nexus-mini: stopped because of an error: {e}");
            eprintln!("The terminal has been restored. If it looks odd, run `reset`.");
            ExitCode::from(1)
        }
    }
}

/// Runs the UI loop. Returns names of launched apps that are still running.
fn run(
    term: &mut terminal::Term,
    cfg: &config::Config,
    log_dir: std::path::PathBuf,
) -> io::Result<Vec<String>> {
    let mut metrics = Collector::new().map_err(io::Error::other)?;
    let mut launches = LaunchManager::new(cfg.launchers.clone(), log_dir.clone());
    let monitor = ollama::Monitor::spawn(cfg.ollama_url.clone());
    let (chat_tx, chat_rx) = mpsc::channel::<StreamEvent>();
    let mut app = App::new(launches.specs().len());
    let state_dir = log_dir.parent().unwrap_or(&log_dir);
    let path_var = std::env::var("PATH").unwrap_or_default();
    if !state_dir.join("ai-setup-seen-v03").exists() {
        if let Some(model) = setup::run(term, &monitor, state_dir, &path_var)? {
            app.chat_model = Some(model);
            app.go(app::Screen::Chat);
            app.typing = true;
        }
        monitor.request_refresh();
    }

    match &cfg.warning {
        Some(w) => app.notify(
            ToastKind::Error,
            format!("{w} ({}) — using defaults", cfg.path.display()),
        ),
        None => app.notify(
            ToastKind::Info,
            "Welcome to NEXUS Mini v0.3. Press ? for keys, q to quit.",
        ),
    }

    let config_path = cfg.path.display().to_string();
    let log_dir_text = log_dir.display().to_string();
    metrics.refresh();
    let mut last_frame = Instant::now();
    let mut last_metrics = Instant::now();

    'main: loop {
        if terminal::stop_requested() {
            break;
        }
        app.term_width = term.size()?.width;
        let mut chat_scroll = None;
        term.draw(|f| {
            chat_scroll = ui::draw(
                f,
                &ui::View {
                    app: &app,
                    metrics: &metrics,
                    launches: &launches,
                    ollama_url: &monitor.base_url,
                    config_path: &config_path,
                    log_dir: &log_dir_text,
                },
            );
        })?;
        if let Some(scroll) = chat_scroll {
            app.chat_scroll = scroll;
        }

        // Sleep until input arrives or the next frame is due; then drain
        // every queued event so fast typing never lags behind.
        if event::poll(app.frame_interval())? {
            loop {
                match event::read()? {
                    Event::Key(key)
                        if key.code == crossterm::event::KeyCode::F(2)
                            && key.kind == crossterm::event::KeyEventKind::Press
                            && app.modal.is_none()
                            && !app.typing =>
                    {
                        if let Some(model) = setup::run(term, &monitor, state_dir, &path_var)? {
                            app.chat_model = Some(model);
                            app.go(app::Screen::Chat);
                            app.typing = true;
                        }
                        monitor.request_refresh();
                    }
                    Event::Key(key) => match app.handle_key(key) {
                        Effect::None => {}
                        Effect::Quit => break 'main,
                        Effect::RefreshOllama => monitor.request_refresh(),
                        Effect::Launch(i) => launch(&mut app, &mut launches, i),
                        Effect::Stop(i) => match launches.stop(i) {
                            Ok(msg) => app.notify(ToastKind::Success, msg),
                            Err(msg) => app.notify(ToastKind::Error, msg),
                        },
                        Effect::SendChat(req) => {
                            let id = req.id;
                            if let Err(e) =
                                chat::stream::spawn(monitor.base_url.clone(), req, chat_tx.clone())
                            {
                                app.chat.apply(StreamEvent {
                                    id,
                                    kind: StreamKind::Failed(format!("Could not start chat: {e}")),
                                });
                            }
                        }
                    },
                    Event::Paste(text) => app.handle_paste(&text),
                    _ => {}
                }
                if !event::poll(Duration::ZERO)? {
                    break;
                }
            }
        }

        let now = Instant::now();
        app.update(now - last_frame);
        last_frame = now;
        launches.poll();
        while let Ok(ev) = chat_rx.try_recv() {
            if !app
                .chat
                .active
                .as_ref()
                .is_some_and(|active| active.id == ev.id)
            {
                continue;
            }
            let finished = matches!(ev.kind, StreamKind::Done { .. } | StreamKind::Failed(_));
            app.chat.apply(ev);
            if finished {
                monitor.request_refresh(); // the model may now be in VRAM
            }
        }
        if let Some(report) = monitor.try_latest() {
            app.set_ollama(report);
        }
        if !app.paused && last_metrics.elapsed() >= METRICS_EVERY {
            last_metrics = Instant::now();
            metrics.refresh();
        }
    }

    app.chat.stop();
    Ok((0..launches.specs().len())
        .filter(|&i| launches.is_running(i))
        .map(|i| launches.specs()[i].name.clone())
        .collect())
}

fn launch(app: &mut App, launches: &mut LaunchManager, index: usize) {
    let name = launches.specs()[index].name.clone();
    match launches.launch(index) {
        Ok(LaunchOutcome::Started { pid, log }) => {
            let file = log.file_name().unwrap_or(log.as_os_str()).to_string_lossy();
            app.notify(
                ToastKind::Success,
                format!("{name} started (pid {pid}) · log: {file}"),
            );
        }
        Ok(LaunchOutcome::OpenedExisting(url)) => app.notify(
            ToastKind::Success,
            format!("{name} is already serving — opened {url}"),
        ),
        Err(msg) => app.notify(ToastKind::Error, msg),
    }
}
