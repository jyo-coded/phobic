//! What a command line does to files, as far as that can be said from its text alone.
//!
//! A command only counts as looking around if every part of it is understood and only reads. It is not enough to know
//! the first word: `echo x > main.py`, `ls | Remove-Item` and `echo $(…)` all begin harmlessly. So this reads the line
//! as the shell does (PowerShell on Windows, sh elsewhere), and whatever it doesn't know makes the line `unclear`.
//! That costs a question at worst; a mistake in the other direction would change files unasked.

#[derive(Debug, Default, PartialEq)]
pub struct Effects {
    /// Files and folders it writes to or creates, each with the folder changes that come before it
    pub writes: Vec<Write>,
    /// Parts after a `|` that aren't known to read only
    pub others: Vec<String>,
    /// It changes what Git keeps: `git add`, `git commit`, `git stash`…
    pub git: bool,
    /// Something in it could do anything
    pub unclear: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Write {
    pub path: String,
    /// `cd` before it, in order. One that fails leaves the shell where it was, so each may or may not count
    pub after: Vec<String>,
}

impl Effects {
    pub fn only_reads(&self) -> bool {
        *self == Effects::default()
    }
}

#[derive(Debug, Clone, Default)]
struct Word {
    text: String,
    /// It stands for something only the shell knows: a variable, a pattern, a home folder
    open: bool,
    /// A `{ … }` that only looks at `$_`
    block: bool,
}

const READERS: &[&str] = &[
    "ls", "dir", "cat", "type", "get-content", "gc", "get-childitem", "gci", "pwd", "get-location", "echo", "write-output", "write-host", "select-string", "findstr", "grep", "rg", "wc", "sort", "head", "tail",
    "measure-object", "test-path", "get-item", "tree", "where", "which", "get-command",
    // what usually follows a `|`
    "sort-object", "select-object", "select", "where-object", "?", "group-object", "group", "measure", "format-table", "ft", "format-list", "fl", "format-wide", "out-string", "out-null", "out-host", "cut", "tr",
];
const CREATORS: &[&str] = &["mkdir", "md", "new-item", "ni"];
const MOVERS: &[&str] = &["cd", "set-location", "chdir", "sl"];
const NOWHERE: &[&str] = &["$null", "/dev/null", "nul"];

/// A script block that only reads: `{ $_.Length -gt 10 -and $_.Name -like '*.py' }`. No call, no command, no assignment.
fn looks_only(block: &str) -> bool {
    let item = r#"(!?\$_(\.\w+)*|'[^']*'|"[^"$]*"|-?\d+(\.\d+)?([kmg]b)?|\$(true|false|null))"#;
    regex::Regex::new(&format!(r"(?i)^\s*(!?\$_(\.\w+)*)(\s+-[a-z]+(\s+{item})?(\s*,\s*{item})*)*\s*$")).unwrap().is_match(block)
}

struct Reader<'a> {
    rest: std::iter::Peekable<std::str::Chars<'a>>,
    windows: bool,
}

