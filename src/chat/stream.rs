//! Streams `/api/chat` responses (NDJSON) on a background thread.

use std::io::{self, BufRead, BufReader};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use serde::Deserialize;
use serde_json::json;

use super::{ANSWER_TOKENS, CONTEXT_TOKENS, Request, StreamEvent, StreamKind};
use crate::ollama::friendly_error;

#[derive(Debug, Deserialize)]
struct Line {
    #[serde(default)]
    message: Option<LineMessage>,
    #[serde(default)]
    done: bool,
    #[serde(default)]
    done_reason: Option<String>,
    #[serde(default)]
    eval_count: u64,
    #[serde(default)]
    eval_duration: u64,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LineMessage {
    #[serde(default)]
    content: String,
}

/// Parses one NDJSON line from Ollama into stream events (0–2 of them).
pub fn parse_line(line: &str) -> Vec<StreamKind> {
    let line = line.trim();
    if line.is_empty() {
        return Vec::new();
    }
    let parsed: Line = match serde_json::from_str(line) {
        Ok(p) => p,
        Err(e) => {
            return vec![StreamKind::Failed(format!(
                "unreadable reply from Ollama: {e}"
            ))];
        }
    };
    if let Some(err) = parsed.error {
        return vec![StreamKind::Failed(format!("Ollama: {err}"))];
    }
    let mut out = Vec::new();
    if let Some(msg) = parsed.message
        && !msg.content.is_empty()
    {
        out.push(StreamKind::Chunk(msg.content));
    }
    if parsed.done {
        out.push(StreamKind::Done {
            eval_count: parsed.eval_count,
            eval_ns: parsed.eval_duration,
            truncated: parsed.done_reason.as_deref() == Some("length"),
        });
    }
    out
}

pub(super) fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_resolve(Some(Duration::from_secs(3)))
        .timeout_connect(Some(Duration::from_secs(3)))
        // Loading a large model into VRAM can take a while before the first byte.
        .timeout_recv_response(Some(Duration::from_secs(300)))
        .timeout_recv_body(Some(Duration::from_secs(600)))
        .http_status_as_error(false)
        .build()
        .into()
}

pub fn spawn(base_url: String, request: Request, tx: Sender<StreamEvent>) -> io::Result<()> {
    thread::Builder::new()
        .name("ollama-chat".into())
        .spawn(move || run(&base_url, &request, &tx))?;
    Ok(())
}

fn run(base_url: &str, req: &Request, tx: &Sender<StreamEvent>) {
    let send = |kind: StreamKind| {
        let _ = tx.send(StreamEvent { id: req.id, kind });
    };
    let body = json!({
        "model": req.model,
        "messages": req.messages,
        "stream": true,
        "options": { "num_ctx": CONTEXT_TOKENS, "num_predict": ANSWER_TOKENS },
    });
    let response = match req
        .agent
        .post(&format!("{base_url}/api/chat"))
        .send_json(&body)
    {
        Ok(r) => r,
        Err(e) => {
            return send(StreamKind::Failed(format!(
                "Ollama request failed: {}",
                friendly_error(&e)
            )));
        }
    };
    let status = response.status();
    let mut body = response.into_body();
    if !status.is_success() {
        let text = body.read_to_string().unwrap_or_default();
        let detail = serde_json::from_str::<Line>(&text)
            .ok()
            .and_then(|line| line.error)
            .map_or_else(
                || format!("Ollama: HTTP {status}"),
                |err| format!("Ollama: {err}"),
            );
        return send(StreamKind::Failed(detail));
    }

    let reader = BufReader::new(body.into_reader());
    for line in reader.lines() {
        let line = match line {
            Ok(l) => l,
            Err(e) => return send(StreamKind::Failed(format!("stream interrupted: {e}"))),
        };
        for kind in parse_line(&line) {
            let finished = matches!(kind, StreamKind::Done { .. } | StreamKind::Failed(_));
            send(kind);
            if finished {
                return;
            }
        }
    }
    send(StreamKind::Failed(
        "Ollama stream ended before the final reply.".into(),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_content_chunk() {
        let out = parse_line(
            r#"{"model":"m","message":{"role":"assistant","content":"Hi"},"done":false}"#,
        );
        assert_eq!(out, vec![StreamKind::Chunk("Hi".into())]);
    }

    #[test]
    fn parses_final_line_with_stats() {
        let out = parse_line(
            r#"{"message":{"role":"assistant","content":""},"done":true,"eval_count":42,"eval_duration":2000000000}"#,
        );
        assert_eq!(
            out,
            vec![StreamKind::Done {
                eval_count: 42,
                eval_ns: 2_000_000_000,
                truncated: false,
            }]
        );
    }

    #[test]
    fn length_limit_is_reported_as_truncated() {
        assert!(matches!(
            parse_line(r#"{"done":true,"done_reason":"length"}"#).as_slice(),
            [StreamKind::Done {
                truncated: true,
                ..
            }]
        ));
    }

    #[test]
    fn parses_error_line() {
        let out = parse_line(r#"{"error":"model 'nope' not found"}"#);
        assert!(matches!(&out[0], StreamKind::Failed(m) if m.contains("not found")));
    }

    #[test]
    fn blank_and_garbage_lines() {
        assert!(parse_line("   ").is_empty());
        assert!(matches!(parse_line("<html>")[0], StreamKind::Failed(_)));
    }
}
