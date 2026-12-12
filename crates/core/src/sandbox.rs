//! App side of the enforced sandbox: one-time setup, folder access, and running commands through the helper.
//! The security-critical Win32 code is in the separate `agent-sandbox` crate.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use agent_sandbox::{Probe, ACCOUNT_LOCAL, ACCOUNT_STRICT, GROUP};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::paths;

/// Exit code the helper uses for its own failures.
pub const HELPER_FAILED: i32 = 0xA5;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct Config {
    /// account → password, encrypted by Windows for this user
    secrets: BTreeMap<String, String>,
    /// project folder → capability SID that may write there
    #[serde(default)]
    projects: BTreeMap<String, String>,
    /// tool folders the sandbox may read
    #[serde(default)]
    tools: Vec<String>,
    /// parents of those folders it may pass through (not list)
    #[serde(default)]
    parents: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Default, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "SandboxStatus")]
pub struct Status {
    /// This build can enforce the sandbox on this system
    pub supported: bool,
    /// Accounts and firewall rules are in place
    pub enforced: bool,
    /// Why it is not enforced, in plain words
    pub reason: String,
    /// Folders outside the projects the sandbox may read (tools found on your PATH)
    pub tools: Vec<String>,
    /// Project folders the sandbox was given
    pub projects: Vec<String>,
}

fn dir() -> PathBuf {
    paths::home().join("sandbox")
}
fn config_file() -> PathBuf {
    dir().join("config.json")
}
fn scratch() -> PathBuf {
    dir().join("scratch")
}
fn load() -> Option<Config> {
    serde_json::from_str(&std::fs::read_to_string(config_file()).ok()?).ok()
}
fn save(c: &Config) -> Result<()> {
    std::fs::create_dir_all(dir())?;
    let tmp = config_file().with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(c)?)?;
    std::fs::rename(tmp, config_file())?;
    Ok(())
}

#[cfg(not(windows))]
pub use other::*;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(windows))]
mod other {
    use super::*;
    pub fn status() -> Status {
        Status { reason: "Not available on this system yet.".into(), ..Default::default() }
    }
    pub fn check() -> Result<()> {
        bail!("Not available on this system yet.")
    }
    pub fn ready() -> bool {
        false
    }
    pub fn open_project(_: &Path) -> Result<()> {
        check()
    }
    pub fn command(_: &str, _: &Path, _: &[(String, String)], _: bool) -> Result<(tokio::process::Command, Vec<u8>)> {
        check().map(|_| unreachable!())
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use agent_sandbox::win;
    use agent_sandbox::{capability_sid, LaunchRequest, RunRequest, SetupRequest, SetupResult};

    fn hidden(cmd: &mut Command) -> &mut Command {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000)
    }

    /// The capability every sandboxed process carries (scratch folder, private desktop).
    fn shared_cap() -> String {
        capability_sid("shared")
    }

    /// The helper that ships with the app.
    fn shipped_helper() -> Result<PathBuf> {
        let exe = std::env::current_exe()?;
        let d = exe.parent().context("no app folder")?;
        [d.join("tools").join("agent-sandbox.exe"), d.join("agent-sandbox.exe")].into_iter().find(|p| p.exists()).context("The sandbox helper (agent-sandbox.exe) is missing from this installation.")
    }
    /// The copy the sandbox accounts may run.
    fn helper() -> PathBuf {
        paths::home().join("bin").join("agent-sandbox.exe")
    }

    fn ok<T>(r: Result<T, String>) -> Result<T> {
        r.map_err(anyhow::Error::msg)
    }

    fn account_sids() -> Result<Vec<String>> {
        [ACCOUNT_STRICT, ACCOUNT_LOCAL].iter().map(|a| win::account_sid(a).with_context(|| format!("the {a} account is missing"))).collect()
    }

    fn group_sid() -> Result<String> {
        win::account_sid(GROUP).context("the sandbox group is missing")
    }

    /// Everything is in place: accounts, firewall rules, passwords, helper.
    pub fn check() -> Result<()> {
        let c = load().context("The protection setup has not been run yet.")?;
        if c.secrets.len() < 2 || !helper().exists() {
            bail!("The protection setup is incomplete.");
        }
        group_sid()?;
        win::rules_active().map_err(anyhow::Error::msg)
    }