impl Reader<'_> {
    /// The next word, or None where none begins. Err: something that isn't understood.
    fn word(&mut self) -> Result<Option<Word>, ()> {
        while self.rest.next_if(|c| *c == ' ' || *c == '\t').is_some() {}
        let (mut w, mut begun) = (Word::default(), false);
        while let Some(&c) = self.rest.peek() {
            match c {
                ' ' | '\t' | '\n' | '\r' | ';' | '|' | '&' | '>' => break,
                '\'' => {
                    self.rest.next();
                    loop {
                        match self.rest.next().ok_or(())? {
                            '\'' if self.windows && self.rest.next_if_eq(&'\'').is_some() => w.text.push('\''),
                            '\'' => break,
                            c => w.text.push(c),
                        }
                    }
                }
                '"' => {
                    self.rest.next();
                    loop {
                        match self.rest.next().ok_or(())? {
                            '"' if self.windows && self.rest.next_if_eq(&'"').is_some() => w.text.push('"'),
                            '"' => break,
                            '$' => {
                                if matches!(self.rest.peek(), Some('(' | '{')) {
                                    return Err(());
                                }
                                w.open = true;
                                w.text.push('$');
                            }
                            c => w.text.push(c),
                        }
                    }
                }
                '{' if self.windows && !begun => {
                    self.rest.next();
                    let mut inner = String::new();
                    loop {
                        match self.rest.next().ok_or(())? {
                            '}' => break,
                            c => inner.push(c),
                        }
                    }
                    // a quoted `}` would end it too early; what is left then makes no sense and is refused
                    if !looks_only(&inner) {
                        return Err(());
                    }
                    return Ok(Some(Word { text: inner, open: true, block: true }));
                }
                '(' | ')' | '{' | '}' | '<' => return Err(()),
                '#' if !begun => return Err(()), // the rest is a comment, quotes included
                '$' | '@' => {
                    self.rest.next();
                    if matches!(self.rest.peek(), Some('(' | '{' | '\'' | '"')) {
                        return Err(());
                    }
                    w.open |= c == '$';
                    w.text.push(c);
                }
                // other dashes and spaces than the usual ones mean something to PowerShell
                c if !c.is_ascii() && !c.is_alphanumeric() => return Err(()),
                c => {
                    self.rest.next();
                    w.text.push(c);
                }
            }
            begun = true;
        }
        Ok(begun.then_some(w))
    }
}

pub fn of(command: &str) -> Effects {
    read(command, cfg!(windows)).unwrap_or(Effects { unclear: true, ..Default::default() })
}

fn read(command: &str, windows: bool) -> Result<Effects, ()> {
    // Escapes, command substitution in sh, and the curly quotes that PowerShell takes for straight ones
    if command.contains(['`', '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}', '\u{201c}', '\u{201d}', '\u{201e}']) || command.contains("--%") || !windows && command.contains('\\') {
        return Err(());
    }
    let mut r = Reader { rest: command.chars().peekable(), windows };
    let (mut out, mut moved) = (Effects::default(), Vec::new());
    let (mut words, mut piped): (Vec<Word>, bool) = (vec![], false);
    loop {
        let w = r.word()?;
        let Some(&c) = r.rest.peek() else {
            words.extend(w);
            part(&words, piped, &mut moved, windows, &mut out);
            return Ok(out);
        };
        // the stream in `2>` and `*>` isn't a word
        words.extend(w.filter(|w| c != '>' || !(w.text == "*" || w.text.len() == 1 && w.text.as_bytes()[0].is_ascii_digit())));
        match c {
            '>' => {
                r.rest.next();
                r.rest.next_if_eq(&'>');
                if r.rest.next_if_eq(&'&').is_some() {
                    if !r.word()?.is_some_and(|w| w.text.bytes().all(|b| b.is_ascii_digit() || b == b'-')) {
                        return Err(());
                    }
                    continue;
                }
                let to = r.word()?.ok_or(())?;
                if !NOWHERE.contains(&to.text.to_lowercase().as_str()) {
                    write(&to, &moved, windows, &mut out);
                }
            }
            ' ' | '\t' => {}
            _ => {
                r.rest.next();
                let pipe = match c {
                    '|' => r.rest.next_if_eq(&'|').is_none(),
                    '&' if r.rest.next_if_eq(&'&').is_none() => return Err(()), // in the background, or a call
                    _ => false,
                };
                part(&words, piped, &mut moved, windows, &mut out);
                words.clear();
                piped = pipe;
            }
        }
    }
}

