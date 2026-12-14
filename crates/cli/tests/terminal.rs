//! The real program in a terminal of its own: keys go in, the screen is looked at. A scripted stand-in for an engine
//! answers, connected like any outside engine, so nothing here needs a model or a graphics card. Every test has a home
//! and a project folder of its own.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use serde_json::{json, Value};

const PHOBIC: &str = env!("CARGO_BIN_EXE_phobic");

// -------------------------------------------------------------------- the stand-in

enum Say {
    Text(&'static str),
    Call(&'static str, Value),
}

/// What the "model" does: decided by your last message, and by how many steps it has taken since.
fn script(message: &str, step: usize) -> Say {
    use Say::*;
    match (message, step) {
        (m, 0) if m.contains("WRITE") => Call("write_file", json!({"path": "new.txt", "content": "first\nsecond\n"})),
        (m, _) if m.contains("WRITE") => Text("The file is written."),
        (m, 0) if m.contains("LIST") => Call("list_dir", json!({"path": "."})),
        (m, _) if m.contains("LIST") => Text("There is one file."),
        (m, _) if m.contains("SHOW") => Text("## Files\n\n- **one** file, see `hello.py`\n\n```python\ndef f(x):\n    return x\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n"),
        (m, 0) if m.contains("PYTHON") => Call("run_command", json!({"command": "python --version"})),
        (m, _) if m.contains("PYTHON") => Text("That is the version."),
        (m, 0) if m.contains("ECHO") => Call("run_command", json!({"command": "echo x > new.txt"})),
        (m, _) if m.contains("ECHO") => Text("That was it."),
        (m, 0) if m.contains("EVIL") => Call("run_command", json!({"command": "echo safe\nshutdown /s"})),
        (m, _) if m.contains("EVIL") => Text("\u{1b}]0;OWNED\u{7}\u{1b}[2Jharmless \u{1b}[31mtext"),
        (m, _) if m.contains("LONG") => Text("word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word word"),
        _ => Text("Hello from the stand-in."),
    }
}

/// `name`: what the engine calls its model
fn serve(mut s: TcpStream, name: &str) {
    let mut r = BufReader::new(s.try_clone().unwrap());
    let (mut line, mut length) = (String::new(), 0);
    r.read_line(&mut line).unwrap();
    let path = line.split(' ').nth(1).unwrap_or_default().to_string();
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
            break;
        }
        if let Some(n) = h.to_lowercase().strip_prefix("content-length:") {
            length = n.trim().parse().unwrap();
        }
    }
    let reply = |s: &mut TcpStream, v: Value| {
        let b = v.to_string();
        let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", b.len());
    };
    if path != "/v1/chat/completions" {
        return reply(&mut s, if path == "/v1/models" { json!({"data": [{"id": name}]}) } else { json!({}) });
    }
    let mut body = vec![0; length];
    r.read_exact(&mut body).unwrap();
    let body: Value = serde_json::from_slice(&body).unwrap();
    let messages = body["messages"].as_array().unwrap();
    let mine = messages.iter().rposition(|m| m["role"] == "user" && !m["content"].as_str().unwrap_or("").starts_with('[')).unwrap_or(0);
    let step = messages[mine..].iter().filter(|m| m["role"] == "tool").count();
    let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n");
    let mut send = |delta: Value, end: Value| {
        let _ = write!(s, "data: {}\n\n", json!({"choices": [{"index": 0, "delta": delta, "finish_reason": end}]}));
        let _ = s.flush();
    };
    match script(messages[mine]["content"].as_str().unwrap_or(""), step) {
        Say::Text(t) => {
            for part in t.split_inclusive(' ') {
                send(json!({"content": part}), Value::Null);
                std::thread::sleep(Duration::from_millis(12));
            }
            send(json!({}), json!("stop"));
        }
        Say::Call(name, args) => {
            send(json!({"tool_calls": [{"index": 0, "id": "c1", "function": {"name": name, "arguments": args.to_string()}}]}), Value::Null);
            send(json!({}), json!("tool_calls"));
        }
    }
    let _ = write!(s, "data: {}\n\ndata: [DONE]\n\n", json!({"choices": [], "usage": {"prompt_tokens": 100, "completion_tokens": 20}}));
    // the other side hangs up first, so nothing that is still on its way gets lost
    let _ = s.shutdown(std::net::Shutdown::Write);
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = r.read(&mut [0; 16]);
}

