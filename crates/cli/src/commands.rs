//! Every command, described once: for `/help`, completion, `phobic help` and the manual. The same word does the same
//! thing inside a session (`/theme ryu`) and outside of one (`phobic theme ryu`).

pub struct Command {
    pub name: &'static str,
    pub also: &'static [&'static str],
    pub args: &'static str,
    pub about: &'static str,
    pub group: &'static str,
    /// What its first word can be, for completion
    pub words: &'static [&'static str],
    /// Works as `phobic <name>` too
    pub shell: bool,
}

const fn c(group: &'static str, name: &'static str, also: &'static [&'static str], args: &'static str, about: &'static str, words: &'static [&'static str], shell: bool) -> Command {
    Command { name, also, args, about, group, words, shell }
}

pub static ALL: &[Command] = &[
    c("Session", "new", &["clear"], "", "Start a new session in this folder", &[], false),
    c("Session", "sessions", &["resume", "history"], "[words]", "Your sessions, shared with the desktop app: open, rename, pin, archive, delete", &[], true),
    c("Session", "search", &["find"], "<words>", "Search everything that was said", &[], true),
    c("Session", "rename", &[], "<title>", "Name this session", &[], false),
    c("Session", "project", &["open", "cd"], "[folder]", "Work in another folder, or choose its check command", &[], false),
    c("Session", "condense", &["compact"], "", "Make room: keep a short record of the conversation", &[], false),
    c("Session", "read", &["again"], "", "Read the last answer again with the eye", &[], false),
    c("Session", "copy", &[], "", "Copy the last answer", &[], false),
    c("Changes", "changes", &["files"], "", "What this session changed", &[], false),
    c("Changes", "diff", &[], "[file]", "The changes line by line", &[], false),
    c("Changes", "undo", &[], "[file]", "Take the changes back", &[], false),
    c("Changes", "redo", &[], "[file]", "Bring them back again", &[], false),
    c("Changes", "rewind", &["back"], "", "Go back to an earlier message, with or without the files", &[], false),
    c("How it works", "plan", &[], "", "Plan only: it looks and plans, changes nothing", &[], false),
    c("How it works", "ask", &[], "", "Ask before every change and command", &[], false),
    c("How it works", "auto", &["free"], "", "Work freely inside the project", &[], false),
    c("How it works", "mode", &["refusals", "unrestricted", "original"], "[on|off|strong|0.5-2]", "The refusal switch for this session. The protection stays on either way", &["on", "off", "strong"], false),
    c("Model", "model", &[], "[name]", "The model in use: choose, load, unload", &["load", "unload"], true),
    c("Model", "models", &[], "[search|install|add|original|remove]", "All models, with what fits this computer", &["search", "install", "add", "original", "remove"], true),
    c("Model", "abl", &["studio", "ablate"], "[name|find|import|test|remove]", "The abliteration file behind the refusal switch: build it here, or use a ready-made one", &["find", "import", "test", "remove"], true),
    c("Model", "compare", &[], "<question>", "The same question with refusals on and off, side by side", &[], false),
    c("Model", "engine", &[], "[address|built-in]", "Use Colibri, LM Studio, Ollama or another engine on this computer", &["built-in"], true),
    c("Model", "hardware", &["hw", "usage"], "", "What this computer has, and what is in use right now", &[], true),
    c("Protection", "policy", &["protection"], "", "What protects you, and how well it holds", &[], true),
    c("Protection", "proxy", &["sites"], "[hold|allow|block|forget]", "The one door to the network, and your rules for it", &["hold", "allow", "block", "forget"], true),
    c("Protection", "guard", &["activity", "log"], "[all|refused|asked|network]", "What the guard decided", &["all", "refused", "asked", "network"], true),
    c("Protection", "sandbox", &["protect"], "[test|setup|on|off|remove]", "Let the system hold the agent's commands, and try to break out", &["test", "setup", "on", "off", "remove"], true),
    c("Look", "theme", &["themes"], "[name]", "28 themes, with a preview", &[], true),
    c("Look", "eye", &["animations"], "[on|off|still|size]", "The eye and everything that moves", &["on", "off", "still", "size"], true),
    c("App", "settings", &["config"], "[name] [value]", "All settings, shared with the desktop app", &[], true),
    c("App", "status", &[], "", "What is installed, and where", &[], true),
    c("App", "help", &["?"], "[command]", "This list, or one command", &[], true),
    c("App", "exit", &["quit", "q"], "", "Leave", &[], false),
];