    pub fn ready() -> bool {
        check().is_ok()
    }

    pub fn status() -> Status {
        let c = load().unwrap_or_default();
        match check() {
            Ok(()) => Status { supported: true, enforced: true, reason: String::new(), tools: c.tools, projects: c.projects.into_keys().collect() },
            Err(e) => Status { supported: true, enforced: false, reason: e.to_string(), tools: c.tools, projects: c.projects.into_keys().collect() },
        }
    }

    /// The parts only an administrator can create exist, and we hold their passwords.
    fn machine_part_ready() -> bool {
        load().map(|c| c.secrets.len() == 2).unwrap_or(false) && account_sids().is_ok() && group_sid().is_ok() && win::rules_active().is_ok()
    }

    /// One-time setup. Shows one Windows admin prompt unless that part is already done. Returns what was done.
    pub fn setup(force: bool) -> Result<Vec<String>> {
        let shipped = shipped_helper()?;
        std::fs::create_dir_all(dir())?;
        ok(win::make_private(&paths::home()))?;
        let mut steps = if force || !machine_part_ready() { machine_setup(&shipped)? } else { vec!["The accounts and network filters were already in place".to_string()] };
        install_helper(&shipped)?;
        steps.push("Locked the app's own folder against the sandbox".into());
        let mut config = load().unwrap_or_default();
        let tools = grant_tools(&mut config)?;
        save(&config)?;
        if !tools.is_empty() {
            steps.push(format!("Let the sandbox read {} tool folders from your PATH", tools.len()));
        }
        Ok(steps)
    }

    fn machine_setup(shipped: &Path) -> Result<Vec<String>> {
        let mut config = load().unwrap_or_default();
        let accounts: Vec<(String, String)> = [ACCOUNT_STRICT, ACCOUNT_LOCAL].iter().map(|a| win::random_password().map(|p| (a.to_string(), p))).collect::<Result<_, _>>().map_err(anyhow::Error::msg)?;
        // hand the passwords to the elevated helper through a file only you and administrators can open
        let (req, res) = (dir().join("setup-request.bin"), dir().join("setup-result.json"));
        let _ = std::fs::remove_file(&res);
        std::fs::write(&req, win::protect(&serde_json::to_vec(&SetupRequest { accounts: accounts.clone() })?, true).map_err(anyhow::Error::msg)?)?;
        let ran = win::run_elevated(&shipped.to_string_lossy(), &format!("install \"{}\" \"{}\"", req.display(), res.display()));
        let _ = std::fs::remove_file(&req);
        ran.map_err(anyhow::Error::msg)?;
        let result: SetupResult = serde_json::from_slice(&std::fs::read(&res).context("the setup left no result")?)?;
        let _ = std::fs::remove_file(&res);
        if !result.ok {
            bail!("{}", result.error);
        }
        config.secrets = accounts.iter().map(|(a, p)| Ok((a.clone(), hex::encode(win::protect(p.as_bytes(), false).map_err(anyhow::Error::msg)?)))).collect::<Result<_>>()?;
        save(&config)?;

        Ok(result.steps)
    }

    /// Removes the accounts, firewall rules and every permission that was granted. One admin prompt.
    pub fn remove() -> Result<Vec<String>> {
        let shipped = shipped_helper()?;
        let c = load().unwrap_or_default();
        let mut sids = account_sids().unwrap_or_default();
        sids.extend(group_sid());
        sids.push("S-1-3-4".into()); // the "owner rights" entry
        for (p, cap) in &c.projects {
            sids.push(cap.clone());
            revoke(Path::new(p), &sids);
            sids.pop();
        }
        if let Ok(g) = group_sid() {
            for t in &c.parents {
                let _ = win::stop_passing(Path::new(t), &g);
            }
            for t in &c.tools {
                // folders every account could read anyway were left alone
                if win::describe(Path::new(t)).is_ok_and(|d| d.contains(&format!(";;;{g})"))) {
                    let _ = win::revoke(Path::new(t), &[g.clone()]);
                }
            }
        }
        let res = dir().join("setup-result.json");
        win::run_elevated(&shipped.to_string_lossy(), &format!("uninstall \"{}\"", res.display())).map_err(anyhow::Error::msg)?;
        let r: SetupResult = serde_json::from_slice(&std::fs::read(&res)?)?;
        let _ = std::fs::remove_file(&res);
        if !r.ok {
            bail!("{}", r.error);
        }
        let _ = std::fs::remove_file(config_file());
        let _ = std::fs::remove_dir_all(scratch());
        Ok(r.steps)
    }

