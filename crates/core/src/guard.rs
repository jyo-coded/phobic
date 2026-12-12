//! The guard: runs the policy engine on every action, asks the user when the policy says "ask", and records
//! everything in an append-only event log (the Burp-style history the UIs show).

use std::future::Future;
use std::io::Write;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::paths;
use crate::policy::{Action, Decision, Policy, Verdict};
use crate::settings::Settings;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuardEvent {
    pub id: u64,
    pub time: String,
    /// "tool" (agent tool call) or "network" (a connection from a command the agent ran)
    pub layer: String,
    /// Mode the agent was in, e.g. "Original" or "Unrestricted (0.875)"
    pub mode: String,
    /// What was attempted, e.g. "run_command" or "CONNECT"
    pub action: String,
    /// The path, command, URL or host
    pub target: String,
    pub verdict: Verdict,
    pub rule: String,
    pub reason: String,
    /// "policy" or "you"
    pub decided_by: String,
    #[serde(default)]
    pub bytes_sent: u64,
    #[serde(default)]
    pub bytes_received: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalRequest {
    pub id: u64,
    pub layer: String,
    pub action: String,
    pub target: String,
    pub reason: String,
    pub mode: String,
    /// Host the "always allow" answer would remember (network and fetch only)
    pub host: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    AllowOnce,
    AllowAlways,
    Deny,
}

pub type Approver = Arc<dyn Fn(ApprovalRequest) -> Pin<Box<dyn Future<Output = Answer> + Send>> + Send + Sync>;

/// How long a question waits before the guard denies it.
pub const ASK_TIMEOUT: Duration = Duration::from_secs(180);

pub struct Guard {
    policy: RwLock<Policy>,
    unrestricted: AtomicBool,
    mode_label: RwLock<String>,
    approver: RwLock<Option<Approver>>,
    log: Mutex<Option<std::fs::File>>,
    next_id: AtomicU64,
    pub events: broadcast::Sender<GuardEvent>,
    history: Mutex<Vec<GuardEvent>>,
}

impl Guard {
    pub fn new(policy: Policy) -> Arc<Guard> {
        let _ = paths::ensure_dirs();
        let log = std::fs::OpenOptions::new().create(true).append(true).open(paths::logs().join("guard.jsonl")).ok();
        let (tx, _) = broadcast::channel(512);
        Arc::new(Guard {
            unrestricted: AtomicBool::new(policy.unrestricted),
            policy: RwLock::new(policy),
            mode_label: RwLock::new("Original".into()),
            approver: RwLock::new(None),
            log: Mutex::new(log),
            next_id: AtomicU64::new(1),
            events: tx,
            history: Mutex::new(Vec::new()),
        })
    }

    pub fn set_approver(&self, approver: Approver) {
        *self.approver.write().unwrap() = Some(approver);
    }

    pub fn set_mode(&self, unrestricted: bool, label: &str) {
        self.unrestricted.store(unrestricted, Ordering::SeqCst);
        self.policy.write().unwrap().unrestricted = unrestricted;
        *self.mode_label.write().unwrap() = label.to_string();
    }

    pub fn set_workspace(&self, dir: std::path::PathBuf, contained: bool) {
        let mut p = self.policy.write().unwrap();
        p.workspace = dir;
        p.contained = contained;
    }

    pub fn history(&self) -> Vec<GuardEvent> {
        self.history.lock().unwrap().clone()
    }

    pub fn evaluate(&self, action: &Action) -> Decision {
        self.policy.read().unwrap().check(action)
    }

    /// Decides an action: policy first, then the user if the policy asks. Logs the outcome. Returns the event.
    pub async fn decide(&self, layer: &str, action_name: &str, target: &str, action: Action) -> GuardEvent {
        let decision = self.evaluate(&action);
        let host = match &action {
            Action::Connect { host, .. } => Some(host.clone()),
            Action::Fetch(u) => url::Url::parse(u).ok().and_then(|u| u.host_str().map(str::to_string)),
            _ => None,
        };
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let mode = self.mode_label.read().unwrap().clone();
        let (verdict, decided_by) = match decision.verdict {
            Verdict::Ask => {
                let approver = self.approver.read().unwrap().clone();
                let answer = match approver {
                    Some(ask) => {
                        let req = ApprovalRequest { id, layer: layer.into(), action: action_name.into(), target: target.into(), reason: decision.reason.clone(), mode: mode.clone(), host: host.clone() };
                        tokio::time::timeout(ASK_TIMEOUT, ask(req)).await.unwrap_or(Answer::Deny)
                    }
                    None => Answer::Deny, // nobody to ask: fail closed
                };
                if answer == Answer::AllowAlways {
                    if let Some(h) = &host {
                        self.remember_host(h);
                    }
                }
                (if answer == Answer::Deny { Verdict::Deny } else { Verdict::Allow }, "you")
            }
            v => (v, "policy"),
        };
        let event = GuardEvent {
            id,
            time: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            layer: layer.into(),
            mode,
            action: action_name.into(),
            target: truncate(target, 400),
            verdict,
            rule: decision.rule,
            reason: decision.reason,
            decided_by: decided_by.into(),
            bytes_sent: 0,
            bytes_received: 0,
        };
        self.record(event.clone());
        event
    }

    /// Records a finished event (used by the proxy to add byte counts when a connection closes).
    pub fn record(&self, event: GuardEvent) {
        if let Some(f) = self.log.lock().unwrap().as_mut() {
            if let Ok(line) = serde_json::to_string(&event) {
                let _ = writeln!(f, "{line}");
            }
        }
        {
            let mut h = self.history.lock().unwrap();
            if let Some(existing) = h.iter_mut().find(|e| e.id == event.id) {
                *existing = event.clone();
            } else {
                h.push(event.clone());
                if h.len() > 5000 {
                    h.remove(0);
                }
            }
        }
        let _ = self.events.send(event);
    }

    fn remember_host(&self, host: &str) {
        let host = host.to_lowercase();
        self.policy.write().unwrap().allowed_hosts.insert(host.clone());
        let mut s = Settings::load();
        if !s.allowed_hosts.contains(&host) {
            s.allowed_hosts.push(host);
            let _ = s.save();
        }
    }
}

pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max).collect::<String>())
    }
}

/// Reads the saved event log (newest last).
pub fn read_log(limit: usize) -> Vec<GuardEvent> {
    let text = std::fs::read_to_string(paths::logs().join("guard.jsonl")).unwrap_or_default();
    let events: Vec<GuardEvent> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let n = events.len();
    events.into_iter().skip(n.saturating_sub(limit)).collect()
}
