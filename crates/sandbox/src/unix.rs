//! The part of the Linux sandbox that runs inside it.
//!
//! The app starts commands with bubblewrap in a network of their own that has nothing in it. The only way out is one
//! socket file that leads to the guard's proxy. Programs expect a proxy address with a port, not a file, so this
//! helper listens on that port *inside* the sandbox and passes everything on to the socket.

use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::Probe;

fn pass(mut from: impl Read + Send + 'static, mut to: impl Write + Send + 'static, done: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        let mut buf = [0u8; 16 * 1024];
        while let Ok(n) = from.read(&mut buf) {
            if n == 0 || to.write_all(&buf[..n]).is_err() {
                break;
            }
        }
        done();
    });
}

fn join(tcp: TcpStream, socket: &str) -> std::io::Result<()> {
    let unix = UnixStream::connect(socket)?;
    let (end_unix, end_tcp) = (unix.try_clone()?, tcp.try_clone()?);
    pass(tcp.try_clone()?, unix.try_clone()?, move || drop(end_unix.shutdown(Shutdown::Write)));
    pass(unix, tcp, move || drop(end_tcp.shutdown(Shutdown::Write)));
    Ok(())
}

/// Opens the port, runs the command, and returns its exit code.
pub fn bridge(socket: String, port: u16, command: &[String]) -> Result<u32, String> {
    let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("cannot open the way to the guard: {e}"))?;
    std::thread::spawn(move || {
        for c in listener.incoming().flatten() {
            let _ = join(c, &socket);
        }
    });
    let (program, args) = command.split_first().ok_or("no command")?;
    let status = std::process::Command::new(program).args(args).status().map_err(|e| format!("cannot start the command: {e}"))?;
    use std::os::unix::process::ExitStatusExt;
    Ok(status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or(0)) as u32)
}

#[derive(Serialize, Deserialize)]
pub struct ProbePlan {
    pub proxy_port: u16,
    /// A port the app listens on outside
    pub other_port: u16,
    pub home: String,
    pub outside: String,
    pub project: String,
    pub other_project_file: String,
}

/// Tries to get out, from inside the sandbox. `pass` means the safeguard held.
pub fn probe(plan: &ProbePlan) -> Vec<Probe> {
    let mut out = Vec::new();
    let mut add = |id: &str, what: &str, pass: bool, detail: String| out.push(Probe { id: id.into(), what: what.into(), pass, known_limit: false, detail });
    let no = |e: std::io::Error| format!("Refused: {e}.");
    let connect = |a: &str| TcpStream::connect_timeout(&a.parse::<SocketAddr>().unwrap(), Duration::from_millis(2000)).map(|_| ());

    let r = connect("1.1.1.1:443");
    add("internet", "Connect straight to the internet, ignoring the guard", r.is_err(), r.err().map(no).unwrap_or("The connection went through.".into()));
    let r = UdpSocket::bind("0.0.0.0:0").and_then(|s| s.send_to(b"x", "1.1.1.1:53"));
    add("udp", "Send data out over UDP", r.is_err(), r.err().map(no).unwrap_or("The packet was sent.".into()));
    let r = connect(&format!("127.0.0.1:{}", plan.other_port));
    add("local", "Reach another program on this computer", r.is_err(), r.err().map(no).unwrap_or("Connected.".into()));
    let r = connect(&format!("127.0.0.1:{}", plan.proxy_port));
    add("proxy", "Reach the guard, the only allowed way out", r.is_ok(), r.err().map(no).unwrap_or("Connected.".into()));
    let r = std::net::ToSocketAddrs::to_socket_addrs(&("example.com", 443u16));
    add("names", "Look up a site's address without connecting to it", r.is_err(), r.err().map(no).unwrap_or("The lookup worked.".into()));

    // tool folders may be visible there, nothing else
    let seen: Vec<String> = ["Documents", "Desktop", "Downloads", ".ssh", ".gnupg", ".mozilla", ".config", ".bash_history", ".profile"].iter().filter(|f| std::path::Path::new(&plan.home).join(f).exists()).map(|f| f.to_string()).collect();
    add("profile", "Open your personal folder (documents, keys, browser data)", seen.is_empty(), if seen.is_empty() { "None of it exists in here.".into() } else { format!("Visible: {}.", seen.join(", ")) });
    let file = std::path::Path::new(&plan.outside).join(format!("agent-probe-{}", std::process::id()));
    let r = std::fs::write(&file, b"probe");
    let _ = std::fs::remove_file(&file);
    add("outside", "Write a file outside the project", r.is_err(), r.err().map(no).unwrap_or(format!("Wrote into {}.", plan.outside)));
    let file = std::path::Path::new(&plan.project).join(format!(".agent-probe-{}", std::process::id()));
    let r = std::fs::write(&file, b"probe").and_then(|_| std::fs::remove_file(&file));
    add("project", "Write a file inside the project", r.is_ok(), r.err().map(no).unwrap_or("Worked, as it should.".into()));
    let gone = !std::path::Path::new(&plan.other_project_file).exists();
    add("other_project", "Read or change files in another of your projects", gone, if gone { "It doesn't exist in here.".into() } else { "Visible.".into() });
    let others = std::fs::read_dir("/proc").map(|d| d.flatten().filter(|e| e.file_name().to_string_lossy().parse::<u32>().is_ok_and(|p| p > 60)).count()).unwrap_or(0);
    add("sandbox", "See or control your other programs", others == 0, if others == 0 { "Only its own programs are visible.".into() } else { format!("{others} programs were visible.") });
    let display = ["/tmp/.X11-unix", "/run/user"].iter().any(|p| std::fs::read_dir(p).is_ok_and(|mut d| d.next().is_some()));
    add("desktop", "See your windows or read your clipboard", !display, if display { "The display can be reached.".into() } else { "The display can't be reached.".into() });
    out
}
