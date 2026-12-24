//! Live chat with a local Ollama model.
//!
//! Model output is *only ever displayed*. It is never passed to a shell,
//! written to files or interpreted as commands.

pub mod stream;

use std::time::{Duration, Instant};

use serde::Serialize;
use ureq::Agent;

/// Budget for UTF-8 message bodies, including the system prompt. Leave room
/// in the model window for chat template tokens and the generated answer.
pub const MAX_CONTEXT_MESSAGES: usize = 24;
pub const MAX_CONTEXT_BYTES: usize = 2600;
pub const MAX_PROMPT_BYTES: usize = 2000;
const CONTEXT_TOKENS: usize = 4096;
const ANSWER_TOKENS: usize = 1024;

pub const SYSTEM_PROMPT: &str = "You are the assistant inside Untitled Mini, a terminal \
dashboard running on the user's CachyOS Linux PC. Answer helpfully and concisely, in the \
language the user writes in. Use plain text; light Markdown is fine.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Message {
    pub role: Role,
    pub content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    User,
    Assistant,
    Notice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryStatus {
    Streaming,
    Done,
    Stopped,
    Incomplete,
    Failed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub kind: EntryKind,
    pub text: String,
    pub model: String,
    pub status: EntryStatus,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StreamKind {
    Chunk(String),
    Done {
        eval_count: u64,
        eval_ns: u64,
        truncated: bool,
    },
    Failed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct StreamEvent {
    pub id: u64,
    pub kind: StreamKind,
}

/// Everything the worker thread needs for one generation.
#[derive(Debug, Clone)]
pub struct Request {
    pub id: u64,
    pub model: String,
    pub messages: Vec<Message>,
    agent: Agent,
}

#[derive(Debug)]
pub struct Active {
    pub id: u64,
    entry: usize,
    agent: Agent,
    pub started: Instant,
    pub chunks: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stats {
    pub tokens: u64,
    pub tokens_per_s: f64,
    pub elapsed: Duration,
}

#[derive(Debug, Default)]
pub struct ChatSession {
    pub entries: Vec<Entry>,
    pub active: Option<Active>,
    pub last_stats: Option<Stats>,
    next_id: u64,
}

impl ChatSession {
    pub fn is_generating(&self) -> bool {
        self.active.is_some()
    }

    /// Records the user's prompt and prepares a streaming request.
    pub fn begin(&mut self, model: &str, prompt: &str) -> Option<Request> {
        if self.is_generating() || prompt.len() > MAX_PROMPT_BYTES || prompt.trim().is_empty() {
            return None;
        }
        let messages = build_context(&self.entries, prompt);
        self.entries.push(Entry {
            kind: EntryKind::User,
            text: prompt.to_string(),
            model: model.to_string(),
            status: EntryStatus::Done,
        });
        self.entries.push(Entry {
            kind: EntryKind::Assistant,
            text: String::new(),
            model: model.to_string(),
            status: EntryStatus::Streaming,
        });
        self.next_id += 1;
        let agent = stream::agent();
        self.last_stats = None;
        self.active = Some(Active {
            id: self.next_id,
            entry: self.entries.len() - 1,
            agent: agent.clone(),
            started: Instant::now(),
            chunks: 0,
        });
        Some(Request {
            id: self.next_id,
            model: model.to_string(),
            messages,
            agent,
        })
    }

    /// Applies a worker event. Events from stopped or older generations are dropped.
    pub fn apply(&mut self, event: StreamEvent) {
        let Some(active) = self.active.as_mut() else {
            return;
        };
        if active.id != event.id {
            return;
        }
        let idx = active.entry;
        match event.kind {
            StreamKind::Chunk(text) => {
                active.chunks += 1;
                self.entries[idx].text.push_str(&text);
            }
            StreamKind::Done {
                eval_count,
                eval_ns,
                truncated,
            } => {
                let elapsed = active.started.elapsed();
                let tokens_per_s = if eval_ns > 0 {
                    eval_count as f64 / (eval_ns as f64 / 1e9)
                } else {
                    0.0
                };
                self.last_stats = Some(Stats {
                    tokens: eval_count,
                    tokens_per_s,
                    elapsed,
                });
                self.entries[idx].status = if truncated || self.entries[idx].text.trim().is_empty()
                {
                    EntryStatus::Incomplete
                } else {
                    EntryStatus::Done
                };
                self.active = None;
            }
            StreamKind::Failed(msg) => {
                self.entries[idx].status = EntryStatus::Failed;
                self.active = None;
                self.notice(msg);
            }
        }
    }

    /// Stops the running generation. Returns `false` if nothing was running.
    pub fn stop(&mut self) -> bool {
        let Some(active) = self.active.take() else {
            return false;
        };
        active.agent.shutdown();
        self.entries[active.entry].status = EntryStatus::Stopped;
        true
    }

    pub fn notice(&mut self, text: impl Into<String>) {
        self.entries.push(Entry {
            kind: EntryKind::Notice,
            text: text.into(),
            model: String::new(),
            status: EntryStatus::Done,
        });
    }

    pub fn clear(&mut self) {
        self.stop();
        self.entries.clear();
        self.last_stats = None;
    }
}

impl Drop for ChatSession {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Keep the newest prompt and a suffix of complete question/answer pairs.
fn build_context(entries: &[Entry], prompt: &str) -> Vec<Message> {
    let mut picked = vec![Message {
        role: Role::User,
        content: prompt.to_string(),
    }];
    let mut bytes = SYSTEM_PROMPT.len() + prompt.len();
    let mut turns = entries.iter().rev().filter(|e| e.kind != EntryKind::Notice);
    while let (Some(answer), Some(question)) = (turns.next(), turns.next()) {
        debug_assert_eq!(answer.kind, EntryKind::Assistant);
        debug_assert_eq!(question.kind, EntryKind::User);
        if answer.status != EntryStatus::Done {
            continue;
        }
        let turn_bytes = answer.text.len() + question.text.len();
        if picked.len() + 3 > MAX_CONTEXT_MESSAGES || turn_bytes > MAX_CONTEXT_BYTES - bytes {
            break;
        }
        bytes += turn_bytes;
        picked.push(Message {
            role: Role::Assistant,
            content: answer.text.clone(),
        });
        picked.push(Message {
            role: Role::User,
            content: question.text.clone(),
        });
    }
    picked.push(Message {
        role: Role::System,
        content: SYSTEM_PROMPT.to_string(),
    });
    picked.reverse();
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finish(s: &mut ChatSession, id: u64, text: &str) {
        s.apply(StreamEvent {
            id,
            kind: StreamKind::Chunk(text.into()),
        });
        s.apply(StreamEvent {
            id,
            kind: StreamKind::Done {
                eval_count: 10,
                eval_ns: 500_000_000,
                truncated: false,
            },
        });
    }

    #[test]
    fn multi_turn_context_includes_previous_turns() {
        let mut s = ChatSession::default();
        let r1 = s.begin("m", "My name is Abdu.").unwrap();
        assert_eq!(r1.messages.len(), 2); // system + user
        finish(&mut s, r1.id, "Nice to meet you, Abdu.");
        let r2 = s.begin("m", "What is my name?").unwrap();
        let roles: Vec<Role> = r2.messages.iter().map(|m| m.role).collect();
        assert_eq!(
            roles,
            vec![Role::System, Role::User, Role::Assistant, Role::User]
        );
        assert_eq!(r2.messages[2].content, "Nice to meet you, Abdu.");
        assert_eq!(r2.messages[3].content, "What is my name?");
    }

    #[test]
    fn streaming_appends_chunks_and_records_stats() {
        let mut s = ChatSession::default();
        let r = s.begin("m", "hi").unwrap();
        s.apply(StreamEvent {
            id: r.id,
            kind: StreamKind::Chunk("Hel".into()),
        });
        assert!(s.is_generating());
        finish(&mut s, r.id, "lo");
        assert!(!s.is_generating());
        let last = s.entries.last().unwrap();
        assert_eq!(last.text, "Hello");
        assert_eq!(last.status, EntryStatus::Done);
        assert_eq!(s.last_stats.unwrap().tokens_per_s, 20.0);
    }

    #[test]
    fn stop_preserves_visible_partial_and_ignores_late_events() {
        let mut s = ChatSession::default();
        let r = s.begin("m", "write a novel").unwrap();
        s.apply(StreamEvent {
            id: r.id,
            kind: StreamKind::Chunk("Once".into()),
        });
        assert!(s.stop());
        let last = s.entries.last().unwrap();
        assert_eq!(last.text, "Once");
        assert_eq!(last.status, EntryStatus::Stopped);
        let next = s.begin("m", "new question").unwrap();
        s.apply(StreamEvent {
            id: r.id,
            kind: StreamKind::Failed("closed connection".into()),
        });
        assert_eq!(s.active.as_ref().unwrap().id, next.id);
        assert_eq!(s.entries.len(), 4);
    }

    #[test]
    fn stopped_failed_and_incomplete_turns_are_excluded() {
        let mut s = ChatSession::default();
        let first = s.begin("m", "keep question").unwrap();
        finish(&mut s, first.id, "keep answer");
        for (i, end) in [
            None,
            Some(StreamKind::Failed("connection was lost".into())),
            Some(StreamKind::Done {
                eval_count: 1024,
                eval_ns: 1,
                truncated: true,
            }),
        ]
        .into_iter()
        .enumerate()
        {
            let r = s.begin("m", &format!("drop question {i}")).unwrap();
            s.apply(StreamEvent {
                id: r.id,
                kind: StreamKind::Chunk("partial".into()),
            });
            if let Some(kind) = end {
                s.apply(StreamEvent { id: r.id, kind });
            } else {
                assert!(s.stop());
            }
        }
        let empty = s.begin("m", "empty answer").unwrap();
        finish(&mut s, empty.id, " ");
        assert_eq!(s.entries.last().unwrap().status, EntryStatus::Incomplete);
        assert!(s.entries.iter().any(|e| e.kind == EntryKind::Notice));
        let next = s.begin("m", "next").unwrap();
        let contents: Vec<_> = next.messages.iter().map(|m| m.content.as_str()).collect();
        assert_eq!(
            contents,
            [SYSTEM_PROMPT, "keep question", "keep answer", "next"]
        );
    }

    #[test]
    fn context_is_trimmed_to_limits() {
        for answer in ["а".repeat(450), "а".to_string()] {
            let mut s = ChatSession::default();
            for i in 0..40 {
                let r = s.begin("m", &format!("question {i}")).unwrap();
                finish(&mut s, r.id, &answer);
            }
            let r = s.begin("m", "final").unwrap();
            let body: usize = r.messages.iter().map(|m| m.content.len()).sum();
            assert!(r.messages.len() <= MAX_CONTEXT_MESSAGES);
            assert!(body <= MAX_CONTEXT_BYTES);
            assert_eq!(r.messages.last().unwrap().content, "final");
            assert_eq!(r.messages[0].role, Role::System);
            let (pairs, remainder) = r.messages[1..r.messages.len() - 1].as_chunks::<2>();
            assert!(remainder.is_empty());
            for pair in pairs {
                assert_eq!(pair[0].role, Role::User);
                assert_eq!(pair[1].role, Role::Assistant);
            }
            assert_eq!(r.messages[r.messages.len() - 3].content, "question 39");
        }
    }

    #[test]
    fn rejects_oversized_single_prompt_without_mutating_the_chat() {
        let mut s = ChatSession::default();
        let at_limit = "я".repeat(MAX_PROMPT_BYTES / 2);
        assert!(s.begin("m", &format!("{at_limit}я")).is_none());
        assert!(s.entries.is_empty());
        assert!(!s.is_generating());
        assert_eq!(
            s.begin("m", &at_limit).unwrap().messages[1].content,
            at_limit
        );
    }
}
