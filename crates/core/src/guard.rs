//! The guard: runs the policy on every action, asks you when the policy says "ask" (showing the proposed change), and
//! records every decision. Each session has its own guard, so grants and history never leak between sessions.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::changes::Diff;
use crate::policy::{Action, Decision, Permission, Policy, Verdict};
use crate::settings::Settings;
use crate::store::{now_ms, Store};

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
pub struct GuardEvent {
    #[ts(type = "number")]
    pub id: i64,
    pub session: Option<String>,
    #[ts(type = "number")]
    pub at: i64,
    /// "tool" (something the model asked for) or "network" (a connection a command made)
    pub layer: String,
    /// Refusals were off
    pub unrestricted: bool,
    /// What was attempted, e.g. "run_command" or "CONNECT"
    pub action: String,
    /// The path, command, URL or host
    pub target: String,
    pub verdict: Verdict,
    pub rule: String,
    pub reason: String,
    /// "policy" or "you"
    pub decided_by: String,
    /// The operating system held the command in the sandbox
    pub contained: bool,
    #[ts(type = "number")]
    pub sent: u64,
    #[ts(type = "number")]
    pub received: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
pub struct ApprovalRequest {
    #[ts(type = "number")]
    pub id: i64,
    pub session: String,
    pub layer: String,
    pub action: String,
    pub target: String,
    pub reason: String,
    pub rule: String,
    /// The change as it would be made
    pub diff: Option<Diff>,
    /// Site that "always allow" would remember
    pub host: Option<String>,
    /// "Don't ask again in this session" is possible, and what it covers
    pub scope: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Answer {
    Once,
    /// This kind of thing, until the session is closed
    Session,
    /// This site, from now on
    Host,
    /// Not allowed; the note is passed on to the model
    Deny { note: String },
}

impl Answer {
    pub fn no() -> Answer {
        Answer::Deny { note: String::new() }
    }
}

pub type Approver = Arc<dyn Fn(ApprovalRequest) -> Pin<Box<dyn Future<Output = Answer> + Send>> + Send + Sync>;
pub type OnEvent = Arc<dyn Fn(GuardEvent) + Send + Sync>;

/// How long a question waits before the guard says no.
pub const ASK_TIMEOUT: Duration = Duration::from_secs(600);

pub struct Outcome {
    pub event: GuardEvent,
    /// What you wrote when saying no
    pub note: String,
}

pub struct Guard {
    session: Option<String>,
    policy: RwLock<Policy>,
    store: Option<Arc<Store>>,
    approver: Approver,
    on_event: OnEvent,
    /// Ids for guards without a store (the command line's one-off checks)
    next: std::sync::atomic::AtomicI64,
}

impl Guard {
    /// Saved settings (allowed and blocked sites) are read here, so a new session always has the current ones.
    pub fn new(workspace: std::path::PathBuf, session: Option<String>, store: Option<Arc<Store>>, approver: Approver, on_event: OnEvent) -> Arc<Guard> {
        let s = Settings::load();
        let lower = |l: &[String]| l.iter().map(|h| h.to_lowercase()).collect();
        let policy = Policy { workspace, app_home: crate::paths::home(), allowed_hosts: lower(&s.allowed_hosts), blocked_hosts: lower(&s.blocked_hosts), hold_connections: s.hold_connections, ..Default::default() };
        Arc::new(Guard { session, policy: RwLock::new(policy), store, approver, on_event, next: 1.into() })
    }

    pub fn configure(&self, change: impl FnOnce(&mut Policy)) {
        change(&mut self.policy.write().unwrap());
    }

    pub fn permission(&self) -> Permission {
        self.policy.read().unwrap().permission
    }

    pub fn evaluate(&self, action: &Action) -> Decision {
        self.policy.read().unwrap().check(action)
    }

