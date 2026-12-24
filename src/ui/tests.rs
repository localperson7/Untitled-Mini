use std::path::PathBuf;
use std::time::{Duration, Instant};

use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::*;
use crate::battle::Side;
use crate::chat::{StreamEvent, StreamKind};
use crate::launcher::LauncherSpec;
use crate::ollama::{Model, Report, Status};

fn launches() -> LaunchManager {
    let mut a = LauncherSpec::new("demo", "Demo", PathBuf::from("/nonexistent/demo"));
    a.description = "test app".into();
    let b = LauncherSpec::new("true", "True", PathBuf::from("/usr/bin/true"));
    LaunchManager::new(vec![a, b], PathBuf::from("/tmp"))
}

fn render_text(app: &App, w: u16, h: u16) -> String {
    let metrics = Collector::new().unwrap();
    let launches = launches();
    let view = View {
        app,
        metrics: &metrics,
        launches: &launches,
        ollama_url: "http://127.0.0.1:11434",
        config_path: "~/.config/nexus-mini/config.toml",
        log_dir: "/tmp",
    };
    let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
    term.draw(|f| {
        draw(f, &view);
    })
    .unwrap();
    let buf = term.backend().buffer().clone();
    (0..h)
        .map(|y| {
            (0..w)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect::<String>()
                + "\n"
        })
        .collect()
}

fn online_app() -> App {
    let mut app = App::new(2);
    app.set_ollama(Report {
        status: Status::Online {
            version: "0.40".into(),
            models: vec![Model {
                name: "qwen2.5-coder:7b".into(),
                size: 4_700_000_000,
                modified_at: String::new(),
                details: None,
            }],
            loaded: vec![],
        },
        at: Instant::now(),
        latency: Duration::from_millis(2),
    });
    app
}

const SIZES: [(u16, u16); 3] = [(80, 24), (120, 35), (200, 60)];

#[test]
fn every_screen_renders_at_every_size() {
    let mut app = online_app();
    for screen in [Screen::Dashboard, Screen::Chat, Screen::Hub, Screen::Battle] {
        app.screen = screen;
        for (w, h) in SIZES {
            let text = render_text(&app, w, h);
            assert!(text.contains("Untitled"), "{screen:?} at {w}x{h}");
        }
    }
}

#[test]
fn battle_renders_through_a_whole_fight() {
    let mut app = online_app();
    app.screen = Screen::Battle;
    app.battle = crate::battle::Battle::new(42);
    app.battle.set_support(Side::Crab);
    let mut frames = 0;
    while app.battle.winner().is_none() {
        app.battle.update(0.1);
        frames += 1;
        if frames % 7 == 0 {
            for (w, h) in SIZES {
                render_text(&app, w, h);
            }
        }
        assert!(frames < 10_000);
    }
    let text = render_text(&app, 120, 35);
    assert!(text.contains("█"), "victory banner drawn");
    app.battle.paused = true;
    assert!(render_text(&app, 120, 35).contains("PAUSED"));
}

#[test]
fn chat_transcript_and_input_render() {
    let mut app = online_app();
    app.screen = Screen::Chat;
    app.typing = true;
    let req = app
        .chat
        .begin("qwen2.5-coder:7b", "Привет! Как дела?")
        .unwrap();
    app.chat.apply(StreamEvent {
        id: req.id,
        kind: StreamKind::Chunk("Hello! ```rust\nfn main() {}\n``` done".into()),
    });
    app.input.insert_str("next question");
    for (w, h) in SIZES {
        let text = render_text(&app, w, h);
        assert!(text.contains("Привет"), "{w}x{h}");
        assert!(text.contains("next question"), "{w}x{h}");
        assert!(text.contains("generating"), "{w}x{h}");
    }
}

#[test]
fn confirm_dialog_advertises_real_keys() {
    let mut app = online_app();
    app.screen = Screen::Hub;
    app.modal = Some(Modal::Confirm(Confirm::Launch(0)));
    let text = render_text(&app, 100, 30);
    assert!(text.contains(" Y "));
    assert!(text.contains(" C "));
    assert!(text.contains("Cancel"));
    assert!(text.contains("This will run"));
}

#[test]
fn hints_match_mode() {
    let mut app = online_app();
    app.screen = Screen::Chat;
    assert!(
        hint_pairs(&app)
            .iter()
            .any(|(_, l)| l.contains("use model"))
    );
    app.typing = true;
    assert!(hint_pairs(&app).iter().any(|(_, l)| *l == "send"));
    app.modal = Some(Modal::Confirm(Confirm::Stop(0)));
    assert!(hint_pairs(&app).iter().any(|(k, _)| k.contains('Y')));
}

#[test]
fn tiny_terminal_shows_resize_hint() {
    let app = App::new(0);
    assert!(render_text(&app, 40, 10).contains("resize"));
}

#[test]
fn help_renders() {
    let mut app = App::new(0);
    app.modal = Some(Modal::Help);
    assert!(render_text(&app, 100, 30).contains("KEYBOARD"));
}

#[test]
fn clock_has_fixed_shape() {
    let c = local_clock();
    assert_eq!(c.len(), 8);
    assert_eq!(&c[2..3], ":");
}

/// Manual preview with live data: `cargo test preview -- --ignored --nocapture`.
/// Optional env: PREVIEW_SIZE=120x35, PREVIEW_SCREEN=dashboard|chat|hub|battle.
#[test]
#[ignore = "prints live screens for manual inspection"]
fn preview_live_screens() {
    let env = crate::config::Env::from_process();
    let cfg = crate::config::load(&env);
    let mut metrics = Collector::new().unwrap();
    std::thread::sleep(Duration::from_millis(400));
    metrics.refresh();
    let launches = LaunchManager::new(cfg.launchers.clone(), "/tmp".into());
    let monitor = crate::ollama::Monitor::spawn(cfg.ollama_url.clone());
    let mut app = App::new(launches.specs().len());
    std::thread::sleep(Duration::from_millis(800));
    if let Some(r) = monitor.try_latest() {
        app.set_ollama(r);
    }
    let (w, h) = std::env::var("PREVIEW_SIZE")
        .ok()
        .and_then(|s| {
            let (a, b) = s.split_once('x')?;
            Some((a.parse().ok()?, b.parse().ok()?))
        })
        .unwrap_or((120, 35));
    let only = std::env::var("PREVIEW_SCREEN").unwrap_or_default();
    app.term_width = w;
    for (name, screen) in [
        ("dashboard", Screen::Dashboard),
        ("chat", Screen::Chat),
        ("hub", Screen::Hub),
        ("battle", Screen::Battle),
    ] {
        if !only.is_empty() && only != name {
            continue;
        }
        app.screen = screen;
        if screen == Screen::Battle {
            app.battle = crate::battle::Battle::new(7);
            app.battle.set_support(Side::Jarvis);
            let secs: f32 = std::env::var("PREVIEW_BATTLE_T")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(4.0);
            let mut t = 0.0;
            while t < secs {
                app.battle.update(0.05);
                t += 0.05;
            }
        }
        let view = View {
            app: &app,
            metrics: &metrics,
            launches: &launches,
            ollama_url: &monitor.base_url,
            config_path: "~/.config/nexus-mini/config.toml",
            log_dir: "~/.local/state/nexus-mini/logs",
        };
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| {
            draw(f, &view);
        })
        .unwrap();
        let buf = term.backend().buffer();
        println!("==== {name} {w}x{h} ====");
        for y in 0..h {
            let row: String = (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect();
            println!("{row}");
        }
    }
}