fn write(to: &Word, moved: &[String], windows: bool, out: &mut Effects) {
    let t = &to.text;
    let drive = windows && t.len() > 2 && t.as_bytes()[0].is_ascii_alphabetic() && t[1..].starts_with([':']) && t[2..].starts_with(['\\', '/']);
    let rest = if drive { &t[2..] } else { t.as_str() };
    // a colon elsewhere: another kind of drive (the registry), or a hidden stream of a file
    if to.open || t.is_empty() || t.starts_with('~') || rest.contains(['*', '?', '[']) || windows && rest.contains(':') {
        out.unclear = true;
    } else {
        out.writes.push(Write { path: t.clone(), after: moved.to_vec() });
    }
}

/// One program with its words: up to the next `|`, `;`, `&&` or line.
fn part(words: &[Word], piped: bool, moved: &mut Vec<String>, windows: bool, out: &mut Effects) {
    let Some(first) = words.first() else { return };
    let args = &words[1..];
    let dashed = |test: &dyn Fn(&str) -> bool| args.iter().any(|w| test(&w.text.to_lowercase()));
    // `.\ls` is a program in the project that only has the same name
    let name = first.text.to_lowercase();
    let named = if windows { name.strip_suffix(".exe").unwrap_or(&name) } else { &name };
    let other = |out: &mut Effects| {
        if piped {
            out.others.push(words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "));
        } else {
            out.unclear = true;
        }
    };
    if first.open || first.block {
        return out.unclear = true;
    }
    if MOVERS.contains(&named) {
        match args {
            [to] if !to.open && !to.text.starts_with(['~', '-']) && !to.text.contains(['*', '?', '[']) => moved.push(to.text.clone()),
            _ => out.unclear = true,
        }
        return;
    }
    if CREATORS.contains(&named) {
        return create(named, args, moved, windows, out);
    }
    match named {
        // a single block is all that may follow: `% Delete` calls a method
        "foreach-object" | "foreach" | "%" if matches!(args, [b] if b.block) => {}
        "git" => git(args, out),
        // the programs of this name can write to a file, PowerShell's own `sort` can't
        "sort" | "tree" if (!windows || name.ends_with(".exe")) && dashed(&|a| a.starts_with('/') || a.starts_with("--") || a.starts_with('-') && a.contains('o')) => other(out),
        "rg" if dashed(&|a| a.starts_with("--pre") || a.starts_with("--host")) => other(out), // these run a program
        n if READERS.contains(&n) => {}
        _ => other(out),
    }
}

fn create(name: &str, args: &[Word], moved: &[String], windows: bool, out: &mut Effects) {
    let (mut folders, mut names): (Vec<&Word>, Vec<&Word>) = (vec![], vec![]);
    let mut rest = args.iter();
    while let Some(w) = rest.next() {
        let t = w.text.to_lowercase();
        if !t.starts_with('-') || w.open {
            folders.push(w);
        } else if name.ends_with('d') || name == "mkdir" {
            match t.as_str() {
                "-p" | "-force" | "--parents" | "-v" => {}
                "-path" => folders.extend(rest.next()),
                _ => return out.unclear = true,
            }
        } else {
            match (t.as_str(), rest.clone().next().map(|v| v.text.to_lowercase())) {
                ("-force", _) => continue,
                ("-path", Some(_)) => folders.extend(rest.next()),
                ("-name", Some(_)) => names.extend(rest.next()),
                ("-value", Some(_)) => drop(rest.next()),
                // links can make a place outside look like one inside
                ("-itemtype" | "-type", Some(k)) if ["file", "directory"].contains(&k.as_str()) => drop(rest.next()),
                _ => return out.unclear = true,
            }
        }
    }
    let lists = |w: &Word| windows && w.text.contains(',');
    if folders.is_empty() && names.is_empty() || names.len() > 1 || folders.iter().chain(&names).any(|w| lists(w)) {
        return out.unclear = true;
    }
    match names.first() {
        None => folders.iter().for_each(|f| write(f, moved, windows, out)),
        Some(n) => {
            let here = Word { text: ".".into(), ..Default::default() };
            for f in if folders.is_empty() { vec![&here] } else { folders } {
                write(&Word { text: format!("{}/{}", f.text, n.text), open: f.open || n.open, block: false }, moved, windows, out);
            }
        }
    }
}

fn git(args: &[Word], out: &mut Effects) {
    let words: Vec<String> = args.iter().map(|w| w.text.to_lowercase()).collect();
    let (what, rest) = words.split_first().map(|(w, r)| (w.as_str(), r)).unwrap_or_default();
    let only = |known: &[&str]| rest.iter().all(|a| known.contains(&a.as_str()) || a.starts_with("--sort=") || a.starts_with("--format="));
    let reads = match what {
        // Git takes the beginning of an option for the whole: `--outp=x` writes to x
        "status" | "diff" | "log" | "show" | "rev-parse" | "ls-files" => !rest.iter().any(|a| a.starts_with("--ou") || a.starts_with("--ext")),
        "branch" => only(&["-a", "-r", "-v", "-vv", "--all", "--remotes", "--list", "--show-current", "--merged", "--no-merged", "--verbose"]),
        "stash" => rest.first().is_some_and(|a| a == "list" || a == "show") && !rest.iter().any(|a| a.starts_with("--ou") || a.starts_with("--ext")),
        _ => false,
    };
    out.git |= !reads;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(command: &str, windows: bool) -> Vec<String> {
        let e = read(command, windows).unwrap_or_else(|_| panic!("not understood: {command}"));
        assert!(!e.unclear, "{command}: {e:?}");
        e.writes.into_iter().map(|w| w.after.into_iter().chain([w.path]).collect::<Vec<_>>().join(" > ")).collect()
    }

    #[test]
    fn targets_are_found() {
        for windows in [true, false] {
            for (command, to) in [("echo x > a.txt", "a.txt"), ("echo x>>a.txt", "a.txt"), ("ls 2> 'my log.txt' | sort", "my log.txt"), ("echo 'a > b' > \"c d\"", "c d"), ("cd sub && echo x > a", "sub > a"), ("mkdir -p a/b", "a/b"), ("echo a2> b", "b")] {
                assert_eq!(written(command, windows), [to], "{command}");
            }
            for command in ["echo 'a > b'", "ls 2>&1", "ls >/dev/null 2>&1", "grep -n x a.txt | head -5", "git log --format='%h > %s'"] {
                assert!(read(command, windows).unwrap().only_reads(), "{command}");
            }
        }
        assert_eq!(written("New-Item -ItemType File -Path src -Name a.rs -Value 'x'", true), ["src/a.rs"]);
        assert_eq!(written(r"echo x > C:\other\a.txt; md one two", true), [r"C:\other\a.txt", "one", "two"]);
    }

    #[test]
    fn what_is_not_understood_is_unclear() {
        let unclear = |c: &str, windows| read(c, windows).map_or(true, |e| e.unclear);
        for c in ["echo x > $file", "echo x > ~/a", "echo x > a*", "echo x >", "echo 'x", "echo $(rm a)", "ls & rm a", "cat <<E", "cd $x; echo x > a", "X=1 ls", "./ls", "echo a # '"] {
            assert!(unclear(c, true) && unclear(c, false), "{c}");
        }
        for c in [r"ni HKCU:\Software\x", "echo x > a.txt:hidden", "ni a -ItemType SymbolicLink -Target C:\\", "ls | % { $_.Delete() }", "ls | ? { rm a }", "ls | ? { '}' ; rm a }", "& ls", "ls \u{2013}x", "mkdir a,C:\\b"] {
            assert!(unclear(c, true), "{c}");
        }
        for c in [r"echo \' > a \'", "echo `rm a`", "ls | { rm a; }", "mkdir -m 755 a"] {
            assert!(unclear(c, false), "{c}");
        }
        assert!(read("sort a -o b", false).unwrap().unclear && read("sort a", false).unwrap().only_reads());
        assert_eq!(read("ls | xargs rm", false).unwrap().others, ["xargs rm"]);
        assert!(read("git commit -m 'a; b'", true).unwrap().git);
    }
}
