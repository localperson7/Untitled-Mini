//! Interactive local Ollama onboarding. Network work never runs on the UI thread.
use crate::ollama::{Monitor, Status};
use crate::terminal::Term;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{
    layout::{Constraint, Layout},
    text::Line,
    widgets::{Block, Borders, Paragraph, Wrap},
};
use serde::Deserialize;
use std::io::{self, BufRead, BufReader};
use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread;
use std::time::Duration;

const STARTERS: [(&str, &str); 3] = [
    ("qwen3:0.6b", "~523 MB"),
    ("qwen3:1.7b", "~1.4 GB"),
    ("qwen3:4b", "~2.5 GB"),
];

#[derive(Debug, Deserialize)]
struct PullLine {
    status: Option<String>,
    error: Option<String>,
    total: Option<u64>,
    completed: Option<u64>,
}
#[derive(Debug)]
enum PullEvent {
    Progress(String),
    Complete,
    Failed(String),
    Cancelled,
}

fn parse_progress(line: &str) -> Result<PullEvent, String> {
    let p: PullLine =
        serde_json::from_str(line).map_err(|e| format!("Invalid Ollama response: {e}"))?;
    if let Some(error) = p.error {
        return Ok(PullEvent::Failed(error));
    }
    let status = p.status.ok_or("Ollama response has no status")?;
    if status == "success" {
        return Ok(PullEvent::Complete);
    }
    let detail = match (p.completed, p.total) {
        (Some(done), Some(total)) if total > 0 => format!(
            "{status} (current layer): {done}/{total} bytes ({:.1}%)",
            (done.min(total) as f64) * 100.0 / (total as f64)
        ),
        _ => status,
    };
    Ok(PullEvent::Progress(detail))
}

fn pull(base: &str, model: &str, cancel: &AtomicBool, tx: &mpsc::Sender<PullEvent>) {
    if !crate::ollama::is_loopback_url(base) {
        let _ = tx.send(PullEvent::Failed(
            "Only local HTTP endpoints are allowed".into(),
        ));
        return;
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(3)))
        .timeout_recv_response(Some(Duration::from_secs(15)))
        .timeout_per_read(Some(Duration::from_secs(15)))
        .build()
        .into();
    let response = match agent
        .post(format!("{base}/api/pull"))
        .send_json(serde_json::json!({"model":model,"stream":true}))
    {
        Ok(r) => r,
        Err(e) => {
            let _ = tx.send(if cancel.load(Ordering::Relaxed) {
                PullEvent::Cancelled
            } else {
                PullEvent::Failed(format!("Download request failed: {e}"))
            });
            return;
        }
    };
    let mut reader = BufReader::new(response.into_body().into_reader());
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = tx.send(PullEvent::Cancelled);
            return;
        }
        // Limit each response line from a local service; malformed replies cannot grow without bound.
        let mut buf = Vec::new();
        let mut limited = (&mut reader).take(65537);
        let n = match limited.read_until(b'\n', &mut buf) {
            Ok(n) => n,
            Err(e) => {
                let _ = tx.send(if cancel.load(Ordering::Relaxed) {
                    PullEvent::Cancelled
                } else {
                    PullEvent::Failed(format!("Download interrupted: {e}"))
                });
                return;
            }
        };
        if cancel.load(Ordering::Relaxed) {
            let _ = tx.send(PullEvent::Cancelled);
            return;
        }
        if n == 0 || n > 65536 {
            let _ = tx.send(PullEvent::Failed(
                "Download ended unexpectedly or sent an oversized response".into(),
            ));
            return;
        }
        let line = match std::str::from_utf8(&buf) {
            Ok(s) => s,
            Err(_) => {
                let _ = tx.send(PullEvent::Failed("Invalid UTF-8 from Ollama".into()));
                return;
            }
        };
        match parse_progress(line) {
            Ok(PullEvent::Progress(s)) => {
                let _ = tx.send(PullEvent::Progress(s));
            }
            Ok(done) => {
                let _ = tx.send(done);
                return;
            }
            Err(e) => {
                let _ = tx.send(PullEvent::Failed(e));
                return;
            }
        }
    }
}
use std::io::Read;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Menu,
    Instructions,
    Models,
    Confirm,
}

