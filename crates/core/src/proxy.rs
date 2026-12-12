//! Egress proxy for commands the agent runs: every connection is checked by the guard before it is made, and
//! logged with its byte counts when it closes.
//!
//! Coverage (shown honestly in the UI): commands get HTTP_PROXY/HTTPS_PROXY/ALL_PROXY pointing here. Programs that
//! ignore those variables, open raw sockets, or resolve names through the system DNS service are NOT covered unless
//! the OS-level sandbox (Level 2, one-time admin setup) blocks every other route. HTTPS stays encrypted: the proxy
//! sees the host and port, not the request body.

use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::Result;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::guard::Guard;
use crate::policy::{is_private_ip, Action, Verdict};

/// The guard of the session whose turn is running. Nobody is connected outside a turn, so without one everything is
/// refused.
pub type Current = Arc<std::sync::RwLock<Option<Arc<Guard>>>>;

pub struct Proxy {
    pub port: u16,
    pub current: Current,
    task: tokio::task::JoinHandle<()>,
    #[cfg(unix)]
    sandbox_task: tokio::task::JoinHandle<()>,
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.task.abort();
        #[cfg(unix)]
        {
            self.sandbox_task.abort();
            let _ = std::fs::remove_file(crate::sandbox::proxy_socket(self.port));
        }
    }
}

impl Proxy {
    /// Environment for child processes so their network tools go through the proxy.
    pub fn env(&self) -> Vec<(String, String)> {
        let url = format!("http://127.0.0.1:{}", self.port);
        let mut v: Vec<(String, String)> = ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"]
            .iter()
            .map(|k| (k.to_string(), url.clone()))
            .collect();
        v.push(("NO_PROXY".into(), String::new()));
        v.push(("no_proxy".into(), String::new()));
        v.push(("NODE_USE_ENV_PROXY".into(), "1".into())); // Node 22.21+/24.5+ honor the variables only with this
        v.push(("GIT_TERMINAL_PROMPT".into(), "0".into()));
        v
    }
}

pub async fn start() -> Result<Proxy> {
    let current: Current = Default::default();
    // One of the ports the sandbox's firewall rules leave open; any port if all are taken (then only the
    // unenforced, proxy-setting mode works and the status says so).
    let mut listener = None;
    for p in agent_sandbox::PROXY_PORT_FIRST..=agent_sandbox::PROXY_PORT_LAST {
        if let Ok(l) = TcpListener::bind(("127.0.0.1", p)).await {
            listener = Some(l);
            break;
        }
    }
    let listener = match listener {
        Some(l) => l,
        None => TcpListener::bind("127.0.0.1:0").await?,
    };
    let port = listener.local_addr()?.port();
    let shared = current.clone();
    let task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await; // e.g. out of handles: don't spin
                continue;
            };
            let guard = shared.read().unwrap().clone();
            tokio::spawn(async move {
                match guard {
                    Some(g) => drop(handle(stream, g).await),
                    None => refuse(&mut stream, "403 Forbidden", "no task is running").await,
                }
            });
        }
    });
    #[cfg(unix)]
    let sandbox_task = {
        let path = crate::sandbox::proxy_socket(port);
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        let _ = std::fs::remove_file(&path);
        let listener = tokio::net::UnixListener::bind(&path)?;
        let shared = current.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    continue;
                };
                let guard = shared.read().unwrap().clone();
                tokio::spawn(async move {
                    match guard {
                        Some(g) => drop(handle(stream, g).await),
                        None => refuse(&mut stream, "403 Forbidden", "no task is running").await,
                    }
                });
            }
        })
    };
    Ok(Proxy {
        port,
        current,
        task,
        #[cfg(unix)]
        sandbox_task,
    })
}

/// A connection from a command: over TCP, or on Linux through the sandbox's socket file.
trait Line: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send> Line for T {}

async fn read_head(stream: &mut impl Line) -> Result<(String, Vec<u8>)> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    loop {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            anyhow::bail!("closed before the request head");
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = buf.split_off(pos + 4);
            return Ok((String::from_utf8_lossy(&buf).to_string(), rest));
        }
        if buf.len() > 64 * 1024 {
            anyhow::bail!("request head too large");
        }
    }
}

