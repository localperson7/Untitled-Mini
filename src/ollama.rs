//! Read-only Ollama client: version, installed models, loaded models.
//! Polling runs on a background thread so the UI never blocks on the network.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;

pub const DEFAULT_URL: &str = "http://127.0.0.1:11434";
const POLL_EVERY: Duration = Duration::from_secs(10);
const TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ModelDetails {
    #[serde(default)]
    pub family: String,
    #[serde(default)]
    pub parameter_size: String,
    #[serde(default)]
    pub quantization_level: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Model {
    pub name: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub modified_at: String,
    #[serde(default)]
    pub details: Option<ModelDetails>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct LoadedModel {
    pub name: String,
    #[serde(default)]
    pub size_vram: u64,
}

#[derive(Debug, Deserialize)]
struct TagsResponse {
    #[serde(default)]
    models: Vec<Model>,
}

#[derive(Debug, Deserialize)]
struct PsResponse {
    #[serde(default)]
    models: Vec<LoadedModel>,
}

#[derive(Debug, Deserialize)]
struct VersionResponse {
    version: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Checking,
    Online {
        version: String,
        models: Vec<Model>,
        loaded: Vec<LoadedModel>,
    },
    Offline(String),
}

#[derive(Debug, Clone)]
pub struct Report {
    pub status: Status,
    pub at: Instant,
    pub latency: Duration,
}

/// Normalises `OLLAMA_HOST`-style values into a base URL.
/// Accepts `host`, `host:port`, `0.0.0.0:11434`, `http://host:port/`.
pub fn normalize_base_url(raw: &str) -> String {
    let raw = raw.trim().trim_end_matches('/');
    if raw.is_empty() {
        return DEFAULT_URL.to_string();
    }
    let (scheme, rest) = match raw.split_once("://") {
        Some((s, r)) => (s, r),
        None => ("http", raw),
    };
    let rest = rest.replace("0.0.0.0", "127.0.0.1");
    let has_port = rest
        .parse::<ureq::http::uri::Authority>()
        .is_ok_and(|a| a.port_u16().is_some());
    if has_port {
        format!("{scheme}://{rest}")
    } else {
        format!("{scheme}://{rest}:11434")
    }
}

/// True when a base URL points at this machine.
pub fn is_loopback_url(url: &str) -> bool {
    let Some(authority) = url.strip_prefix("http://") else {
        return false;
    };
    authority
        .parse::<ureq::http::uri::Authority>()
        .is_ok_and(|a| {
            !authority.contains('@')
                && a.port_u16().is_some()
                && matches!(a.host(), "127.0.0.1" | "localhost" | "[::1]")
        })
}

pub fn parse_tags(json: &str) -> Result<Vec<Model>, serde_json::Error> {
    let mut models = serde_json::from_str::<TagsResponse>(json)?.models;
    models.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(models)
}

pub fn parse_ps(json: &str) -> Result<Vec<LoadedModel>, serde_json::Error> {
    Ok(serde_json::from_str::<PsResponse>(json)?.models)
}

/// Turns a transport error into a short human sentence.
pub fn friendly_error(err: &ureq::Error) -> String {
    match err {
        ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
            "service is not running (connection refused)".into()
        }
        ureq::Error::Timeout(_) => "Ollama timed out".into(),
        ureq::Error::StatusCode(code) => format!("HTTP {code} from server"),
        ureq::Error::HostNotFound => "host not found".into(),
        other => {
            let text = other.to_string();
            if text.to_lowercase().contains("refused") {
                "service is not running (connection refused)".into()
            } else {
                text
            }
        }
    }
}

fn fetch(agent: &ureq::Agent, base: &str) -> Status {
    let get = |path: &str| -> Result<String, ureq::Error> {
        agent
            .get(&format!("{base}{path}"))
            .call()?
            .body_mut()
            .read_to_string()
    };
    let version = match get("/api/version") {
        Ok(body) => match serde_json::from_str::<VersionResponse>(&body) {
            Ok(version) if !version.version.is_empty() => version.version,
            _ => return Status::Offline("unexpected /api/version reply".into()),
        },
        Err(e) => return Status::Offline(friendly_error(&e)),
    };
    let models = match get("/api/tags").map(|b| parse_tags(&b)) {
        Ok(Ok(models)) => models,
        Ok(Err(e)) => return Status::Offline(format!("unexpected /api/tags reply: {e}")),
        Err(e) => return Status::Offline(friendly_error(&e)),
    };
    let loaded = get("/api/ps")
        .ok()
        .and_then(|b| parse_ps(&b).ok())
        .unwrap_or_default();
    Status::Online {
        version,
        models,
        loaded,
    }
}

/// Handle to the background poller.
pub struct Monitor {
    pub base_url: String,
    refresh_tx: Sender<()>,
    reports: Receiver<Report>,
}

impl Monitor {
    pub fn spawn(base_url: String) -> Self {
        let (refresh_tx, refresh_rx) = mpsc::channel::<()>();
        let (report_tx, reports) = mpsc::channel::<Report>();
        let url = base_url.clone();
        thread::Builder::new()
            .name("ollama-poll".into())
            .spawn(move || poll_loop(&url, &refresh_rx, &report_tx))
            .expect("failed to start the Ollama polling thread");
        Self {
            base_url,
            refresh_tx,
            reports,
        }
    }

    pub fn request_refresh(&self) {
        let _ = self.refresh_tx.send(());
    }

    /// Latest report, if a new one arrived since the last call.
    pub fn try_latest(&self) -> Option<Report> {
        self.reports.try_iter().last()
    }
}

fn poll_loop(base: &str, refresh: &Receiver<()>, out: &Sender<Report>) {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(true)
        .build()
        .into();
    loop {
        let started = Instant::now();
        let status = fetch(&agent, base);
        let report = Report {
            status,
            at: Instant::now(),
            latency: started.elapsed(),
        };
        if out.send(report).is_err() {
            return; // UI is gone.
        }
        match refresh.recv_timeout(POLL_EVERY) {
            Ok(()) | Err(RecvTimeoutError::Timeout) => {
                // Collapse a burst of refresh requests into one fetch.
                while refresh.try_recv().is_ok() {}
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_common_ollama_host_forms() {
        assert_eq!(normalize_base_url(""), DEFAULT_URL);
        assert_eq!(normalize_base_url("127.0.0.1"), "http://127.0.0.1:11434");
        assert_eq!(
            normalize_base_url("0.0.0.0:11434"),
            "http://127.0.0.1:11434"
        );
        assert_eq!(normalize_base_url("http://box:8080/"), "http://box:8080");
        assert_eq!(normalize_base_url("[::1]"), "http://[::1]:11434");
        assert_eq!(normalize_base_url("https://ai.lan"), "https://ai.lan:11434");
    }

    #[test]
    fn loopback_detection() {
        assert!(is_loopback_url("http://127.0.0.1:11434"));
        assert!(is_loopback_url("http://localhost:11434"));
        assert!(is_loopback_url("http://[::1]:11434"));
        assert!(!is_loopback_url("http://192.168.1.5:11434"));
        assert!(!is_loopback_url("http://127.0.0.1.evil.com:11434"));
        assert!(!is_loopback_url("https://127.0.0.1:11434"));
        assert!(!is_loopback_url("http://127.0.0.1:11434/api"));
    }

    #[test]
    fn parses_tags_sorted_by_name() {
        let json = r#"{"models":[
            {"name":"qwen3:8b","size":5200000000,"modified_at":"2026-11-01T10:00:00Z",
             "details":{"family":"qwen3","parameter_size":"8.2B","quantization_level":"Q4_K_M"}},
            {"name":"gemma3:4b","size":3300000000}
        ]}"#;
        let models = parse_tags(json).unwrap();
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].name, "gemma3:4b");
        assert!(models[0].details.is_none());
        let details = models[1].details.as_ref().unwrap();
        assert_eq!(details.parameter_size, "8.2B");
        assert_eq!(details.quantization_level, "Q4_K_M");
    }

    #[test]
    fn empty_tag_list_is_valid() {
        assert!(parse_tags(r#"{"models":[]}"#).unwrap().is_empty());
        assert!(parse_tags("{}").unwrap().is_empty());
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_tags("<html>").is_err());
    }

    #[test]
    fn parses_loaded_models() {
        let loaded = parse_ps(r#"{"models":[{"name":"qwen3:8b","size_vram":6000}]}"#).unwrap();
        assert_eq!(loaded[0].size_vram, 6000);
    }
}