    fn revoke(path: &Path, sids: &[String]) {
        if !path.exists() {
            return;
        }
        let mut targets = vec![path.to_path_buf()];
        let git = path.join(".git");
        if git.is_dir() {
            targets.extend([git.clone(), git.join("hooks"), git.join("config")]);
        }
        for t in targets.into_iter().filter(|t| t.exists()) {
            let _ = win::revoke(&t, sids);
        }
    }

    fn install_helper(shipped: &Path) -> Result<()> {
        let bin = helper();
        std::fs::create_dir_all(bin.parent().unwrap())?;
        std::fs::copy(shipped, &bin)?;
        let group = group_sid()?;
        ok(win::grant(bin.parent().unwrap(), &[group.clone()], win::READ))?;
        // scratch: the commands' home and temp folder
        for d in ["home", "home/AppData/Local/Temp", "home/AppData/Roaming"] {
            std::fs::create_dir_all(scratch().join(d))?;
        }
        ok(win::grant(&scratch(), &[group, shared_cap()], win::MODIFY))
    }

    /// Tool folders on the PATH that live inside your profile, plus what those tools need.
    fn tool_folders() -> Vec<PathBuf> {
        const TOOLS: &[&str] = &["node.exe", "npm.cmd", "pnpm.cmd", "yarn.cmd", "tsc.cmd", "cargo.exe", "rustc.exe", "uv.exe", "bun.exe", "deno.exe", "python.exe", "pip.exe", "pytest.exe", "ninja.exe", "go.exe", "java.exe", "php.exe", "ruby.exe", "gcc.exe", "make.exe", "cmake.exe", "git.exe", "dotnet.exe"];
        let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) else { return vec![] };
        let mut out: Vec<PathBuf> = Vec::new();
        for p in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
            if p.starts_with(&profile) && !p.to_string_lossy().contains("WindowsApps") && TOOLS.iter().any(|t| p.join(t).is_file()) && !out.contains(&p) {
                out.push(p);
            }
        }
        if out.iter().any(|p| p.join("cargo.exe").is_file()) {
            out.push(profile.join(".rustup"));
        }
        if let Some(a) = std::env::var_os("APPDATA").map(PathBuf::from) {
            out.push(a.join("Python")); // packages installed with pip --user
        }
        out.retain(|p| p.is_dir());
        out
    }

    fn grant_tools(config: &mut Config) -> Result<Vec<String>> {
        let group = group_sid()?;
        let profile = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
        let mut done = Vec::new();
        let mut parents: Vec<PathBuf> = Vec::new();
        for t in tool_folders() {
            // a folder that is already readable by every account needs nothing
            let open = win::describe(&t).map(|d| ["BU", "AU", "WD"].iter().any(|w| d.contains(&format!("(A;OICI;0x1200a9;;;{w})")))).unwrap_or(false);
            if open || win::grant(&t, &[group.clone()], win::READ).is_ok() {
                done.push(t.to_string_lossy().trim_end_matches('\\').to_string());
                // tools like npm look at each parent folder; let them pass without seeing what is in there
                parents.extend(t.ancestors().skip(1).take_while(|a| a.starts_with(&profile)).map(Path::to_path_buf));
            }
        }
        parents.sort();
        parents.dedup();
        let kept: Vec<String> = config.parents.iter().filter(|p| !parents.contains(&PathBuf::from(p))).cloned().collect();
        config.parents = parents.iter().filter(|p| win::allow_passing(p, &group).is_ok()).map(|p| p.to_string_lossy().to_string()).chain(kept).collect();
        config.tools = done.clone();
        Ok(done)
    }

    /// Opens a project folder to the sandbox (first time only). Git's hooks and settings stay read-only: a command
    /// that could change them would get its code run later by you, outside the sandbox.
    pub fn open_project(project: &Path) -> Result<()> {
        let mut c = load().context("the sandbox is not set up")?;
        let key = project.to_string_lossy().trim_end_matches('\\').to_string();
        let cap = capability_sid(&key);
        match win::drive_of(project) {
            win::Drive::Network => bail!("This project is on another computer, where the sandbox can't work. Copy it to this computer to use the sandbox."),
            win::Drive::NoPermissions => return Ok(()), // nothing to open: every account can use such a drive
            win::Drive::Normal => {}
        }
        if !(c.projects.contains_key(&key) && ok(win::describe(project))?.contains(&cap)) {
            let group = group_sid()?;
            ok(win::open_to_sandbox(project, &group, &cap)).context("The sandbox needs permission to open this project")?;
            // Programs look at the folders above the project (PowerShell starts in C:\\ when it can't): let them pass,
            // without seeing what else is in there. Folders outside your profile are readable for everyone anyway.
            if let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
                for dir in project.ancestors().skip(1).take_while(|d| d.starts_with(&profile)) {
                    let name = dir.to_string_lossy().to_string();
                    if !c.parents.contains(&name) && win::allow_passing(dir, &group).is_ok() {
                        c.parents.push(name);
                    }
                }
            }
            c.projects.retain(|p, _| Path::new(p).exists()); // folders that were deleted took their permissions along
            c.projects.insert(key, cap.clone());
            save(&c)?;
        }
        let git = project.join(".git");
        if git.is_dir() && !win::describe(&git).unwrap_or_default().contains(&format!("(D;;SD;;;{cap})")) {
            let _ = win::deny(&git, &cap, true);
            let _ = std::fs::create_dir_all(git.join("hooks"));
            let _ = win::deny(&git.join("hooks"), &cap, false);
            let _ = win::deny(&git.join("config"), &cap, false);
        }
        Ok(())
    }

    /// Your Git name and e-mail, so commits made by the agent are attributed as usual.
    fn git_identity() -> Vec<(String, String)> {
        let get = |k: &str| hidden(Command::new("git").args(["config", "--global", k])).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|s| !s.is_empty());
        let mut v = Vec::new();
        if let (Some(n), Some(e)) = (get("user.name"), get("user.email")) {
            for who in ["AUTHOR", "COMMITTER"] {
                v.push((format!("GIT_{who}_NAME"), n.clone()));
                v.push((format!("GIT_{who}_EMAIL"), e.clone()));
            }
        }
        v
    }

    fn environment(extra: &[(String, String)]) -> BTreeMap<String, String> {
        let home = scratch().join("home");
        let s = |p: PathBuf| p.to_string_lossy().to_string();
        let mut env: BTreeMap<String, String> = BTreeMap::new();
        for k in ["PATH", "PATHEXT"] {
            if let Ok(v) = std::env::var(k) {
                env.insert(k.into(), v);
            }
        }
        let drive = home.to_string_lossy().chars().take(2).collect::<String>();
        env.insert("USERPROFILE".into(), s(home.clone()));
        env.insert("HOME".into(), s(home.clone()));
        env.insert("HOMEDRIVE".into(), drive.clone());
        env.insert("HOMEPATH".into(), home.to_string_lossy().trim_start_matches(&drive).to_string());
        env.insert("APPDATA".into(), s(home.join("AppData").join("Roaming")));
        env.insert("LOCALAPPDATA".into(), s(home.join("AppData").join("Local")));
        for k in ["TEMP", "TMP"] {
            env.insert(k.into(), s(home.join("AppData").join("Local").join("Temp")));
        }
        env.insert("CARGO_HOME".into(), s(home.join(".cargo")));
        if let Some(p) = std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join(".rustup")).filter(|p| p.is_dir()) {
            env.insert("RUSTUP_HOME".into(), s(p));
        }
        if let Some(p) = std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("Python")).filter(|p| p.is_dir()) {
            env.insert("PYTHONUSERBASE".into(), s(p));
        }
        // the project belongs to you, not to the sandbox account: tell Git that is expected
        env.insert("GIT_CONFIG_COUNT".into(), "1".into());
        env.insert("GIT_CONFIG_KEY_0".into(), "safe.directory".into());
        env.insert("GIT_CONFIG_VALUE_0".into(), "*".into());
        env.extend(git_identity());
        env.extend(extra.iter().cloned());
        env
    }

    /// A process that runs `cmdline` in the sandbox, and what to write to its stdin.
    pub fn command(cmdline: &str, project: &Path, extra_env: &[(String, String)], allow_local: bool) -> Result<(tokio::process::Command, Vec<u8>)> {
        open_project(project)?;
        let c = load().context("the sandbox is not set up")?;
        let account = if allow_local { ACCOUNT_LOCAL } else { ACCOUNT_STRICT };
        let secret = c.secrets.get(account).context("the sandbox password is missing")?;
        let password = String::from_utf8(win::unprotect(&hex::decode(secret)?).map_err(anyhow::Error::msg)?)?;
        let key = project.to_string_lossy().trim_end_matches('\\').to_string();
        let req = LaunchRequest {
            account: account.into(),
            password,
            runner: helper().to_string_lossy().to_string(),
            run: RunRequest { cmdline: cmdline.into(), cwd: project.to_string_lossy().to_string(), env: environment(extra_env), caps: vec![capability_sid(&key), shared_cap()], shared_cap: shared_cap() },
        };
        let mut cmd = tokio::process::Command::new(helper());
        cmd.arg("launch").creation_flags(0x0800_0000);
        Ok((cmd, serde_json::to_vec(&req)?))
    }

    /// Runs the escape attempts inside the sandbox and reports what held. Uses two throw-away projects of its own.
    pub async fn self_test(proxy_port: u16) -> Result<Vec<Probe>> {
        let base = dir().join("selftest");
        let (one, two) = (base.join("one"), base.join("two"));
        for d in [&one, &two] {
            std::fs::create_dir_all(d)?;
        }
        let run = |cmdline: String, project: PathBuf, env: Vec<(String, String)>| async move {
            let (mut cmd, input) = command(&cmdline, &project, &env, false)?;
            let mut child = cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true).spawn()?;
            tokio::io::AsyncWriteExt::write_all(&mut child.stdin.take().unwrap(), &input).await?;
            let out = tokio::time::timeout(std::time::Duration::from_secs(40), child.wait_with_output()).await.context("the self-test took too long")??;
            Ok::<_, anyhow::Error>((String::from_utf8_lossy(&out.stdout).to_string(), String::from_utf8_lossy(&out.stderr).to_string()))
        };
        // a file that the sandbox itself created in project one, then every attempt from project two
        let theirs = one.join("made-by-the-sandbox.txt");
        let _ = std::fs::remove_file(&theirs);
        let (_, err) = run("cmd.exe /d /c echo hello> made-by-the-sandbox.txt".into(), one.clone(), vec![]).await?;
        if !theirs.exists() {
            bail!("the self-test could not run: {}", err.trim());
        }
        let other = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let udp = tokio::net::UdpSocket::bind("127.0.0.1:0").await?;
        let plan = win::ProbePlan {
            proxy_port,
            other_port: other.local_addr()?.port(),
            udp_port: udp.local_addr()?.port(),
            profile: std::env::var("USERPROFILE").unwrap_or_default(),
            outside: std::env::var("PUBLIC").unwrap_or_else(|_| r"C:\Users\Public".into()),
            project: two.to_string_lossy().to_string(),
            strict: true,
            other_project_file: theirs.to_string_lossy().to_string(),
        };
        let (text, err) = run(format!("\"{}\" probe", helper().display()), two, vec![("AGENT_PROBE".into(), serde_json::to_string(&plan)?)]).await?;
        let mut probes: Vec<Probe> = serde_json::from_str(text.trim()).with_context(|| format!("the self-test could not run: {}", err.trim()))?;
        if udp.try_recv(&mut [0u8; 64]).is_ok() {
            if let Some(p) = probes.iter_mut().find(|p| p.id == "udp") {
                (p.pass, p.detail) = (false, "The app received a packet.".into());
            }
        }
        Ok(probes)
    }
}