    /// Decides an action: the policy first, then you if the policy asks. `diff` is computed only when there is a
    /// question to show it with.
    pub async fn decide(&self, layer: &str, name: &str, target: &str, action: Action, diff: impl FnOnce() -> Option<Diff>) -> Outcome {
        let (decision, unrestricted, contained) = {
            let p = self.policy.read().unwrap();
            (p.check(&action), p.unrestricted, p.contained && matches!(action, Action::Command(_) | Action::Connect { .. }))
        };
        let mut event = GuardEvent {
            id: 0,
            session: self.session.clone(),
            at: now_ms(),
            layer: layer.into(),
            unrestricted,
            action: name.into(),
            target: truncate(target, 600),
            verdict: decision.verdict,
            rule: decision.rule.clone(),
            reason: decision.reason.clone(),
            decided_by: "policy".into(),
            contained,
            sent: 0,
            received: 0,
        };
        event.id = match &self.store {
            Some(s) => s.add_event(&event).unwrap_or(0),
            None => self.next.fetch_add(1, std::sync::atomic::Ordering::SeqCst),
        };
        let mut note = String::new();
        if decision.verdict == Verdict::Ask {
            let host = match &action {
                Action::Connect { host, .. } => Some(host.clone()),
                Action::Fetch(u) => url::Url::parse(u).ok().and_then(|u| u.host_str().map(str::to_string)),
                _ => None,
            };
            let request = ApprovalRequest { id: event.id, session: self.session.clone().unwrap_or_default(), layer: layer.into(), action: name.into(), target: target.into(), reason: decision.reason.clone(), rule: decision.rule.clone(), diff: diff(), host: host.clone(), scope: decision.scope.clone() };
            let answer = tokio::time::timeout(ASK_TIMEOUT, (self.approver)(request)).await.unwrap_or(Answer::no());
            event.decided_by = "you".into();
            event.verdict = Verdict::Allow;
            match answer {
                Answer::Once => {}
                Answer::Session => {
                    if let Some(s) = decision.scope {
                        self.policy.write().unwrap().grants.insert(s);
                    }
                }
                Answer::Host => {
                    if let Some(h) = host {
                        self.remember_host(&h);
                    }
                }
                Answer::Deny { note: n } => {
                    event.verdict = Verdict::Deny;
                    note = n;
                }
            }
            if let Some(s) = &self.store {
                let _ = s.update_event(&event);
            }
        }
        (self.on_event)(event.clone());
        Outcome { event, note }
    }

    /// Saves a later change to an event (byte counts when a connection closes, or a late refusal).
    pub fn update(&self, event: GuardEvent) {
        if let Some(s) = &self.store {
            let _ = s.update_event(&event);
        }
        (self.on_event)(event);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn guard(answers: Vec<Answer>) -> Arc<Guard> {
        let left = Arc::new(std::sync::Mutex::new(answers));
        let approver: Approver = Arc::new(move |_| {
            let a = left.lock().unwrap().pop().expect("an unexpected question");
            Box::pin(async move { a })
        });
        Guard::new(std::env::temp_dir(), None, None, approver, Arc::new(|_| {}))
    }

    #[tokio::test]
    async fn a_session_grant_stops_the_questions_and_a_no_carries_its_note() {
        let g = guard(vec![Answer::Session, Answer::Deny { note: "use tabs".into() }]);
        g.configure(|p| p.permission = Permission::Ask);
        let write = || Action::Write { path: "a.txt".into(), content: String::new() };
        let o = g.decide("tool", "write_file", "a.txt", write(), || None).await;
        assert_eq!((o.event.verdict, o.note.as_str(), o.event.decided_by.as_str()), (Verdict::Deny, "use tabs", "you"));
        assert_eq!(g.decide("tool", "write_file", "a.txt", write(), || None).await.event.verdict, Verdict::Allow);
        assert_eq!(g.decide("tool", "write_file", "b.txt", write(), || None).await.event.rule, "granted");
    }
}