pub fn find(word: &str) -> Option<&'static Command> {
    let w = word.trim_start_matches('/').to_lowercase();
    ALL.iter().find(|c| c.name == w || c.also.contains(&w.as_str()))
}

/// The closest command, for a word that is none
pub fn nearest(word: &str) -> Option<&'static Command> {
    let w = word.trim_start_matches('/').to_lowercase();
    ALL.iter().map(|c| (distance(&w, c.name), c)).min_by_key(|x| x.0).filter(|(d, _)| *d <= 2).map(|x| x.1)
}

/// Those that fit the letters typed so far: first the names that begin like that, then other names and words.
pub fn matching(word: &str) -> Vec<&'static Command> {
    let w = word.trim_start_matches('/').to_lowercase();
    let rank = |c: &Command| {
        if c.name.starts_with(&w) {
            Some(0)
        } else if c.also.iter().any(|a| a.starts_with(&w)) {
            Some(1)
        } else if w.len() > 2 && (c.name.contains(&w) || c.about.to_lowercase().split(|x: char| !x.is_alphanumeric()).any(|x| x.starts_with(&w))) {
            Some(2)
        } else {
            None
        }
    };
    let mut hits: Vec<_> = ALL.iter().filter_map(|c| Some((rank(c)?, c))).collect();
    hits.sort_by_key(|h| h.0);
    hits.into_iter().map(|h| h.1).collect()
}

fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut last = std::mem::replace(&mut row[0], i);
        for j in 1..=b.len() {
            let now = row[j];
            row[j] = (last + (a[i - 1] != b[j - 1]) as usize).min(row[j] + 1).min(row[j - 1] + 1);
            last = now;
        }
    }
    row[b.len()]
}

pub const KEYS: &[(&str, &str)] = &[
    ("Enter", "send. While it works, your message is handed over at the next step"),
    ("Shift+Enter, Ctrl+J", "new line (also: end a line with \\)"),
    ("Tab", "complete a command, a file or a setting"),
    ("@", "mention a file"),
    ("Up, Down", "earlier messages"),
    ("Shift+Tab", "work freely, ask first, plan only"),
    ("Esc", "stop the agent, close a list, clear the line"),
    ("Esc twice", "go back to an earlier message"),
    ("Ctrl+O", "the whole output of the last step"),
    ("Ctrl+T", "themes"),
    ("Ctrl+L", "draw the screen again"),
    ("Ctrl+C", "stop. Twice: leave"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_means_one_thing() {
        let mut words: Vec<&str> = ALL.iter().flat_map(|c| c.also.iter().copied().chain([c.name])).collect();
        let n = words.len();
        words.sort();
        words.dedup();
        assert_eq!(n, words.len());
    }

    #[test]
    fn the_manual_has_them_all() {
        let manual = include_str!("../../../docs/cli.md");
        for c in ALL {
            assert!(manual.contains(&format!("`/{}", c.name)) && manual.contains(c.about), "docs/cli.md lacks /{}", c.name);
        }
        for e in crate::settings::ALL {
            assert!(manual.contains(&format!("| `{}` |", e.key)) && manual.contains(e.about), "docs/cli.md lacks the setting {}", e.key);
        }
    }

    #[test]
    fn found_by_name_by_other_names_and_by_mistake() {
        assert_eq!(find("/RESUME").unwrap().name, "sessions");
        assert_eq!(nearest("thme").unwrap().name, "theme");
        assert!(nearest("banana").is_none());
        assert_eq!(matching("mo")[0].name, "mode");
        assert!(matching("refus").iter().any(|c| c.name == "abl"));
    }
}
