//! OS-enforced sandbox for the commands the agent runs.
//!
//! What Windows enforces, once the one-time admin setup has run:
//! - **Own account.** Commands run as a separate local account. Your profile (SSH keys, browser data, documents) is
//!   unreadable to it by Windows' own file permissions, not by our rules.
//! - **Write-restricted token.** That account could still write to folders open to every signed-in user (Windows'
//!   default outside the profile), so each command also gets a token that can only write where a per-project
//!   capability SID was granted: the project folder and the sandbox's own scratch folder.
//! - **Network filters.** Windows blocks the account from every address, IPv4 and IPv6 (Windows Filtering Platform,
//!   plus a visible Windows Firewall rule as a second layer). The only exit is the guard's proxy on this computer, so
//!   programs that ignore proxy settings simply cannot connect.
//! - **Private window station.** Commands can't see or type into your windows, or read your clipboard.
//!
//! Known limits, shown in the app's self-test:
//! - Windows answers name lookups and sends pings itself, for every account, so a little data can still leave the
//!   computer that way. The guard asks before commands that do either.
//! - Commands can read (not change) the other projects you opened in the app.
//!
//! This crate is deliberately small and separate from the app: it holds all the security-critical Win32 code.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[cfg(unix)]
pub mod unix;
#[cfg(windows)]
pub mod wfp;
#[cfg(windows)]
pub mod win;

// The names of the accounts and of their group, the one of the firewall rule (`win.rs`), and what the capability SIDs are
// made from are older than the product's name. They stay: existing installations were set up with them, and with other
// names their accounts, rules and folder permissions would be lost without a word.

/// The two accounts. Both are cut off from the network; the second may also reach other programs on this computer
/// (test servers, local databases) when a project allows it.
pub const ACCOUNT_STRICT: &str = "AgentSandbox";
pub const ACCOUNT_LOCAL: &str = "AgentSandboxLocal";

/// Both accounts belong to this group. Folder access is granted to the group, so a command's token can treat the
/// account's own SID as trusted (its private pipes need that) without opening any folder by it.
pub const GROUP: &str = "AgentSandboxUsers";

/// Loopback ports the firewall leaves open for the guard's proxy. Each running app takes one.
pub const PROXY_PORT_FIRST: u16 = 48910;
pub const PROXY_PORT_LAST: u16 = 48919;

/// What to run inside the sandbox.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunRequest {
    pub cmdline: String,
    pub cwd: String,
    /// Applied over the sandbox account's default environment
    pub env: BTreeMap<String, String>,
    /// Capability SIDs that may write (project folder, scratch folder)
    pub caps: Vec<String>,
    /// The capability every sandboxed process carries; opens the private desktop to it
    pub shared_cap: String,
}

/// Sent to `phobic-sandbox launch` on stdin by the app.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchRequest {
    pub account: String,
    pub password: String,
    /// The helper's copy that the sandbox account may execute
    pub runner: String,
    pub run: RunRequest,
}

/// Sent to the elevated setup through a protected file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetupRequest {
    /// (account name, password)
    pub accounts: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SetupResult {
    pub ok: bool,
    pub error: String,
    pub steps: Vec<String>,
}

/// One self-test check, run from inside the sandbox.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Probe {
    pub id: String,
    /// What was attempted
    pub what: String,
    /// true: the safeguard held (or the allowed action worked)
    pub pass: bool,
    /// Not closed, and we know it: shown as a limit rather than a failure
    #[serde(default)]
    pub known_limit: bool,
    pub detail: String,
}

/// A stable, made-up SID for a folder. Windows never issues this form to a real account, so granting it gives access
/// to nothing but processes whose token we put it into.
pub fn capability_sid(name: &str) -> String {
    use sha2::{Digest, Sha256};
    let h = Sha256::digest(format!("agent-sandbox-capability:{}", name.to_lowercase()).as_bytes());
    let n = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
    format!("S-1-5-21-{}-{}-{}-{}", n(0), n(4), n(8), n(12))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_sids_are_stable_and_distinct() {
        assert_eq!(capability_sid(r"C:\a"), capability_sid(r"c:\A"));
        assert_ne!(capability_sid(r"C:\a"), capability_sid(r"C:\b"));
        assert!(capability_sid("x").starts_with("S-1-5-21-"));
    }
}