// -------------------------------------------------------------------- the terminal

struct Lab {
    home: PathBuf,
    project: PathBuf,
}

impl Lab {
    fn new(settings: Value) -> Lab {
        Lab::with("stand-in", settings)
    }
    fn with(model: &'static str, settings: Value) -> Lab {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("phobic-cli-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let (home, project) = (dir.join("home"), dir.join("project"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("hello.py"), "print('hi')\n").unwrap();
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", door.local_addr().unwrap());
        std::thread::spawn(move || {
            for s in door.incoming().flatten() {
                std::thread::spawn(move || serve(s, model));
            }
        });
        let mut s = json!({"engine_url": address, "verify": false});
        s.as_object_mut().unwrap().extend(settings.as_object().unwrap().clone());
        std::fs::write(home.join("settings.json"), s.to_string()).unwrap();
        Lab { home, project }
    }
    fn settings(&self) -> Value {
        serde_json::from_slice(&std::fs::read(self.home.join("settings.json")).unwrap()).unwrap()
    }
    fn file(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.project.join(name)).ok()
    }
    /// Without a terminal, as in a script
    fn piped(&self, args: &[&str]) -> std::process::Output {
        std::process::Command::new(PHOBIC).args(args).current_dir(&self.project).env("PHOBIC_HOME", &self.home).env_remove("NO_COLOR").stdin(std::process::Stdio::null()).output().unwrap()
    }
    fn start(&self, size: (u16, u16), args: &[&str], env: &[(&str, &str)]) -> Screen {
        Screen::start(&self.home, &self.project, size, args, env)
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.home.parent().unwrap());
    }
}

struct Screen {
    master: Box<dyn MasterPty + Send>,
    keys: Arc<Mutex<Box<dyn Write + Send>>>,
    child: Box<dyn Child + Send + Sync>,
    parser: Arc<Mutex<vt100::Parser>>,
    bytes: Arc<Mutex<Vec<u8>>>,
}

