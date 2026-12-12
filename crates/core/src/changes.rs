//! File changes: what the agent changed, shown as a diff, and how to undo it.
//!
//! The file tools know exactly what they change. Commands can change anything in the project, so before each command
//! the project's text files are compared with the last known state (by size and time, so this is quick) and new
//! versions are saved; afterwards the same comparison finds what the command did. That makes commands undoable too.
//!
//! Not covered, and said so in the app: files over the size limit, ignored files (.gitignore), and files that usually
//! hold secrets. Those are never copied into the history.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use similar::{ChangeTag, TextDiff};
use ts_rs::TS;

use crate::store::{Change, Store};

/// Bigger files are not kept in the history (they are rarely written by hand).
const MAX_FILE: u64 = 512 * 1024;
/// Limits for the first look at a project, so opening a huge folder stays quick.
const MAX_FILES: usize = 6000;
const MAX_TOTAL: u64 = 96 * 1024 * 1024;

pub fn hash(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(&Sha256::digest(data)[..16])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum FileStatus {
    Created,
    Modified,
    Deleted,
}

/// A file's difference between two versions, ready to show.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
pub struct Diff {
    pub path: String,
    pub status: FileStatus,
    pub added: u32,
    pub removed: u32,
    /// Not text: only the fact that it changed can be shown
    pub binary: bool,
    /// The diff was cut because it is very long
    pub cut: bool,
    pub hunks: Vec<Hunk>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
pub struct Hunk {
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
pub struct DiffLine {
    /// "+", "-" or " "
    pub tag: String,
    /// Line number in the old and the new version
    pub old: Option<u32>,
    pub new: Option<u32>,
    /// The text in pieces; the changed part of a changed line is marked
    pub parts: Vec<(bool, String)>,
}

/// Net effect of a session (or turn) on one file.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
pub struct FileChange {
    pub path: String,
    pub status: FileStatus,
    pub added: u32,
    pub removed: u32,
    pub undone: bool,
    /// The changes this is made of
    #[ts(type = "number[]")]
    pub ids: Vec<i64>,
    pub turn: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
pub struct UndoResult {
    pub files: Vec<String>,
    /// Files you (or another program) changed since: left alone unless forced
    pub conflicts: Vec<String>,
}

fn is_text(data: &[u8]) -> bool {
    !data.iter().take(8000).any(|b| *b == 0)
}

const MAX_DIFF_LINES: usize = 1500;

pub fn diff(path: &str, before: Option<&[u8]>, after: Option<&[u8]>) -> Diff {
    let status = match (before, after) {
        (None, _) => FileStatus::Created,
        (_, None) => FileStatus::Deleted,
        _ => FileStatus::Modified,
    };
    let (b, a) = (before.unwrap_or_default(), after.unwrap_or_default());
    let mut out = Diff { path: path.into(), status, added: 0, removed: 0, binary: !is_text(b) || !is_text(a), cut: false, hunks: vec![] };
    if out.binary {
        return out;
    }
    // line endings are compared separately: switching them must not mark every line as changed
    let (b, a) = (String::from_utf8_lossy(b).replace("\r\n", "\n"), String::from_utf8_lossy(a).replace("\r\n", "\n"));
    let d = TextDiff::configure().timeout(std::time::Duration::from_millis(400)).diff_lines(&b, &a);
    let mut lines = 0;
    for group in d.grouped_ops(3) {
        let mut hunk = Hunk { lines: vec![] };
        for op in &group {
            for c in d.iter_inline_changes(op) {
                let tag = match c.tag() {
                    ChangeTag::Insert => {
                        out.added += 1;
                        "+"
                    }
                    ChangeTag::Delete => {
                        out.removed += 1;
                        "-"
                    }
                    ChangeTag::Equal => " ",
                };
                lines += 1;
                if lines > MAX_DIFF_LINES {
                    out.cut = true;
                    continue; // keep counting added and removed lines
                }
                let mut parts: Vec<(bool, String)> = Vec::new();
                for (marked, text) in c.iter_strings_lossy() {
                    let text = text.trim_end_matches('\n');
                    if !text.is_empty() {
                        match parts.last_mut() {
                            Some((m, t)) if *m == marked => t.push_str(text),
                            _ => parts.push((marked, text.to_string())),
                        }
                    }
                }
                hunk.lines.push(DiffLine { tag: tag.into(), old: c.old_index().map(|i| i as u32 + 1), new: c.new_index().map(|i| i as u32 + 1), parts });
            }
        }
        if !hunk.lines.is_empty() {
            out.hunks.push(hunk);
        }
    }
    out
}

/// Joins a file's changes into their net effect. Newest file first; undone changes are listed only when everything on
/// that file was undone.
pub fn net(changes: &[Change]) -> Vec<FileChange> {
    let mut order: Vec<&str> = Vec::new();
    let mut by_path: HashMap<&str, Vec<&Change>> = HashMap::new();
    for c in changes {
        order.retain(|p| *p != c.path);
        order.push(&c.path);
        by_path.entry(&c.path).or_default().push(c);
    }
    order
        .iter()
        .rev()
        .filter_map(|p| {
            let all = &by_path[p];
            let live: Vec<&&Change> = all.iter().filter(|c| !c.undone).collect();
            let undone = live.is_empty();
            let used: Vec<&&Change> = if undone { all.iter().collect() } else { live };
            let (first, last) = (used.first()?, used.last()?);
            if !undone && first.before == last.after {
                return None; // changed and changed back
            }
            Some(FileChange {
                path: p.to_string(),
                status: match (&first.before, &last.after) {
                    (None, _) => FileStatus::Created,
                    (_, None) => FileStatus::Deleted,
                    _ => FileStatus::Modified,
                },
                added: used.iter().map(|c| c.added).sum(),
                removed: used.iter().map(|c| c.removed).sum(),
                undone,
                ids: used.iter().map(|c| c.id).collect(),
                turn: last.turn,
            })
        })
        .collect()
}

#[derive(Clone, Debug)]
struct Seen {
    size: u64,
    time: Option<SystemTime>,
    /// None: known to exist, but not kept (too big)
    hash: Option<String>,
}

/// Watches one project's files for a session.
pub struct Files {
    pub root: PathBuf,
    store: Arc<Store>,
    seen: Mutex<HashMap<String, Seen>>,
    /// The first look hit a limit: some files can't be undone
    partial: std::sync::atomic::AtomicBool,
}

/// Build output and dependency folders are skipped even when no .gitignore names them.
const SKIP: &[&str] = &[".git", "node_modules", "target", ".venv", "venv", "__pycache__", "dist", "build", ".next", ".dev", ".gradle", ".idea", ".vs", "obj"];

fn holds_secrets(name: &str) -> bool {
    let n = name.to_lowercase();
    n == ".env" || (n.starts_with(".env.") && !n.ends_with("example")) || n.starts_with("id_rsa") || n.starts_with("id_ed25519") || [".pem", ".key", ".pfx", ".p12", ".kdbx"].iter().any(|e| n.ends_with(e))
}

impl Files {
    pub fn new(root: PathBuf, store: Arc<Store>) -> Files {
        Files { root, store, seen: Mutex::new(HashMap::new()), partial: Default::default() }
    }

    pub fn partial(&self) -> bool {
        self.partial.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn walk(&self) -> HashMap<String, (u64, Option<SystemTime>)> {
        let mut out = HashMap::new();
        let mut total = 0;
        let walk = ignore::WalkBuilder::new(&self.root).hidden(false).follow_links(false).require_git(false).filter_entry(|e| !SKIP.contains(&e.file_name().to_string_lossy().as_ref())).build();
        for e in walk.flatten() {
            if !e.file_type().is_some_and(|t| t.is_file()) || holds_secrets(&e.file_name().to_string_lossy()) {
                continue;
            }
            let (Ok(meta), Ok(rel)) = (e.metadata(), e.path().strip_prefix(&self.root)) else { continue };
            total += meta.len().min(MAX_FILE);
            if out.len() >= MAX_FILES || total > MAX_TOTAL {
                self.partial.store(true, std::sync::atomic::Ordering::Relaxed);
                break;
            }
            out.insert(rel.to_string_lossy().replace('\\', "/"), (meta.len(), meta.modified().ok()));
        }
        out
    }

    /// Saves the current version of every file that changed since the last look. Run it before a command, and once
    /// when a project is opened (that first time reads every file, so do it in the background).
    pub fn look(&self) -> Result<()> {
        self.compare(false).map(|_| ())
    }

    /// What changed since the last look: (path, before, after) with content hashes.
    pub fn changed(&self) -> Result<Vec<(String, Option<String>, Option<String>)>> {
        self.compare(true)
    }

    fn compare(&self, report: bool) -> Result<Vec<(String, Option<String>, Option<String>)>> {
        let now = self.walk();
        let mut seen = self.seen.lock().unwrap();
        let mut out = Vec::new();
        for (path, (size, time)) in &now {
            let known = seen.get(path).cloned();
            if known.as_ref().is_some_and(|k| k.size == *size && k.time == *time) {
                continue;
            }
            let after = if *size <= MAX_FILE { std::fs::read(self.root.join(path)).ok().and_then(|d| self.store.put_blob(&d).ok()) } else { None };
            seen.insert(path.clone(), Seen { size: *size, time: *time, hash: after.clone() });
            let before = known.as_ref().and_then(|k| k.hash.clone());
            // a big file has no saved version: it can't be shown or undone, so it isn't listed
            if report && before != after && after.is_some() && (known.is_none() || before.is_some()) {
                out.push((path.clone(), before, after));
            }
        }
        let gone: Vec<String> = seen.keys().filter(|p| !now.contains_key(*p) && !self.root.join(p.as_str()).exists()).cloned().collect();
        for path in gone {
            if let Some(Seen { hash: Some(h), .. }) = seen.remove(&path) {
                if report {
                    out.push((path, Some(h), None));
                }
            }
        }
        out.sort();
        Ok(out)
    }

    /// Notes a version this app itself just wrote, so the next command isn't credited with it.
    fn note(&self, path: &str, hash: Option<String>) {
        let mut seen = self.seen.lock().unwrap();
        match std::fs::metadata(self.root.join(path)) {
            Ok(m) if hash.is_some() => {
                seen.insert(path.into(), Seen { size: m.len(), time: m.modified().ok(), hash });
            }
            _ => {
                seen.remove(path);
            }
        }
    }

    /// Writes a file and returns its versions before and after. The content replaces the file in one step, so a crash
    /// never leaves half a file.
    pub fn write(&self, full: &Path, content: &[u8]) -> Result<(Option<Vec<u8>>, Option<String>, String)> {
        let old = std::fs::read(full).ok();
        if let Some(dir) = full.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
        }
        let before = old.as_deref().map(|d| self.store.put_blob(d)).transpose()?;
        let after = self.store.put_blob(content)?;
        put(full, content)?;
        if let Ok(rel) = full.strip_prefix(&self.root) {
            self.note(&rel.to_string_lossy().replace('\\', "/"), Some(after.clone()));
        }
        Ok((old, before, after))
    }

    fn version(&self, hash: &Option<String>) -> Result<Option<Vec<u8>>> {
        hash.as_ref().map(|h| self.store.blob(h)).transpose()
    }

    /// Lines added and removed between two saved versions.
    pub fn diff_versions(&self, path: &str, before: &Option<String>, after: &Option<String>) -> (u32, u32) {
        match (self.version(before), self.version(after)) {
            (Ok(b), Ok(a)) => {
                let d = diff(path, b.as_deref(), a.as_deref());
                (d.added, d.removed)
            }
            _ => (0, 0),
        }
    }

    pub fn diff_of(&self, changes: &[&Change]) -> Result<Diff> {
        let (first, last) = (changes.first().context("no such change")?, changes.last().context("no such change")?);
        Ok(diff(&first.path, self.version(&first.before)?.as_deref(), self.version(&last.after)?.as_deref()))
    }

    /// Files that no longer look the way we left them.
    pub fn conflicts(&self, changes: &[Change]) -> Vec<String> {
        let mut last: HashMap<&str, &Change> = HashMap::new();
        for c in changes.iter().filter(|c| !c.undone) {
            last.insert(&c.path, c);
        }
        let mut out: Vec<String> = last.into_iter().filter(|(path, c)| std::fs::read(self.root.join(path)).ok().map(|d| hash(&d)) != c.after).map(|(p, _)| p.to_string()).collect();
        out.sort();
        out
    }

    /// Puts files back to how they were before `changes` (`undo`), or forward again. A file that no longer matches
    /// what we last wrote was edited by someone else: it is reported instead of overwritten, unless `force`.
    pub fn restore(&self, changes: &[Change], undo: bool, force: bool) -> Result<UndoResult> {
        let mut by_path: HashMap<&str, Vec<&Change>> = HashMap::new();
        for c in changes.iter().filter(|c| c.undone != undo) {
            by_path.entry(&c.path).or_default().push(c);
        }
        let mut out = UndoResult::default();
        let mut paths: Vec<_> = by_path.into_iter().collect();
        paths.sort_by_key(|(p, _)| p.to_string());
        for (path, list) in paths {
            let (first, last) = (list[0], list[list.len() - 1]);
            let (expected, wanted) = if undo { (&last.after, &first.before) } else { (&first.before, &last.after) };
            let full = self.root.join(path);
            let current = std::fs::read(&full).ok().map(|d| hash(&d));
            if &current != expected && &current != wanted && !force {
                out.conflicts.push(path.to_string());
                continue;
            }
            match self.version(wanted)? {
                Some(data) => {
                    if let Some(dir) = full.parent() {
                        std::fs::create_dir_all(dir)?;
                    }
                    put(&full, &data)?;
                }
                None => {
                    if full.exists() {
                        std::fs::remove_file(&full).with_context(|| format!("cannot delete {path}"))?;
                        remove_empty_parents(&full, &self.root);
                    }
                }
            }
            self.note(path, wanted.clone());
            self.store.set_undone(&list.iter().map(|c| c.id).collect::<Vec<_>>(), undo)?;
            out.files.push(path.to_string());
        }
        Ok(out)
    }
}

/// Replaces a file's content through a temporary file next to it.
fn put(full: &Path, content: &[u8]) -> Result<()> {
    let name = full.file_name().context("not a file")?.to_string_lossy();
    if full.is_dir() {
        bail!("{name} is a folder");
    }
    let tmp = full.with_file_name(format!(".{name}.agent-tmp"));
    let replaced = std::fs::write(&tmp, content).and_then(|_| std::fs::rename(&tmp, full));
    if replaced.is_err() {
        // e.g. the file is open in another program that allows writing but not replacing
        let _ = std::fs::remove_file(&tmp);
        std::fs::write(full, content).with_context(|| format!("cannot write {}", full.display()))?;
    }
    Ok(())
}

/// Undoing a created file also removes the folders that were created for it.
fn remove_empty_parents(file: &Path, root: &Path) {
    let mut dir = file.parent();
    while let Some(d) = dir.filter(|d| *d != root && d.starts_with(root)) {
        if std::fs::remove_dir(d).is_err() {
            break; // not empty
        }
        dir = d.parent();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Mode;
    use crate::policy::Permission;

    struct Project(Files, Arc<Store>, String);
    impl Project {
        fn new(name: &str) -> Project {
            let dir = std::env::temp_dir().join(format!("agent-files-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("src")).unwrap();
            std::fs::write(dir.join("src/a.txt"), "one\ntwo\nthree\n").unwrap();
            let store = Arc::new(Store::in_memory().unwrap());
            let p = store.open_project(&dir).unwrap();
            let s = store.create_session(p.id, Mode::Original, Permission::Auto).unwrap();
            Project(Files::new(PathBuf::from(p.path), store.clone()), store, s.id)
        }
        fn write(&self, path: &str, text: &str) {
            let (old, before, after) = self.0.write(&self.0.root.join(path), text.as_bytes()).unwrap();
            let d = diff(path, old.as_deref(), Some(text.as_bytes()));
            self.1.add_change(&self.2, 1, path, before.as_deref(), Some(&after), d.added, d.removed).unwrap();
        }
        fn read(&self, path: &str) -> Option<String> {
            std::fs::read_to_string(self.0.root.join(path)).ok()
        }
        fn changes(&self) -> Vec<Change> {
            self.1.changes(&self.2).unwrap()
        }
    }
    impl Drop for Project {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0.root);
        }
    }

    #[test]
    fn diffs_mark_the_changed_words() {
        let d = diff("a.py", Some(b"def f(x):\r\n    return x + 1\r\n"), Some(b"def f(x):\n    return x + 2\n"));
        assert_eq!((d.added, d.removed, d.status), (1, 1, FileStatus::Modified)); // line endings don't count
        let plus = d.hunks[0].lines.iter().find(|l| l.tag == "+").unwrap();
        assert_eq!(plus.new, Some(2));
        assert!(plus.parts.iter().any(|(marked, t)| *marked && t.contains('2')) && plus.parts.iter().any(|(marked, t)| !*marked && t.contains("return")));
        assert_eq!(diff("new", None, Some(b"a\nb\n")).added, 2);
        assert!(diff("x.png", Some(b"a\0b"), Some(b"a\0c")).binary);
        let long: String = (0..5000).map(|i| format!("line {i}\n")).collect();
        let d = diff("long", None, Some(long.as_bytes()));
        assert!(d.cut && d.added == 5000 && d.hunks[0].lines.len() <= MAX_DIFF_LINES);
    }

    #[test]
    fn several_edits_undo_to_the_original_and_redo() {
        let p = Project::new("undo");
        p.write("src/a.txt", "one\nTWO\nthree\n");
        p.write("src/a.txt", "one\nTWO\nthree\nfour\n");
        p.write("new/deep/b.txt", "hello\n");
        let net1 = net(&p.changes());
        assert_eq!(net1.len(), 2);
        let a = net1.iter().find(|f| f.path == "src/a.txt").unwrap();
        assert_eq!((a.status, a.ids.len()), (FileStatus::Modified, 2));
        let r = p.0.restore(&p.changes(), true, false).unwrap();
        assert!(r.conflicts.is_empty() && r.files.len() == 2);
        assert_eq!(p.read("src/a.txt").unwrap(), "one\ntwo\nthree\n");
        assert!(p.read("new/deep/b.txt").is_none() && !p.0.root.join("new").exists());
        assert!(net(&p.changes()).iter().all(|f| f.undone));
        p.0.restore(&p.changes(), false, false).unwrap();
        assert!(p.read("src/a.txt").unwrap().ends_with("four\n") && p.read("new/deep/b.txt").is_some());
    }

    #[test]
    fn your_own_edits_are_never_overwritten_silently() {
        let p = Project::new("conflict");
        p.write("src/a.txt", "agent version\n");
        std::fs::write(p.0.root.join("src/a.txt"), "my own version\n").unwrap();
        let r = p.0.restore(&p.changes(), true, false).unwrap();
        assert_eq!((r.files.len(), r.conflicts), (0, vec!["src/a.txt".to_string()]));
        assert_eq!(p.read("src/a.txt").unwrap(), "my own version\n");
        p.0.restore(&p.changes(), true, true).unwrap();
        assert_eq!(p.read("src/a.txt").unwrap(), "one\ntwo\nthree\n");
    }

    #[test]
    fn finds_what_a_command_changed() {
        let p = Project::new("command");
        std::fs::write(p.0.root.join(".gitignore"), "*.log\n").unwrap();
        std::fs::write(p.0.root.join("gone.txt"), "x").unwrap();
        std::fs::write(p.0.root.join(".env"), "PASSWORD=1").unwrap();
        p.0.look().unwrap();
        p.write("src/a.txt", "by the app\n"); // must not be credited to the command
        std::fs::write(p.0.root.join("made.txt"), "by the command").unwrap();
        std::fs::write(p.0.root.join("noise.log"), "ignored").unwrap();
        std::fs::write(p.0.root.join(".env"), "PASSWORD=2").unwrap();
        std::fs::remove_file(p.0.root.join("gone.txt")).unwrap();
        std::fs::create_dir_all(p.0.root.join("node_modules/x")).unwrap();
        std::fs::write(p.0.root.join("node_modules/x/i.js"), "1").unwrap();
        let found: Vec<(String, bool, bool)> = p.0.changed().unwrap().into_iter().map(|(f, b, a)| (f, b.is_some(), a.is_some())).collect();
        assert_eq!(found, vec![("gone.txt".into(), true, false), ("made.txt".into(), false, true)]);
        assert!(p.0.changed().unwrap().is_empty());
    }
}