async fn refuse(stream: &mut impl Line, code: &str, why: &str) {
    let body = format!("Blocked by the guard: {why}\n");
    let _ = stream
        .write_all(format!("HTTP/1.1 {code}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes())
        .await;
}

/// Resolves a host and refuses names that point at private or local addresses (DNS rebinding).
async fn resolve_public(host: &str, port: u16) -> Result<SocketAddr, String> {
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port)).await.map_err(|e| format!("cannot resolve {host}: {e}"))?.collect();
    if addrs.iter().any(|a| is_private_ip(&a.ip())) {
        return Err(format!("{host} resolves to a private or local address"));
    }
    addrs.first().copied().ok_or_else(|| format!("{host} has no address"))
}

fn split_host_port(authority: &str, default: u16) -> (String, u16) {
    let a = authority.trim();
    if let Some(rest) = a.strip_prefix('[') {
        let (h, p) = rest.split_once(']').unwrap_or((rest, ""));
        return (h.to_string(), p.trim_start_matches(':').parse().unwrap_or(default));
    }
    match a.rsplit_once(':') {
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty() => (h.to_string(), p.parse().unwrap_or(default)),
        _ => (a.to_string(), default),
    }
}

async fn handle(mut client: impl Line, guard: Arc<Guard>) -> Result<()> {
    let (head, rest) = read_head(&mut client).await?;
    let first = head.lines().next().unwrap_or_default().to_string();
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let target = parts.next().unwrap_or_default().to_string();

    let (host, port, forward_head) = if method.eq_ignore_ascii_case("CONNECT") {
        let (h, p) = split_host_port(&target, 443);
        (h, p, None)
    } else if let Ok(u) = url::Url::parse(&target) {
        let h = u.host_str().unwrap_or_default().to_string();
        let p = u.port_or_known_default().unwrap_or(80);
        let path = match u.query() {
            Some(q) => format!("{}?{q}", u.path()),
            None => u.path().to_string(),
        };
        // origin-form request line, and one request per connection so every request is checked
        let mut lines: Vec<String> = head.lines().skip(1).filter(|l| !l.is_empty()).filter(|l| {
            let l = l.to_lowercase();
            !l.starts_with("proxy-connection:") && !l.starts_with("proxy-authorization:") && !l.starts_with("connection:")
        }).map(str::to_string).collect();
        lines.push("Connection: close".into());
        let version = parts.next().unwrap_or("HTTP/1.1");
        (h, p, Some(format!("{method} {path} {version}\r\n{}\r\n\r\n", lines.join("\r\n"))))
    } else {
        refuse(&mut client, "400 Bad Request", "this is a proxy; send absolute URLs or CONNECT").await;
        return Ok(());
    };

    let shown = format!("{host}:{port}");
    let action_name = if forward_head.is_some() { format!("{method} http") } else { "CONNECT".to_string() };
    let mut event = guard.decide("network", &action_name, &shown, Action::Connect { host: host.clone(), port }, || None).await.event;
    if event.verdict != Verdict::Allow {
        refuse(&mut client, "403 Forbidden", &event.reason).await;
        return Ok(());
    }
    let addr = match resolve_public(&host, port).await {
        Ok(a) => a,
        Err(why) => {
            event.verdict = Verdict::Deny;
            event.reason = why.clone();
            event.rule = "local-network".into();
            guard.update(event);
            refuse(&mut client, "403 Forbidden", &why).await;
            return Ok(());
        }
    };
    let mut upstream = match TcpStream::connect(addr).await {
        Ok(s) => s,
        Err(e) => {
            refuse(&mut client, "502 Bad Gateway", &format!("could not reach {shown}: {e}")).await;
            return Ok(());
        }
    };
    match forward_head {
        None => client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").await?,
        Some(h) => upstream.write_all(h.as_bytes()).await?,
    }
    if !rest.is_empty() {
        upstream.write_all(&rest).await?;
    }
    let (sent, received) = tokio::io::copy_bidirectional(&mut client, &mut upstream).await.unwrap_or((0, 0));
    event.sent = sent + rest.len() as u64;
    event.received = received;
    guard.update(event);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_port_parsing() {
        assert_eq!(split_host_port("example.com:443", 443), ("example.com".into(), 443));
        assert_eq!(split_host_port("example.com", 80), ("example.com".into(), 80));
        assert_eq!(split_host_port("[::1]:8080", 443), ("::1".into(), 8080));
    }
}
