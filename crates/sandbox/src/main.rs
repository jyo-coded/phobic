//! The sandbox helper. Never run by hand: the app starts it.
//!
//!   agent-sandbox launch                      (you)               reads a LaunchRequest on stdin
//!   agent-sandbox run                         (sandbox account)   reads a RunRequest on stdin
//!   agent-sandbox probe                       (inside)            plan in AGENT_PROBE, prints results as JSON
//!   agent-sandbox install <request> <result>  (elevated)          creates the accounts and firewall rules
//!   agent-sandbox uninstall <result>          (elevated)          removes them

#[cfg(windows)]
fn main() {
    use agent_sandbox::{win, SetupResult};
    use std::io::Read;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let stdin = || {
        let mut s = String::new();
        let _ = std::io::stdin().read_to_string(&mut s);
        s
    };
    let finish = |r: Result<u32, String>| match r {
        Ok(code) => std::process::exit(code as i32),
        Err(e) => {
            // 0xA5 marks a sandbox failure, so the app never mistakes it for the command's own exit code
            eprintln!("sandbox: {e}");
            std::process::exit(0xA5);
        }
    };
    let save = |path: &str, r: SetupResult| {
        let _ = std::fs::write(path, serde_json::to_vec(&r).unwrap_or_default());
        std::process::exit(if r.ok { 0 } else { 1 });
    };
    match args.first().map(String::as_str) {
        Some("launch") => finish(serde_json::from_str(&stdin()).map_err(|e| e.to_string()).and_then(|r| win::launch(&r))),
        Some("run") => finish(serde_json::from_str(&stdin()).map_err(|e| e.to_string()).and_then(|r| win::run(&r))),
        Some("probe") => {
            let plan = std::env::var("AGENT_PROBE").ok().and_then(|p| serde_json::from_str(&p).ok());
            match plan {
                Some(p) => println!("{}", serde_json::to_string(&win::probe(&p)).unwrap()),
                None => std::process::exit(2),
            }
        }
        Some("install") if args.len() == 3 => {
            let req = std::fs::read(&args[1]).map_err(|e| e.to_string()).and_then(|b| win::unprotect(&b)).and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string()));
            let r = match req {
                Ok(req) => win::install(&req),
                Err(e) => SetupResult { error: e, ..Default::default() },
            };
            save(&args[2], r);
        }
        Some("uninstall") if args.len() == 2 => save(&args[1], win::uninstall()),
        _ => {
            eprintln!("This helper is started by the app.");
            std::process::exit(2);
        }
    }
}

/// Linux: `agent-sandbox bridge <socket> <port> <command…>` and `agent-sandbox probe`, both inside the sandbox.
#[cfg(not(windows))]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(unix)]
    match args.first().map(String::as_str) {
        Some("bridge") if args.len() > 3 => match agent_sandbox::unix::bridge(args[1].clone(), args[2].parse().unwrap_or(0), &args[3..]) {
            Ok(code) => std::process::exit(code as i32),
            Err(e) => {
                eprintln!("sandbox: {e}");
                std::process::exit(0xA5);
            }
        },
        Some("probe") => {
            if let Some(p) = std::env::var("AGENT_PROBE").ok().and_then(|p| serde_json::from_str(&p).ok()) {
                println!("{}", serde_json::to_string(&agent_sandbox::unix::probe(&p)).unwrap());
                return;
            }
        }
        _ => {}
    }
    eprintln!("This helper is started by the app.");
    std::process::exit(2);
}