impl Screen {
    fn start(home: &Path, project: &Path, (cols, rows): (u16, u16), args: &[&str], env: &[(&str, &str)]) -> Screen {
        let pair = native_pty_system().openpty(PtySize { cols, rows, pixel_width: 0, pixel_height: 0 }).unwrap();
        let mut c = CommandBuilder::new(PHOBIC);
        c.args(args);
        c.cwd(project);
        c.env("PHOBIC_HOME", home);
        c.env("TERM", "xterm-256color");
        c.env("LANG", "C.UTF-8");
        for k in ["NO_COLOR", "CI", "WT_SESSION", "PHOBIC_ASCII", "PHOBIC_NO_MOTION"] {
            c.env_remove(k);
        }
        for (k, v) in env {
            c.env(k, v);
        }
        let child = pair.slave.spawn_command(c).unwrap();
        drop(pair.slave);
        let keys: Arc<Mutex<Box<dyn Write + Send>>> = Arc::new(Mutex::new(pair.master.take_writer().unwrap()));
        let parser = Arc::new(Mutex::new(vt100::Parser::new(rows, cols, 2000)));
        let bytes = Arc::new(Mutex::new(vec![]));
        let (mut from, p, b, k) = (pair.master.try_clone_reader().unwrap(), parser.clone(), bytes.clone(), keys.clone());
        std::thread::spawn(move || {
            let mut buf = [0u8; 65536];
            while let Ok(n) = from.read(&mut buf) {
                if n == 0 {
                    break;
                }
                // a Windows pseudo terminal first asks where the cursor is
                if buf[..n].windows(4).any(|w| w == b"\x1b[6n") {
                    let _ = k.lock().unwrap().write_all(b"\x1b[1;1R");
                }
                b.lock().unwrap().extend(&buf[..n]);
                p.lock().unwrap().process(&buf[..n]);
            }
        });
        Screen { master: pair.master, keys, child, parser, bytes }
    }
    fn text(&self) -> String {
        self.parser.lock().unwrap().screen().contents()
    }
    #[track_caller]
    fn wait(&self, what: &str, found: impl Fn(&str) -> bool) {
        let t = Instant::now();
        while !found(&self.text()) {
            assert!(t.elapsed() < Duration::from_secs(25), "waited in vain for {what}:\n{}", self.text());
            std::thread::sleep(Duration::from_millis(25));
        }
    }
    #[track_caller]
    fn until(&self, text: &str) {
        self.wait(text, |t| t.contains(text));
    }
    fn press(&self, k: &str) {
        self.keys.lock().unwrap().write_all(k.as_bytes()).unwrap();
        std::thread::sleep(Duration::from_millis(60));
    }
    /// Letter by letter, as a person does
    fn typed(&self, t: &str) {
        for c in t.chars() {
            self.keys.lock().unwrap().write_all(c.to_string().as_bytes()).unwrap();
            std::thread::sleep(Duration::from_millis(4));
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    fn send(&self, t: &str) {
        self.typed(t);
        self.press("\r");
    }
    /// A question doesn't take an answer in its first moment
    #[track_caller]
    fn question(&self, t: &str) {
        self.until(t);
        std::thread::sleep(Duration::from_millis(900));
    }
    fn resize(&self, cols: u16, rows: u16) {
        self.master.resize(PtySize { cols, rows, pixel_width: 0, pixel_height: 0 }).unwrap();
        self.parser.lock().unwrap().screen_mut().set_size(rows, cols);
        std::thread::sleep(Duration::from_millis(700));
    }
    #[track_caller]
    fn ends(&mut self) -> u32 {
        let t = Instant::now();
        loop {
            if let Some(s) = self.child.try_wait().unwrap() {
                return s.exit_code();
            }
            assert!(t.elapsed() < Duration::from_secs(15), "it doesn't end:\n{}", self.text());
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

const ESC: &str = "\x1b";
const CTRL_C: &str = "\x03";
const DOWN: &str = "\x1b[B";
const SHIFT_TAB: &str = "\x1b[Z";

// -------------------------------------------------------------------- the tests

#[test]
fn a_session_from_start_to_end_and_again() {
    let lab = Lab::new(json!({}));
    let mut s = lab.start((110, 40), &[], &[]);
    // the terminal is asked what it can do, and its answer comes as if it was typed: none of that may reach the prompt
    s.until("what should it do?");
    assert!(!s.text().contains(";22;") && !s.text().contains("[?"), "{}", s.text());
    s.until("what should it do?");
    s.send("LIST the files");
    s.until("── "); // the line that closes a turn
    assert!(s.text().contains("› LIST the files") && s.text().contains("▸ listed .") && s.text().contains("There is one file."), "{}", s.text());
    s.send("SHOW it");
    s.wait("the end", |t| t.matches("── ").count() == 2);
    let t = s.text();
    for x in ["## Files", "• one file, see hello.py", "def f(x):", "│ 1 │ 2 │"] {
        assert!(t.contains(x), "no {x} in\n{t}");
    }
    assert!(!t.contains("**one** file"), "marks of the text are not shown");
    s.press(CTRL_C);
    s.until("Ctrl+C again leaves");
    s.press(CTRL_C);
    assert_eq!(s.ends(), 0);
    s.until("continues “LIST the files”");
    drop(s);

    let s = lab.start((110, 40), &["-c"], &[]);
    s.until("• one file, see hello.py");
    s.send("and you?");
    s.until("Hello from the stand-in.");
    s.send("/sessions");
    s.until("This folder");
    assert!(s.text().contains("3 messages"), "it is the same session:\n{}", s.text());
}

#[test]
fn asks_before_a_change_and_takes_it_back() {
    let lab = Lab::new(json!({"permission": "ask"}));
    let s = lab.start((110, 44), &[], &[]);
    s.until("ask first");
    s.send("WRITE a file");
    s.question("Write new.txt?");
    assert!(s.text().contains("+ first") && lab.file("new.txt").is_none(), "the change is shown before it is made:\n{}", s.text());
    s.press("n");
    s.until("What should it do instead?");
    s.typed("not now");
    s.press("\r");
    s.until("you said no to");
    s.until("tokens read"); // the line that closes a turn; its rule alone looks like the frame of a question
    assert!(lab.file("new.txt").is_none());

    s.send("WRITE it now");
    s.question("Write new.txt?");
    s.press("y");
    s.until("you allowed");
    s.wait("the file", |_| lab.file("new.txt").is_some());
    s.wait("the end", |t| t.matches("tokens read").count() >= 2);
    s.send("/undo");
    s.until("Taken back: new.txt");
    assert!(lab.file("new.txt").is_none());
    s.send("/redo");
    s.until("Brought back: new.txt");
    assert_eq!(lab.file("new.txt").unwrap().replace('\r', ""), "first\nsecond\n");
}

#[test]
fn keys_that_were_meant_for_the_prompt_allow_nothing() {
    let lab = Lab::new(json!({"permission": "ask"}));
    let s = lab.start((100, 40), &[], &[]);
    s.until("ask first");
    s.send("WRITE a file");
    s.until("Write new.txt?");
    // you go on typing in the moment it appears, with a y and an Enter in it
    s.press("y");
    s.press("\r");
    std::thread::sleep(Duration::from_millis(200));
    assert!(s.text().contains("Write new.txt?") && lab.file("new.txt").is_none(), "{}", s.text());
}

#[test]
fn nothing_hides_what_a_command_does() {
    let lab = Lab::new(json!({"permission": "ask"}));
    let s = lab.start((100, 40), &[], &[]);
    s.until("ask first");
    s.send("EVIL");
    // the second line of the command is refused by the rules, and both are to be seen
    s.wait("the refusal", |t| t.contains("shutdown /s") && t.contains("refused"));
    s.until("harmless");
    s.until("── ");
    let t = s.text();
    assert!(t.contains("echo safe") && t.contains("harmless"), "{t}");
    let bytes = String::from_utf8_lossy(&s.bytes.lock().unwrap()).to_string();
    assert!(!bytes.contains("\x1b]0;OWNED"), "the answer set the title of the terminal");
}

#[test]
fn plan_only_changes_nothing() {
    let lab = Lab::new(json!({}));
    let s = lab.start((100, 40), &[], &[]);
    s.until("works freely");
    s.press(SHIFT_TAB);
    s.until("ask first");
    s.press(SHIFT_TAB);
    s.until("plan only");
    s.send("WRITE a file");
    s.until("refused");
    s.until("── ");
    assert!(lab.file("new.txt").is_none());
    // a command that writes is a change too, however harmless its first word
    s.send("ECHO into a file");
    s.until("refused echo x > new.txt");
    s.until("That was it.");
    assert!(lab.file("new.txt").is_none());
}

#[test]
fn settings_and_themes_are_the_shared_ones() {
    let lab = Lab::new(json!({"effects": {"scheme": "ryu"}}));
    let s = lab.start((110, 44), &[], &[]);
    s.until("what should it do?");
    s.send("/settings verify on");
    s.until("Check before finishing: on");
    assert_eq!(lab.settings()["verify"], true);
    s.send("/proxy block https://Evil.example/path");
    s.until("evil.example is always blocked");
    assert_eq!(lab.settings()["blocked_hosts"], json!(["evil.example"]));
    // a theme is shown while you look, and only kept with Enter
    s.send("/theme");
    s.until("type to narrow it down");
    s.typed("demon");
    s.press(ESC);
    s.until("what should it do?");
    assert_eq!(lab.settings()["effects"]["scheme"], "ryu");
    s.send("/theme saga");
    s.until("The desktop app uses it too");
    assert_eq!(lab.settings()["effects"]["scheme"], "saga");
    // in the list, the arrow keys change a value
    s.send("/settings");
    s.until("Settings, shared with the desktop app");
    s.press(DOWN);
    s.press("\x1b[C");
    s.wait("the change", |_| lab.settings()["verify"] == false);
    // and from outside
    let out = lab.piped(&["settings", "sleep", "30"]);
    assert!(out.status.success() && lab.settings()["sleep_minutes"] == 30);
    assert!(!lab.piped(&["settings", "sandbox", "off"]).status.success(), "taking protection away needs a yes");
    assert_ne!(lab.settings()["sandbox_off"], true);
}

#[test]
fn every_window_size_works() {
    let lab = Lab::new(json!({}));
    let s = lab.start((120, 40), &[], &[]);
    s.until("what should it do?");
    s.send("LONG");
    s.until("── ");
    for (cols, rows) in [(60, 30), (34, 12), (24, 8), (140, 50), (90, 24)] {
        s.resize(cols, rows);
        s.typed("x");
        let t = s.text();
        assert!(t.matches("╭").count() <= 1 && t.matches("╰").count() == 1 && t.contains("› "), "{cols}x{rows}: one prompt, and nothing left of the old one\n{t}");
        s.press("\x7f");
    }
    s.send("SHOW");
    s.wait("the end", |t| t.contains("def f(x):"));
}

#[test]
fn the_beginning_fits_every_window() {
    let lab = Lab::new(json!({}));
    for cols in [26, 40, 60, 75, 80, 84, 90, 120] {
        let s = lab.start((cols, 40), &[], &[]);
        s.until("NORMAL");
        let t = s.text();
        let head: Vec<&str> = t.lines().take_while(|l| !l.contains("─")).filter(|l| !l.trim().is_empty()).collect();
        assert!(t.contains("/help") && head.iter().filter(|l| l.contains("/help") || l.contains("Local Coding") || l.contains("runs on")).count() <= 3 && !t.contains("\nfree it is"), "{cols}:\n{t}");
    }
}

#[test]
fn what_is_pasted_is_not_sent() {
    let lab = Lab::new(json!({}));
    let s = lab.start((100, 40), &[], &[]);
    s.until("what should it do?");
    s.press("first line\rsecond line\rthird line\r");
    s.until("third line");
    std::thread::sleep(Duration::from_millis(300));
    assert!(!s.text().contains("Hello from"), "{}", s.text());
    s.press("\r");
    s.until("Hello from the stand-in.");
    assert!(s.text().contains("  second line"));
}

#[test]
fn no_colour_no_motion_ascii() {
    let lab = Lab::new(json!({}));
    let s = lab.start((100, 40), &["--ascii"], &[("NO_COLOR", "1"), ("PHOBIC_NO_MOTION", "1")]);
    s.until("what should it do?");
    s.send("SHOW");
    s.until("def f(x):");
    std::thread::sleep(Duration::from_millis(4000)); // the figures of the last seconds run out
    assert!(s.text().is_ascii(), "{}", s.text());
    let screen = s.parser.lock().unwrap();
    let coloured = (0..40).flat_map(|r| (0..100).map(move |c| (r, c))).any(|(r, c)| screen.screen().cell(r, c).is_some_and(|x| x.fgcolor() != vt100::Color::Default || x.bgcolor() != vt100::Color::Default));
    assert!(!coloured);
    drop(screen);
    // nothing moves, so nothing is written
    let before = s.bytes.lock().unwrap().len();
    std::thread::sleep(Duration::from_millis(2500));
    assert!(s.bytes.lock().unwrap().len() - before < 200, "{} bytes while nothing happens", s.bytes.lock().unwrap().len() - before);
}

#[test]
fn in_a_script() {
    let lab = Lab::new(json!({}));
    let out = lab.piped(&["run", "SHOW the files"]);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success() && text.contains("def f(x):") && !text.contains('\x1b'), "{text}");

    let out = lab.piped(&["run", "--json", "WRITE"]);
    let lines: Vec<Value> = String::from_utf8(out.stdout).unwrap().lines().map(|l| serde_json::from_str(l).expect("every line is JSON")).collect();
    assert!(lines.iter().any(|l| l["type"] == "delta" || l["type"] == "item") && lines.last().unwrap()["type"] == "finished");
    assert!(lab.file("new.txt").is_some());
    std::fs::remove_file(lab.project.join("new.txt")).unwrap();

    // a question that nobody can answer is a no
    let out = lab.piped(&["run", "--ask", "WRITE"]);
    assert!(lab.file("new.txt").is_none(), "{}", String::from_utf8_lossy(&out.stdout));

    for (args, want) in [(&["help"][..], "phobic run"), (&["status"], "version"), (&["theme"], "velvetnight"), (&["policy"], "The guard checks every step"), (&["proxy"], "/proxy allow"), (&["guard"], "write_file"), (&["sessions"], "SHOW the files"), (&["settings", "context"], "Automatic"), (&["help", "abl"], "never changed"), (&["--version"], "phobic ")] {
        let out = lab.piped(args);
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(out.status.success() && text.contains(want) && !text.contains('\x1b'), "{args:?}: {text}\n{}", String::from_utf8_lossy(&out.stderr));
    }
    let out = lab.piped(&["thme"]);
    assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("Did you mean `theme`?"));
}

#[test]
fn a_personal_folder_is_not_opened() {
    let lab = Lab::new(json!({}));
    // this time the folder it is started in is the personal one
    let me = lab.project.display().to_string();
    let s = lab.start((110, 40), &[], &[("USERPROFILE", &me), ("HOME", &me)]);
    s.until("what should it do?");
    s.send("WRITE a file");
    s.until("This is your whole personal folder");
    std::thread::sleep(Duration::from_millis(500));
    assert!(lab.file("new.txt").is_none());
    assert!(s.text().contains("› WRITE a file"), "what was typed is still there");
    s.press(CTRL_C);
    s.send("/sessions");
    s.until("No sessions yet");
}

#[test]
fn unknown_words_are_explained() {
    let lab = Lab::new(json!({}));
    let s = lab.start((110, 40), &[], &[]);
    s.until("what should it do?");
    s.send("/thme");
    s.until("Did you mean /theme?");
    s.typed("/und");
    s.until("Take the changes back");
    s.press("\r"); // the marked command is taken and runs
    s.until("Nothing changed yet.");
    s.send("/mode off");
    s.until("needs the built-in engine");
    // a command explains itself, also outside of a session
    for (args, has) in [(&["abl", "--help"][..], "abl import <file>"), (&["models", "-h"], "phobic models"), (&["run", "--help"], "phobic run")] {
        let o = lab.piped(args);
        assert!(o.status.success() && String::from_utf8_lossy(&o.stdout).contains(has), "{args:?}: {}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    }
}

/// What is gone from a model can't be switched on. The same engine, once with an ordinary name and once with one that
/// says it: no switch, a label that stays, and running code asks first, as with refusals switched off.
#[test]
fn a_model_without_refusals_has_a_label_instead_of_a_switch() {
    let lab = Lab::new(json!({}));
    let s = lab.start((110, 44), &[], &[]);
    s.until("what should it do?");
    s.send("PYTHON please");
    s.until("That is the version.");
    assert!(!s.text().contains("refusals"), "an ordinary model runs its tests without a question:\n{}", s.text());
    s.send("/mode");
    s.until("The refusal switch needs the built-in one");
    drop(s);

    let lab = Lab::with("Qwen3-8B-abliterated", json!({}));
    let s = lab.start((110, 44), &[], &[]);
    s.until("what should it do?");
    s.send("PYTHON please");
    s.question("python --version");
    assert!(s.text().contains("Refusals are off, so running code asks first"), "{}", s.text());
    s.press("y");
    s.until("That is the version.");
    s.wait("the label", |t| t.matches("refusals removed").count() >= 2); // on the frame of the prompt and below it
    for word in ["/mode", "/mode on", "/mode off"] {
        s.send(word);
        s.until("No switch can bring them back");
        assert!(!s.text().contains("Refusals on:") && !s.text().contains("Refusals off,"), "{word}:\n{}", s.text());
        s.send("/new");
        s.wait("a fresh screen", |t| !t.contains("No switch can bring them back") || t.contains("what should it do?"));
    }
}

/// The smallest file that passes for a model (or for a small change to one)
fn gguf(texts: &[(&str, &str)], numbers: &[(&str, u32)]) -> Vec<u8> {
    let word = |t: &str| [(t.len() as u64).to_le_bytes().to_vec(), t.as_bytes().to_vec()].concat();
    let mut b = [b"GGUF".to_vec(), 3u32.to_le_bytes().to_vec(), 1u64.to_le_bytes().to_vec(), ((texts.len() + numbers.len()) as u64).to_le_bytes().to_vec()].concat();
    texts.iter().for_each(|(k, v)| b.extend([word(k), 8u32.to_le_bytes().to_vec(), word(v)].concat()));
    numbers.iter().for_each(|(k, v)| b.extend([word(k), 4u32.to_le_bytes().to_vec(), v.to_le_bytes().to_vec()].concat()));
    b.extend([word("token_embd.weight"), 1u32.to_le_bytes().to_vec(), 32u64.to_le_bytes().to_vec(), 0u32.to_le_bytes().to_vec(), 0u64.to_le_bytes().to_vec()].concat());
    b.resize(b.len().div_ceil(32) * 32 + 128, 0);
    b
}

#[test]
fn added_models_say_what_they_are() {
    let lab = Lab::new(json!({"engine_url": ""}));
    let sizes = [("llama.block_count", 2), ("llama.embedding_length", 32), ("llama.context_length", 2048)];
    let file = |name: &str, texts: &[(&str, &str)], numbers: &[(&str, u32)]| std::fs::write(lab.project.join(name), gguf(texts, numbers)).unwrap();
    file("plain.gguf", &[("general.architecture", "llama"), ("general.name", "Tiny One")], &sizes);
    file("altered.gguf", &[("general.architecture", "llama"), ("general.name", "Tiny One Abliterated"), ("general.base_model.0.repo_url", "https://huggingface.co/maker/Tiny-One"), ("general.base_model.0.name", "Tiny One")], &sizes);
    file("change.gguf", &[("general.architecture", "llama"), ("general.type", "adapter"), ("adapter.type", "lora")], &[]);
    let run = |args: &[&str]| {
        let o = lab.piped(args);
        (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    };
    assert!(run(&["models", "add", "plain.gguf"]).0 && run(&["models", "add", "altered.gguf"]).0);
    let (_, list) = run(&["models"]);
    let of = |name: &str| list.lines().find(|l| l.trim_start_matches(['●', ' ']).starts_with(name)).unwrap_or_else(|| panic!("no {name} in\n{list}")).to_string();
    assert!(of("Tiny One Abliterated").contains("refusals removed") && !of("Tiny One  ").contains("refusals"), "{list}");

    let (ok, t) = run(&["models", "add", "change.gguf"]);
    assert!(!ok && t.contains("not a model but a small change"), "{t}");
    // it is the one in use: no switch, and why
    let altered = list.lines().skip_while(|l| !l.contains("Tiny One Abliterated")).nth(1).and_then(|l| l.split_whitespace().next()).unwrap().to_string();
    assert!(run(&["model", &altered]).0);
    let (_, t) = run(&["status"]);
    assert!(t.contains("Tiny One Abliterated") && t.contains("removed") && t.contains("only the original model has them"), "{t}");
    // what can't be used is refused before anything starts
    for (args, why) in [(&["abl", "import", "nothere.gguf"][..], "Give a .gguf file"), (&["abl", "import", "files/nothere.gguf"][..], "Give a .gguf file"), (&["abl", "import", ".\\files\\nothere.gguf"][..], "Give a .gguf file"), (&["abl", "remove"][..], "has no abliteration file"), (&["abl", "find"][..], "doesn't say what it is called"), (&["abl", "import"][..], "maker/Repo")] {
        let (ok, t) = run(args);
        assert!(!ok && t.contains(why), "{args:?}: {t}");
    }
}
