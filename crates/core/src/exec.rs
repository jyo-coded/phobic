//! Runs the agent's commands: in the OS-enforced sandbox when it is set up, otherwise as a plain child process whose
//! network tools are pointed at the guard's proxy. Output is streamed while the command runs and bounded in memory.

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::sandbox;

/// How commands are held in this project. Decided when a project is opened and then kept: a sandbox that stops
/// working makes commands fail, it never makes them run unprotected.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Containment {
    /// The operating system limits files and network
    Enforced,
    /// Only the guard's checks apply; programs could ignore the proxy
    Basic { reason: String },
}

impl Containment {
    pub fn enforced(&self) -> bool {
        *self == Containment::Enforced
    }

    /// Prepares the sandbox for a project (the first time, this opens the folder to it).
    pub fn for_project(project: &Path) -> Containment {
        if crate::settings::Settings::load().sandbox_off {
            return Containment::Basic { reason: "You switched the sandbox off.".into() };
        }
        match sandbox::check().and_then(|_| sandbox::open_project(project)) {
            Ok(()) => Containment::Enforced,
            Err(e) => Containment::Basic { reason: e.to_string() },
        }
    }
}

pub struct Request<'a> {
    pub command: &'a str,
    pub project: &'a Path,
    pub env: &'a [(String, String)],
    pub timeout: Duration,
    pub containment: &'a Containment,
    /// The project may reach programs on this computer (test servers, databases)
    pub allow_local: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Outcome {
    /// None: stopped (time limit or by the user)
    pub code: Option<i32>,
    pub output: String,
    pub timed_out: bool,
    /// The output shows that the command tried to reach something the sandbox closes off
    pub blocked: Option<Blocked>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Blocked {
    /// A program on this computer (allowed per project)
    Local,
    /// The internet, around the proxy
    Network,
    /// A file or folder outside the project
    Files,
}

pub type OnOutput = Arc<dyn Fn(&str) + Send + Sync>;

/// Output kept for the model and the history; the middle of anything longer is dropped.
const KEEP: usize = 256 * 1024;

/// Text from a byte stream, without splitting characters between two chunks.
#[derive(Default)]
struct Decoder(Vec<u8>);
impl Decoder {
    fn push(&mut self, bytes: &[u8]) -> String {
        self.0.extend_from_slice(bytes);
        let cut = match std::str::from_utf8(&self.0) {
            Ok(_) => self.0.len(),
            Err(e) if e.error_len().is_none() => e.valid_up_to(), // an unfinished character: wait for the rest
            Err(_) => self.0.len(),
        };
        let rest = self.0.split_off(cut);
        let text = String::from_utf8_lossy(&std::mem::replace(&mut self.0, rest)).into_owned();
        text
    }
    fn finish(&mut self) -> String {
        String::from_utf8_lossy(&std::mem::take(&mut self.0)).into_owned()
    }
}

/// Keeps the first and last part of a long output.
#[derive(Default)]
struct Bounded {
    head: String,
    tail: std::collections::VecDeque<char>,
    dropped: usize,
}
impl Bounded {
    fn push(&mut self, s: &str) {
        let room = if self.tail.is_empty() { (KEEP / 2).saturating_sub(self.head.len()) } else { 0 };
        let split = s.char_indices().map(|(i, _)| i).chain([s.len()]).take_while(|i| *i <= room).last().unwrap_or(0);
        self.head.push_str(&s[..split]);
        for c in s[split..].chars() {
            if self.tail.len() >= KEEP / 2 {
                self.tail.pop_front();
                self.dropped += 1;
            }
            self.tail.push_back(c);
        }
    }
    fn finish(self) -> String {
        let tail: String = self.tail.into_iter().collect();
        if self.dropped > 0 {
            format!("{}\n… [{} characters cut] …\n{tail}", self.head, self.dropped)
        } else {
            self.head + &tail
        }
    }
}

/// Colour and cursor codes: useful in a terminal, noise for the model.
pub fn strip_ansi(s: &str) -> String {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(\x07|\x1b\\)|\x1b[@-Z\\-_]").unwrap()).replace_all(s, "").into_owned()
}

#[cfg(windows)]
fn encoded(script: &str) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let data: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// The shell command line for a command. Encoded on Windows, so no quoting rule can change what runs.
#[cfg(windows)]
fn shell_line(command: &str, project: &Path) -> Result<String> {
    // PowerShell falls back to another folder without a word when it can't open the one it was started in: never run
    // anything there. The exit code of the last program, or 1 after a PowerShell error, becomes ours.
    let dir = project.to_string_lossy().replace('\'', "''");
    let script = format!(
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; $OutputEncoding=[Text.Encoding]::UTF8; $ProgressPreference='SilentlyContinue'; try {{ Set-Location -LiteralPath '{dir}' -ErrorAction Stop }} catch {{ [Console]::Error.WriteLine('The project folder cannot be opened: ' + $_); exit 1 }}; $global:LASTEXITCODE=0\n{command}\nif (-not $?) {{ if ($LASTEXITCODE) {{ exit $LASTEXITCODE }} else {{ exit 1 }} }}; exit $LASTEXITCODE"
    );
    let line = format!("powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -OutputFormat Text -EncodedCommand {}", encoded(&script));
    if line.len() > 30_000 {
        bail!("The command is too long. Put it in a script file with write_file and run that.");
    }
    Ok(line)
}

fn blocked_hint(output: &str) -> Option<Blocked> {
    let o = output.to_lowercase();
    let refused = ["10013", "eacces", "forbidden by its access permissions", "permission denied", "access permissions"].iter().any(|s| o.contains(s));
    let connecting = ["connect", "socket", "bind", "port", "listen"].iter().any(|s| o.contains(s));
    if refused && connecting {
        let local = ["127.0.0.1", "localhost", "::1", "0.0.0.0"].iter().any(|s| o.contains(s));
        return Some(if local { Blocked::Local } else { Blocked::Network });
    }
    let no_files = ["access is denied", "access to the path", "permissionerror", "eperm: operation not permitted", "winerror 5]", "read-only file system"].iter().any(|s| o.contains(s));
    no_files.then_some(Blocked::Files)
}

/// Runs a command to its end. Dropping the future stops the whole process tree.
pub async fn run(req: Request<'_>, on_output: OnOutput) -> Result<Outcome> {
    let mut input: Option<Vec<u8>> = None;
    let mut cmd;
    // Python recognises outdated compiled files by the second and the size only: a fix made right after a test run
    // could be tested with the old code. Without these files that can't happen.
    let env: Vec<_> = req.env.iter().cloned().chain([("PYTHONDONTWRITEBYTECODE".to_string(), "1".to_string())]).collect();
    if req.containment.enforced() {
        sandbox::check().context("The sandbox stopped working, so the command was not run")?;
        #[cfg(windows)]
        let line = shell_line(req.command, req.project)?;
        #[cfg(not(windows))]
        let line = req.command.to_string();
        let (c, i) = sandbox::command(&line, req.project, &env, req.allow_local)?;
        cmd = c;
        input = Some(i);
    } else {
        #[cfg(windows)]
        {
            let line = shell_line(req.command, req.project)?;
            let (exe, args) = line.split_once(' ').unwrap();
            cmd = tokio::process::Command::new(exe);
            cmd.args(args.split(' ')).creation_flags(0x0800_0000);
        }
        #[cfg(not(windows))]
        {
            cmd = tokio::process::Command::new("sh");
            cmd.args(["-c", req.command]).process_group(0);
        }
        cmd.current_dir(req.project).envs(env);
    }
    cmd.stdin(if input.as_ref().is_some_and(|i| !i.is_empty()) { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    let mut child = cmd.spawn().context("Could not start the shell")?;

    // the whole process tree lives in a job: when this function returns (or is dropped), anything left is killed
    let tree = crate::job::Tree::of(child.id());
    if let (Some(data), Some(mut stdin)) = (input.filter(|i| !i.is_empty()), child.stdin.take()) {
        stdin.write_all(&data).await.context("Could not hand the command to the sandbox")?;
    }

    let (mut out, mut err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let mut kept = Bounded::default();
    let (mut d_out, mut d_err) = (Decoder::default(), Decoder::default());
    let mut take = |text: String| {
        if !text.is_empty() {
            let text = text.replace("\r\n", "\n");
            kept.push(&text);
            on_output(&text);
        }
    };
    let deadline = tokio::time::sleep(req.timeout);
    tokio::pin!(deadline);
    let (mut b_out, mut b_err) = (vec![0u8; 16 * 1024], vec![0u8; 16 * 1024]);
    let (mut open_out, mut open_err) = (true, true);
    let mut status = None;
    let mut timed_out = false;
    // after the shell itself ended, a background program it left behind may keep the pipes open: don't wait for it
    let mut grace: Option<tokio::time::Instant> = None;
    while (open_out || open_err) && !timed_out {
        let patience = grace.unwrap_or_else(|| tokio::time::Instant::now() + Duration::from_secs(3600));
        tokio::select! {
            n = out.read(&mut b_out), if open_out => match n {
                Ok(0) | Err(_) => open_out = false,
                Ok(n) => take(d_out.push(&b_out[..n])),
            },
            n = err.read(&mut b_err), if open_err => match n {
                Ok(0) | Err(_) => open_err = false,
                Ok(n) => take(d_err.push(&b_err[..n])),
            },
            s = child.wait(), if status.is_none() => {
                status = s.ok();
                grace = Some(tokio::time::Instant::now() + Duration::from_millis(400));
            }
            _ = tokio::time::sleep_until(patience), if grace.is_some() => break,
            _ = &mut deadline => timed_out = true,
        }
    }
    take(d_out.finish());
    take(d_err.finish());
    if timed_out {
        drop(tree);
        let _ = child.start_kill();
        let output = kept.finish();
        return Ok(Outcome { code: None, output, timed_out: true, blocked: None });
    }
    let status = match status {
        Some(s) => s,
        None => child.wait().await?,
    };
    drop(tree);
    let output = kept.finish();
    let code = status.code().unwrap_or(-1);
    if req.containment.enforced() && code == sandbox::HELPER_FAILED && output.contains("sandbox: ") {
        bail!("{}", output.lines().find(|l| l.starts_with("sandbox: ")).unwrap_or(&output).trim_start_matches("sandbox: "));
    }
    let blocked = if req.containment.enforced() && code != 0 { blocked_hint(&output) } else { None };
    Ok(Outcome { code: Some(code), output, timed_out: false, blocked })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn basic(command: &str, timeout_s: u64) -> Outcome {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(run(
            Request { command, project: &std::env::temp_dir(), env: &[], timeout: Duration::from_secs(timeout_s), containment: &Containment::Basic { reason: String::new() }, allow_local: false },
            Arc::new(|_| {}),
        ))
        .unwrap()
    }

    #[test]
    fn decoder_keeps_characters_whole() {
        let mut d = Decoder::default();
        let bytes = "añ€😀".as_bytes();
        let text: String = bytes.iter().map(|b| d.push(&[*b])).collect::<String>() + &d.finish();
        assert_eq!(text, "añ€😀");
        let mut bad = Decoder::default();
        assert_eq!(bad.push(b"a\xffb"), "a\u{fffd}b");
    }

    #[test]
    fn long_output_keeps_both_ends() {
        let mut b = Bounded::default();
        b.push("START");
        for _ in 0..KEEP {
            b.push("é");
        }
        b.push("END");
        let s = b.finish();
        assert!(s.starts_with("START") && s.ends_with("END") && s.contains("characters cut") && s.len() < 3 * KEEP);
    }

    #[test]
    fn ansi_codes_are_removed() {
        assert_eq!(strip_ansi("\x1b[1;31mred\x1b[0m \x1b]8;;x\x07link\x1b]8;;\x07"), "red link");
    }

    #[cfg(windows)]
    #[test]
    fn exit_codes_quotes_and_unicode_survive() {
        let o = basic("cmd /c exit 3", 30);
        assert_eq!(o.code, Some(3));
        let o = basic("Write-Output \"it's `\"quoted`\" ünï ✓\"", 30);
        assert_eq!((o.code, o.output.trim()), (Some(0), "it's \"quoted\" ünï ✓"));
        assert_eq!(basic("Get-Item C:\\nope-nope", 30).code, Some(1));
    }

    #[cfg(windows)]
    #[test]
    fn commands_start_in_the_project() {
        let dir = std::env::temp_dir().join(format!("agent cwd 'test' {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let run_in = |p: &Path| rt.block_on(run(Request { command: "(Get-Location).Path; cmd /c cd", project: p, env: &[], timeout: Duration::from_secs(30), containment: &Containment::Basic { reason: String::new() }, allow_local: false }, Arc::new(|_| {})));
        let out = run_in(&dir).unwrap().output;
        assert_eq!(out.lines().filter(|l| l.trim().ends_with(&dir.file_name().unwrap().to_string_lossy().to_string())).count(), 2, "{out}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn slow_commands_are_stopped_with_their_children() {
        let t = std::time::Instant::now();
        let o = basic("Write-Output started; cmd /c ping -n 30 127.0.0.1", 3);
        assert!(o.timed_out && o.output.contains("started") && t.elapsed().as_secs() < 10);
    }

    #[cfg(windows)]
    #[test]
    fn a_leftover_background_program_does_not_hold_the_command() {
        let t = std::time::Instant::now();
        let o = basic("Start-Process -NoNewWindow ping -ArgumentList '-n','30','127.0.0.1'; Write-Output done", 25);
        assert!(!o.timed_out && o.output.contains("done") && t.elapsed().as_secs() < 12, "{o:?} {:?}", t.elapsed());
    }

    #[cfg(unix)]
    #[test]
    fn commands_on_unix() {
        assert_eq!(basic("exit 3", 30).code, Some(3));
        let o = basic("echo \"it's \\\"quoted\\\" ünï ✓\"; pwd", 30);
        let here = std::env::temp_dir().canonicalize().unwrap();
        assert_eq!((o.code, o.output.trim()), (Some(0), format!("it's \"quoted\" ünï ✓\n{}", here.display()).as_str()));
        let t = std::time::Instant::now();
        let o = basic("echo started; sleep 30", 3);
        assert!(o.timed_out && o.output.contains("started") && t.elapsed().as_secs() < 10);
        let t = std::time::Instant::now();
        let o = basic("sleep 30 & echo done", 25);
        assert!(!o.timed_out && o.output.contains("done") && t.elapsed().as_secs() < 12, "{o:?} {:?}", t.elapsed());
    }

    #[test]
    fn blocked_hints() {
        assert_eq!(blocked_hint("Error: connect EACCES 127.0.0.1:5432"), Some(Blocked::Local));
        assert_eq!(blocked_hint("[WinError 10013] An attempt was made to access a socket in a way forbidden by its access permissions"), Some(Blocked::Network));
        assert_eq!(blocked_hint("Access to the path 'C:\\x' is denied."), Some(Blocked::Files));
        assert_eq!(blocked_hint("2 tests failed"), None);
    }
}