/// Opens the wizard. The selected installed model is returned to the chat.
pub fn run(
    term: &mut Term,
    monitor: &Monitor,
    state_dir: &Path,
    path_var: &str,
) -> io::Result<Option<String>> {
    let installed = crate::launcher::find_in_path("ollama", path_var).is_some();
    let (tx, rx) = mpsc::channel();
    let mut status = Status::Checking;
    let mut page = Page::Menu;
    let mut cursor = 0usize;
    let mut detail = String::new();
    let mut active: Option<Arc<AtomicBool>> = None;
    let mut selected = None;
    let mut pending_model = STARTERS[0];
    monitor.request_refresh();
    loop {
        if let Some(report) = monitor.try_latest() {
            status = report.status;
        }
        while let Ok(ev) = rx.try_recv() {
            match ev {
                PullEvent::Progress(s) => detail = s,
                PullEvent::Complete => {
                    active = None;
                    detail = "Download complete. Refreshing installed models…".into();
                    monitor.request_refresh();
                }
                PullEvent::Failed(s) => {
                    active = None;
                    detail = format!("Download failed: {s}");
                    monitor.request_refresh();
                }
                PullEvent::Cancelled => {
                    active = None;
                    detail =
                        "Download request cancelled; partial layers may remain in Ollama's cache."
                            .into();
                    monitor.request_refresh();
                }
            }
        }
        let names: Vec<String> = match &status {
            Status::Online { models, .. } => models.iter().map(|m| m.name.clone()).collect(),
            _ => vec![],
        };
        let status_text = match &status {
            Status::Checking => "Checking local connection…".to_string(),
            Status::Online { models, .. } if models.is_empty() => {
                "Ollama is running; no models installed.".into()
            }
            Status::Online { models, .. } => {
                format!("Ollama is running; {} model(s) installed.", models.len())
            }
            Status::Offline(e) if installed => {
                format!("Ollama found on PATH; connection unavailable: {e}")
            }
            Status::Offline(e) => format!(
                "Ollama not found on PATH; connection unavailable: {e}. It may be installed elsewhere."
            ),
        };
        let choices: Vec<String> = match page {
            Page::Menu => vec![
                "Connect / refresh local Ollama".into(),
                "Official installation instructions".into(),
                "Select or download a model".into(),
                "Skip AI setup".into(),
            ],
            Page::Instructions => vec![],
            Page::Models => names
                .iter()
                .map(|n| format!("Installed: {n}"))
                .chain(STARTERS.iter().map(|(n, s)| format!("Download: {n} ({s})")))
                .collect(),
            Page::Confirm => vec![],
        };
        if !choices.is_empty() {
            cursor = cursor.min(choices.len() - 1);
        }
        term.draw(|f| {
            let area = f.area();
            let chunks = Layout::vertical([Constraint::Length(3), Constraint::Min(2), Constraint::Length(3)]).split(area);
            f.render_widget(Paragraph::new(status_text.as_str()).block(Block::default().borders(Borders::ALL).title("Untitled Mini · AI setup")).wrap(Wrap { trim: false }), chunks[0]);
            let mut lines: Vec<Line> = Vec::new();
            match page {
                Page::Instructions => {
                    lines.push(Line::raw("Ollama is optional. Use the official installer for your platform:"));
                    lines.push(Line::raw(match std::env::consts::OS {
                        "linux" => "Linux: https://docs.ollama.com/linux",
                        "windows" => "Windows: https://docs.ollama.com/windows",
                        "macos" => "macOS: https://docs.ollama.com/macos",
                        _ => "https://ollama.com/download",
                    }));
                    lines.push(Line::raw("Follow the vendor instructions; Untitled Mini does not install software."));
                    lines.push(Line::raw("Start Ollama locally, return here, and press R to refresh."));
                    lines.push(Line::raw("Esc: back"));
                },
                Page::Confirm => {
                    lines.push(Line::raw(format!("Download {} ({})?", pending_model.0, pending_model.1)));
                    lines.push(Line::raw("The download needs free disk space and additional RAM. Requirements vary by hardware."));
                    lines.push(Line::raw("The server's model directory and free space cannot be determined reliably; check them first."));
                    lines.push(Line::raw("Only proceed if you trust this local Ollama service; sizes may change."));
                    lines.push(Line::raw("Y: explicitly start download   Esc/N: cancel"));
                },
                _ => {
                    if page == Page::Models { lines.push(Line::raw("Installed models open chat. Starter models require explicit download confirmation.")); }
                    let available = chunks[1].height.saturating_sub(3) as usize;
                    let start = if choices.len() > available && available > 0 { cursor.saturating_add(1).saturating_sub(available) } else { 0 };
                    for (i, c) in choices.iter().enumerate().skip(start).take(available) { lines.push(Line::raw(format!("{} {c}", if i == cursor { ">" } else { " " }))); }
                }
            }
            f.render_widget(Paragraph::new(lines).block(Block::default().borders(Borders::ALL)).wrap(Wrap { trim: false }), chunks[1]);
            let footer = if active.is_some() { format!("{detail} | Esc: request cancellation") } else if detail.is_empty() { "↑/↓: select  Enter: choose  R: refresh  Esc: back/skip".into() } else { detail.clone() };
            f.render_widget(Paragraph::new(footer).block(Block::default().borders(Borders::ALL)).wrap(Wrap { trim: false }), chunks[2]);
        })?;
        if crate::terminal::stop_requested() {
            if let Some(c) = &active {
                c.store(true, Ordering::Relaxed);
            }
            break;
        }
        if !event::poll(Duration::from_millis(100))? {
            continue;
        }
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        if let Some(c) = &active {
            if key.code == KeyCode::Esc {
                c.store(true, Ordering::Relaxed);
                detail = "Cancelling; waiting for the connection to close…".into();
            }
            continue;
        }
        match key.code {
            KeyCode::Char('r' | 'R') => {
                monitor.request_refresh();
                detail = "Checking local Ollama…".into();
            }
            KeyCode::Esc => match page {
                Page::Menu => break,
                Page::Instructions | Page::Models => {
                    page = Page::Menu;
                    cursor = 0;
                }
                Page::Confirm => page = Page::Models,
            },
            KeyCode::Up if matches!(page, Page::Menu | Page::Models) => {
                cursor = cursor.saturating_sub(1)
            }
            KeyCode::Down if matches!(page, Page::Menu | Page::Models) => {
                cursor = (cursor + 1).min(choices.len().saturating_sub(1))
            }
            KeyCode::Enter if page == Page::Menu => match cursor {
                0 => {
                    monitor.request_refresh();
                    detail = "Checking local Ollama…".into();
                }
                1 => {
                    page = Page::Instructions;
                    cursor = 0;
                }
                2 => {
                    page = Page::Models;
                    cursor = 0;
                    monitor.request_refresh();
                }
                _ => break,
            },
            KeyCode::Enter if page == Page::Models => {
                if cursor < names.len() {
                    selected = names.get(cursor).cloned();
                    break;
                }
                if matches!(status, Status::Online { .. }) {
                    pending_model =
                        STARTERS[cursor.saturating_sub(names.len()).min(STARTERS.len() - 1)];
                    page = Page::Confirm;
                } else {
                    detail =
                        "Connect to Ollama before downloading a model. Press R to retry.".into();
                }
            }
            KeyCode::Char('y' | 'Y')
                if page == Page::Confirm && key.kind != KeyEventKind::Repeat =>
            {
                let name = pending_model.0.to_owned();
                let url = monitor.base_url.clone();
                let sender = tx.clone();
                let flag = Arc::new(AtomicBool::new(false));
                let worker_flag = flag.clone();
                match thread::Builder::new()
                    .name("ollama-pull".into())
                    .spawn(move || pull(&url, &name, &worker_flag, &sender))
                {
                    Ok(_) => {
                        active = Some(flag);
                        detail = "Connecting to Ollama…".into();
                        page = Page::Models;
                    }
                    Err(e) => {
                        detail = format!("Could not start download: {e}");
                        page = Page::Models;
                    }
                }
            }
            KeyCode::Char('n' | 'N') if page == Page::Confirm => page = Page::Models,
            _ => {}
        }
    }
    if std::fs::create_dir_all(state_dir).is_ok() {
        let _ = std::fs::write(state_dir.join("ai-setup-seen-v03"), b"seen\n");
    }
    Ok(selected)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn progress_is_from_server() {
        assert!(
            matches!(parse_progress(r#"{"status":"pulling","completed":25,"total":100}"#).unwrap(), PullEvent::Progress(s) if s.contains("25.0%"))
        );
        assert!(matches!(
            parse_progress(r#"{"status":"success"}"#).unwrap(),
            PullEvent::Complete
        ));
        assert!(matches!(
            parse_progress(r#"{"error":"missing"}"#).unwrap(),
            PullEvent::Failed(_)
        ));
        assert!(parse_progress("not json").is_err());
    }
    #[test]
    fn pulls_using_the_local_http_api_and_reads_stream() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = Vec::new();
            let mut buf = [0; 8192];
            loop {
                let n = socket.read(&mut buf).unwrap();
                assert!(n > 0);
                request.extend_from_slice(&buf[..n]);
                if let Some(end) = request.windows(4).position(|v| v == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&request[..end]);
                    let len = headers
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|s| s.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + len {
                        break;
                    }
                }
            }
            let request = String::from_utf8_lossy(&request);
            assert!(request.starts_with("POST /api/pull HTTP/1.1"));
            assert!(request.contains("qwen3:0.6b"));
            let body = "{\"status\":\"pulling\",\"completed\":25,\"total\":100}\n{\"status\":\"success\"}\n";
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        });
        let (tx, rx) = mpsc::channel();
        pull(
            &format!("http://{address}"),
            "qwen3:0.6b",
            &AtomicBool::new(false),
            &tx,
        );
        server.join().unwrap();
        let first = rx.recv().unwrap();
        assert!(
            matches!(&first, PullEvent::Progress(s) if s.contains("25.0%")),
            "{first:?}"
        );
        assert!(matches!(rx.recv().unwrap(), PullEvent::Complete));
    }
    #[test]
    fn cancelled_request_stops_before_reading_progress() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut buf = [0; 8192];
            let _ = socket.read(&mut buf);
            let body = "{\"status\":\"success\"}\n";
            let _ = write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                body.len(),
                body
            );
        });
        let (tx, rx) = mpsc::channel();
        pull(
            &format!("http://{address}"),
            "qwen3:0.6b",
            &AtomicBool::new(true),
            &tx,
        );
        server.join().unwrap();
        assert!(matches!(rx.recv().unwrap(), PullEvent::Cancelled));
    }
    #[test]
    fn remote_pull_is_refused() {
        let (tx, rx) = mpsc::channel();
        pull(
            "http://example.com:11434",
            "qwen3:0.6b",
            &AtomicBool::new(false),
            &tx,
        );
        assert!(matches!(rx.recv().unwrap(), PullEvent::Failed(_)));
    }
}
