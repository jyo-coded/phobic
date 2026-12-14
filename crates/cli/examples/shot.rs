//! Runs a program in a terminal of its own, presses keys and saves what the screen shows, for looking at it and for
//! pictures: cargo run -p phobic-cli --example shot -- 110x36 out/prefix program args… < steps
//! Steps, one in each line: `wait 500`, `type text`, `key enter`, `until text`, `shot name`, `size 80x24`.
use std::io::{BufRead, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use portable_pty::{native_pty_system, CommandBuilder, PtySize};

fn size(s: &str) -> PtySize {
    let (c, r) = s.split_once('x').expect("110x36");
    PtySize { cols: c.parse().unwrap(), rows: r.parse().unwrap(), pixel_width: 0, pixel_height: 0 }
}
fn key(k: &str) -> &'static [u8] {
    match k {
        "enter" => b"\r", "esc" => b"\x1b", "tab" => b"\t", "backtab" => b"\x1b[Z", "up" => b"\x1b[A", "down" => b"\x1b[B", "right" => b"\x1b[C", "left" => b"\x1b[D",
        "ctrl-c" => b"\x03", "ctrl-o" => b"\x0f", "ctrl-l" => b"\x0c", "ctrl-j" => b"\n", "ctrl-d" => b"\x04", "back" => b"\x7f", "space" => b" ", "pagedown" => b"\x1b[6~", _ => panic!("key {k}"),
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let first = size(&a[0]);
    let pair = native_pty_system().openpty(first).unwrap();
    let mut cmd = CommandBuilder::new(&a[2]);
    cmd.args(&a[3..]);
    cmd.cwd(std::env::var("CWD").map(Into::into).unwrap_or(std::env::current_dir().unwrap()));
    cmd.env("COLORTERM", "truecolor");
    let mut child = pair.slave.spawn_command(cmd).unwrap();
    drop(pair.slave);
    let screen = Arc::new(Mutex::new(vt100::Parser::new(first.rows, first.cols, 5000)));
    let bytes = Arc::new(Mutex::new(0usize));
    let (mut from, s, b) = (pair.master.try_clone_reader().unwrap(), screen.clone(), bytes.clone());
    let to = Arc::new(Mutex::new(pair.master.take_writer().unwrap()));
    let answer = to.clone();
    std::thread::spawn(move || {
        let mut buf = [0u8; 65536];
        while let Ok(n) = from.read(&mut buf) {
            if n == 0 { break }
            // ConPTY asks where the cursor is before it starts
            if buf[..n].windows(4).any(|w| w == b"\x1b[6n") { let _ = answer.lock().unwrap().write_all(b"\x1b[1;1R"); }
            *b.lock().unwrap() += n;
            s.lock().unwrap().process(&buf[..n]);
        }
    });
    let text = || screen.lock().unwrap().screen().contents();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let (what, rest) = line.split_once(' ').unwrap_or((&line, ""));
        match what {
            "wait" => std::thread::sleep(Duration::from_millis(rest.parse().unwrap())),
            "type" => for c in rest.chars() { to.lock().unwrap().write_all(c.to_string().as_bytes()).unwrap(); std::thread::sleep(Duration::from_millis(18)); },
            "paste" => to.lock().unwrap().write_all(rest.replace("\\n", "\r").as_bytes()).unwrap(),
            "key" => to.lock().unwrap().write_all(key(rest)).unwrap(),
            "size" => { let n = size(rest); pair.master.resize(n).unwrap(); screen.lock().unwrap().screen_mut().set_size(n.rows, n.cols); }
            "until" => { let t = Instant::now(); while !text().contains(rest) { if t.elapsed() > Duration::from_secs(120) { println!("waited in vain for: {rest}\n{}", text()); break } std::thread::sleep(Duration::from_millis(60)); } }
            "gone" => { let t = Instant::now(); while text().contains(rest) { if t.elapsed() > Duration::from_secs(180) { println!("still there: {rest}"); break } std::thread::sleep(Duration::from_millis(60)); } }
            "bytes" => { let t = Instant::now(); let n = *bytes.lock().unwrap(); std::thread::sleep(Duration::from_millis(rest.parse().unwrap())); println!("{:.1} KB/s", (*bytes.lock().unwrap() - n) as f64 / 1024.0 / t.elapsed().as_secs_f64()); }
            "text" => println!("{}", text()),
            "shot" => {
                let p = screen.lock().unwrap();
                let s = p.screen();
                let (rows, cols) = s.size();
                let colour = |c: vt100::Color| match c { vt100::Color::Default => "null".to_string(), vt100::Color::Idx(i) => i.to_string(), vt100::Color::Rgb(r, g, b) => format!("[{r},{g},{b}]") };
                let mut out = format!("{{\"rows\":{rows},\"cols\":{cols},\"cursor\":[{},{},{}],\"cells\":[", s.cursor_position().0, s.cursor_position().1, !s.hide_cursor());
                let mut sep = "";
                for r in 0..rows { for c in 0..cols { if let Some(x) = s.cell(r, c) { if x.has_contents() || x.bgcolor() != vt100::Color::Default || x.inverse() {
                    out.push_str(&format!("{sep}[{r},{c},{:?},{},{},{},{},{},{}]", x.contents(), colour(x.fgcolor()), colour(x.bgcolor()), x.bold() as u8, x.inverse() as u8, x.underline() as u8, x.italic() as u8));
                    sep = ",";
                } } } }
                out.push_str("]}");
                std::fs::write(format!("{}-{rest}.json", a[1]), out).unwrap();
            }
            _ => {}
        }
    }
    let _ = child.kill();
}
