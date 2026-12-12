//! What the app remembers: projects, sessions and their transcripts, file changes with both versions (so they can be
//! undone), and the guard's decisions. One SQLite file in the app's folder; nothing leaves the computer.
//!
//! The transcript (`items`) is what you see. The conversation the model sees is stored separately (`prompt`), because
//! it is shortened when the context fills up while the transcript stays complete.

use std::path::Path;
use std::sync::Mutex;

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::engine::Mode;
use crate::guard::GuardEvent;
use crate::policy::Permission;

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default)]
pub struct ProjectSettings {
    /// Commands may reach programs on this computer (test servers, databases)
    pub allow_local: bool,
    /// Command that tells whether the project works, e.g. `npm test`. Empty: detected.
    pub check_command: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
pub struct Project {
    #[ts(type = "number")]
    pub id: i64,
    pub path: String,
    pub name: String,
    pub pinned: bool,
    #[ts(type = "number")]
    pub opened: i64,
    pub settings: ProjectSettings,
    /// false: the folder was moved or deleted
    pub exists: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
pub struct SessionMeta {
    pub id: String,
    #[ts(type = "number")]
    pub project: i64,
    pub title: String,
    pub titled_by_user: bool,
    #[ts(type = "number")]
    pub created: i64,
    #[ts(type = "number")]
    pub updated: i64,
    pub pinned: bool,
    pub archived: bool,
    pub mode: Mode,
    pub permission: Permission,
    /// Tokens of the context the last step used, and how many there are
    pub context_used: u32,
    pub context_limit: u32,
    pub turns: u32,
    /// Net lines added and removed by this session
    pub added: u32,
    pub removed: u32,
}

/// One entry of a transcript.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
pub struct Item {
    #[ts(type = "number")]
    pub id: i64,
    pub session: String,
    pub turn: u32,
    #[ts(type = "number")]
    pub at: i64,
    pub body: ItemBody,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum ToolState {
    /// The question is on screen
    Waiting,
    Running,
    Done,
    Failed,
    /// The guard or you said no
    Blocked,
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Info,
    Warning,
    Error,
}

/// What a notice offers to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum Offer {
    /// Ask again with refusals off
    RetryUnrestricted,
    /// Ask again with the stronger profile setting
    RetryStronger,
    /// Let this project's commands reach programs on this computer
    AllowLocal,
    Continue,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ItemBody {
    User {
        text: String,
        /// Files mentioned with @, relative to the project
        #[serde(default)]
        files: Vec<String>,
    },
    Assistant {
        text: String,
    },
    Thinking {
        text: String,
        ms: u32,
    },
    Tool {
        name: String,
        target: String,
        state: ToolState,
        /// Short outcome, e.g. "exit code 1" or "Not allowed: …"
        note: String,
        /// Output or file content, shortened
        output: String,
        ms: u32,
        /// Ids of the file changes it made
        #[ts(type = "number[]")]
        changes: Vec<i64>,
        added: u32,
        removed: u32,
        /// Ran inside the sandbox the operating system enforces
        contained: bool,
    },
    /// The project's own check, run by the app and not by the model
    Check {
        command: String,
        state: ToolState,
        output: String,
        ms: u32,
    },
    Notice {
        level: Level,
        text: String,
        offer: Option<Offer>,
    },
    /// Closes a turn
    End {
        ms: u32,
        steps: u32,
        tokens_read: u32,
        tokens_written: u32,
        tokens_per_s: f32,
        files: u32,
        stopped: bool,
    },
}

impl ItemBody {
    /// The text that search finds.
    fn searchable(&self) -> Option<String> {
        match self {
            ItemBody::User { text, .. } | ItemBody::Assistant { text } => Some(text.clone()),
            ItemBody::Tool { target, .. } => Some(target.clone()),
            _ => None,
        }
        .filter(|t| !t.trim().is_empty())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
pub struct Hit {
    pub session: String,
    /// 0: the session's title matched
    #[ts(type = "number")]
    pub item: i64,
    pub title: String,
    pub project: String,
    /// The words that matched are between \u{1} and \u{2}
    pub snippet: String,
    #[ts(type = "number")]
    pub at: i64,
}

/// A change to one file. `before`/`after` are content hashes; None means the file didn't exist.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Change {
    pub id: i64,
    pub session: String,
    pub turn: u32,
    pub path: String,
    pub before: Option<String>,
    pub after: Option<String>,
    pub added: u32,
    pub removed: u32,
    pub undone: bool,
    pub at: i64,
}

const SCHEMA: &str = "
CREATE TABLE projects(
  id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE COLLATE NOCASE, name TEXT NOT NULL, pinned INTEGER NOT NULL DEFAULT 0,
  opened INTEGER NOT NULL, settings TEXT NOT NULL DEFAULT '{}');
CREATE TABLE sessions(
  id TEXT PRIMARY KEY, project INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE, title TEXT NOT NULL,
  titled_by_user INTEGER NOT NULL DEFAULT 0, created INTEGER NOT NULL, updated INTEGER NOT NULL,
  pinned INTEGER NOT NULL DEFAULT 0, archived INTEGER NOT NULL DEFAULT 0, mode TEXT NOT NULL, permission TEXT NOT NULL,
  context_used INTEGER NOT NULL DEFAULT 0, context_limit INTEGER NOT NULL DEFAULT 0, prompt TEXT NOT NULL DEFAULT '[]');
CREATE INDEX sessions_by_time ON sessions(updated DESC);
CREATE TABLE items(
  id INTEGER PRIMARY KEY, session TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE, turn INTEGER NOT NULL,
  at INTEGER NOT NULL, body TEXT NOT NULL);
CREATE INDEX items_by_session ON items(session, id);
CREATE TABLE turns(
  session TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE, turn INTEGER NOT NULL, prompt TEXT NOT NULL,
  PRIMARY KEY(session, turn)) WITHOUT ROWID;
CREATE TABLE blobs(hash TEXT PRIMARY KEY, data BLOB NOT NULL) WITHOUT ROWID;
CREATE TABLE changes(
  id INTEGER PRIMARY KEY, session TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE, turn INTEGER NOT NULL,
  path TEXT NOT NULL, before TEXT, after TEXT, added INTEGER NOT NULL, removed INTEGER NOT NULL,
  undone INTEGER NOT NULL DEFAULT 0, at INTEGER NOT NULL);
CREATE INDEX changes_by_session ON changes(session, id);
CREATE TABLE events(
  id INTEGER PRIMARY KEY, session TEXT, at INTEGER NOT NULL, verdict TEXT NOT NULL, layer TEXT NOT NULL, body TEXT NOT NULL);
CREATE INDEX events_by_time ON events(at DESC);
CREATE INDEX events_by_session ON events(session, id);
CREATE VIRTUAL TABLE search USING fts5(text, session UNINDEXED, item UNINDEXED, tokenize='unicode61 remove_diacritics 2');
";

pub struct Store {
    db: Mutex<Connection>,
}

fn json<T: Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

fn project_row(r: &Row) -> rusqlite::Result<Project> {
    let path: String = r.get("path")?;
    let settings: String = r.get("settings")?;
    Ok(Project { id: r.get("id")?, name: r.get("name")?, pinned: r.get("pinned")?, opened: r.get("opened")?, settings: serde_json::from_str(&settings).unwrap_or_default(), exists: Path::new(&path).is_dir(), path })
}

const SESSION: &str = "SELECT s.*, (SELECT COALESCE(MAX(turn), 0) FROM items WHERE session = s.id) AS turns FROM sessions s";

fn session_row(r: &Row) -> rusqlite::Result<SessionMeta> {
    let (mode, permission): (String, String) = (r.get("mode")?, r.get("permission")?);
    Ok(SessionMeta {
        id: r.get("id")?,
        project: r.get("project")?,
        title: r.get("title")?,
        titled_by_user: r.get("titled_by_user")?,
        created: r.get("created")?,
        updated: r.get("updated")?,
        pinned: r.get("pinned")?,
        archived: r.get("archived")?,
        mode: serde_json::from_str(&mode).unwrap_or(Mode::Original),
        permission: serde_json::from_str(&permission).unwrap_or_default(),
        context_used: r.get("context_used")?,
        context_limit: r.get("context_limit")?,
        turns: r.get("turns")?,
        added: 0,
        removed: 0,
    })
}

fn change_row(r: &Row) -> rusqlite::Result<Change> {
    Ok(Change { id: r.get("id")?, session: r.get("session")?, turn: r.get("turn")?, path: r.get("path")?, before: r.get("before")?, after: r.get("after")?, added: r.get("added")?, removed: r.get("removed")?, undone: r.get("undone")?, at: r.get("at")? })
}

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        Store::setup(Connection::open(path).with_context(|| format!("cannot open the history ({})", path.display()))?)
    }

    pub fn in_memory() -> Result<Store> {
        Store::setup(Connection::open_in_memory()?)
    }

    fn setup(db: Connection) -> Result<Store> {
        // WAL keeps reads fast while a turn is writing; NORMAL is safe with it (a power cut can't corrupt the file)
        db.execute_batch("PRAGMA auto_vacuum=INCREMENTAL; PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=4000; PRAGMA cache_size=-2048;")?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version == 0 {
            db.execute_batch(&format!("BEGIN; {SCHEMA} PRAGMA user_version=1; COMMIT;"))?;
        }
        Ok(Store { db: Mutex::new(db) })
    }

    // ---------------------------------------------------------------- projects

    /// The project for a folder, created on first use. Marks it as opened now.
    pub fn open_project(&self, path: &Path) -> Result<Project> {
        let path = crate::policy::plain(std::fs::canonicalize(path).with_context(|| format!("{} can't be opened", path.display()))?);
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.display().to_string());
        let db = self.db.lock().unwrap();
        db.execute("INSERT INTO projects(path, name, opened) VALUES(?1, ?2, ?3) ON CONFLICT(path) DO UPDATE SET opened = ?3", params![path.to_string_lossy(), name, now_ms()])?;
        Ok(db.query_row("SELECT * FROM projects WHERE path = ?1", params![path.to_string_lossy()], project_row)?)
    }

    pub fn project(&self, id: i64) -> Result<Project> {
        self.db.lock().unwrap().query_row("SELECT * FROM projects WHERE id = ?1", [id], project_row).context("that project is not in the list any more")
    }

    pub fn projects(&self) -> Result<Vec<Project>> {
        let db = self.db.lock().unwrap();
        let mut q = db.prepare_cached("SELECT * FROM projects ORDER BY pinned DESC, opened DESC")?;
        let rows = q.query_map([], project_row)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn update_project(&self, p: &Project) -> Result<()> {
        self.db.lock().unwrap().execute("UPDATE projects SET name = ?2, pinned = ?3, settings = ?4 WHERE id = ?1", params![p.id, p.name, p.pinned, json(&p.settings)])?;
        Ok(())
    }

    /// Forgets a project and its sessions. The folder itself is not touched.
    pub fn remove_project(&self, id: i64) -> Result<()> {
        let ids: Vec<String> = self.sessions()?.into_iter().filter(|s| s.project == id).map(|s| s.id).collect();
        for s in ids {
            self.delete_session(&s)?;
        }
        self.db.lock().unwrap().execute("DELETE FROM projects WHERE id = ?1", [id])?;
        Ok(())
    }

    // ---------------------------------------------------------------- sessions

    pub fn create_session(&self, project: i64, mode: Mode, permission: Permission) -> Result<SessionMeta> {
        let id: String = {
            let db = self.db.lock().unwrap();
            let id: String = db.query_row("SELECT lower(hex(randomblob(8)))", [], |r| r.get(0))?;
            db.execute(
                "INSERT INTO sessions(id, project, title, created, updated, mode, permission) VALUES(?1, ?2, '', ?3, ?3, ?4, ?5)",
                params![id, project, now_ms(), json(&mode), json(&permission)],
            )?;
            id
        };
        self.session(&id)
    }

    pub fn session(&self, id: &str) -> Result<SessionMeta> {
        let mut s = self.db.lock().unwrap().query_row(&format!("{SESSION} WHERE s.id = ?1"), [id], session_row).context("that session doesn't exist any more")?;
        (s.added, s.removed) = self.session_lines(id)?;
        Ok(s)
    }

    pub fn sessions(&self) -> Result<Vec<SessionMeta>> {
        let mut all: Vec<SessionMeta> = {
            let db = self.db.lock().unwrap();
            let mut q = db.prepare_cached(&format!("{SESSION} ORDER BY s.updated DESC"))?;
            let rows = q.query_map([], session_row)?.collect::<rusqlite::Result<_>>()?;
            rows
        };
        for s in &mut all {
            (s.added, s.removed) = self.session_lines(&s.id)?;
        }
        Ok(all)
    }

    fn session_lines(&self, id: &str) -> Result<(u32, u32)> {
        Ok(self.db.lock().unwrap().query_row("SELECT COALESCE(SUM(added), 0), COALESCE(SUM(removed), 0) FROM changes WHERE session = ?1 AND undone = 0", [id], |r| Ok((r.get(0)?, r.get(1)?)))?)
    }

    /// Saves everything about a session except its transcript. `touch` moves it to the top of the list.
    pub fn update_session(&self, s: &SessionMeta, touch: bool) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "UPDATE sessions SET title = ?2, titled_by_user = ?3, pinned = ?4, archived = ?5, mode = ?6, permission = ?7, context_used = ?8, context_limit = ?9, updated = CASE WHEN ?10 THEN ?11 ELSE updated END WHERE id = ?1",
            params![s.id, s.title, s.titled_by_user, s.pinned, s.archived, json(&s.mode), json(&s.permission), s.context_used, s.context_limit, touch, now_ms()],
        )?;
        db.execute("DELETE FROM search WHERE session = ?1 AND item = 0", [&s.id])?;
        if !s.title.is_empty() {
            db.execute("INSERT INTO search(text, session, item) VALUES(?1, ?2, 0)", params![s.title, s.id])?;
        }
        Ok(())
    }

    pub fn delete_session(&self, id: &str) -> Result<()> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        tx.execute("DELETE FROM search WHERE session = ?1", [id])?;
        tx.execute("DELETE FROM events WHERE session = ?1", [id])?;
        tx.execute("DELETE FROM sessions WHERE id = ?1", [id])?; // items, turns and changes go with it
        tx.execute("DELETE FROM blobs WHERE hash NOT IN (SELECT before FROM changes WHERE before IS NOT NULL UNION SELECT after FROM changes WHERE after IS NOT NULL)", [])?;
        tx.commit()?;
        db.execute_batch("PRAGMA incremental_vacuum;")?;
        Ok(())
    }

    // ---------------------------------------------------------------- transcript

    pub fn add_item(&self, session: &str, turn: u32, body: ItemBody) -> Result<Item> {
        let at = now_ms();
        let db = self.db.lock().unwrap();
        db.prepare_cached("INSERT INTO items(session, turn, at, body) VALUES(?1, ?2, ?3, ?4)")?.execute(params![session, turn, at, json(&body)])?;
        let id = db.last_insert_rowid();
        if let Some(text) = body.searchable() {
            db.prepare_cached("INSERT INTO search(text, session, item) VALUES(?1, ?2, ?3)")?.execute(params![text, session, id])?;
        }
        Ok(Item { id, session: session.into(), turn, at, body })
    }

    pub fn update_item(&self, item: &Item) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.prepare_cached("UPDATE items SET body = ?2 WHERE id = ?1")?.execute(params![item.id, json(&item.body)])?;
        // only text grows after an item was added; a tool's target never changes
        if let ItemBody::Assistant { text } = &item.body {
            db.prepare_cached("DELETE FROM search WHERE session = ?1 AND item = ?2")?.execute(params![item.session, item.id])?;
            if !text.trim().is_empty() {
                db.prepare_cached("INSERT INTO search(text, session, item) VALUES(?1, ?2, ?3)")?.execute(params![text, item.session, item.id])?;
            }
        }
        Ok(())
    }

    pub fn items(&self, session: &str) -> Result<Vec<Item>> {
        let db = self.db.lock().unwrap();
        let mut q = db.prepare_cached("SELECT id, session, turn, at, body FROM items WHERE session = ?1 ORDER BY id")?;
        let rows = q.query_map([session], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get::<_, String>(4)?)))?.collect::<rusqlite::Result<Vec<(i64, String, u32, i64, String)>>>()?;
        // an entry written by a newer version that this one can't read is left out rather than breaking the session
        Ok(rows.into_iter().filter_map(|(id, session, turn, at, body)| Some(Item { id, session, turn, at, body: serde_json::from_str(&body).ok()? })).collect())
    }

    pub fn prompt(&self, session: &str) -> Result<Vec<Value>> {
        let text: String = self.db.lock().unwrap().query_row("SELECT prompt FROM sessions WHERE id = ?1", [session], |r| r.get(0))?;
        Ok(serde_json::from_str(&text).unwrap_or_default())
    }

    pub fn save_prompt(&self, session: &str, prompt: &[Value]) -> Result<()> {
        self.db.lock().unwrap().prepare_cached("UPDATE sessions SET prompt = ?2 WHERE id = ?1")?.execute(params![session, json(&prompt)])?;
        Ok(())
    }

    /// Remembers the model's side of the conversation as it was before a turn, so the session can go back to it.
    pub fn begin_turn(&self, session: &str, turn: u32, prompt: &[Value]) -> Result<()> {
        self.db.lock().unwrap().execute("INSERT OR REPLACE INTO turns(session, turn, prompt) VALUES(?1, ?2, ?3)", params![session, turn, json(&prompt)])?;
        Ok(())
    }

    /// Goes back to before `turn`: later transcript entries are deleted. File changes are undone by the caller.
    pub fn rewind(&self, session: &str, turn: u32) -> Result<()> {
        let mut db = self.db.lock().unwrap();
        let prompt: String = db.query_row("SELECT prompt FROM turns WHERE session = ?1 AND turn = ?2", params![session, turn], |r| r.get(0)).optional()?.context("this point of the conversation was not saved")?;
        let tx = db.transaction()?;
        tx.execute("DELETE FROM search WHERE session = ?1 AND item IN (SELECT id FROM items WHERE session = ?1 AND turn >= ?2)", params![session, turn])?;
        tx.execute("DELETE FROM items WHERE session = ?1 AND turn >= ?2", params![session, turn])?;
        tx.execute("DELETE FROM turns WHERE session = ?1 AND turn >= ?2", params![session, turn])?;
        tx.execute("UPDATE sessions SET prompt = ?2 WHERE id = ?1", params![session, prompt])?;
        tx.commit()?;
        Ok(())
    }

    /// Sessions whose title or text contains all the words (the last one may be unfinished), newest first.
    pub fn search(&self, words: &str, limit: u32) -> Result<Vec<Hit>> {
        let terms: Vec<String> = words.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| format!("\"{w}\"*")).collect();
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let db = self.db.lock().unwrap();
        let mut q = db.prepare_cached(
            "SELECT search.session, search.item, s.title, p.name, snippet(search, 0, char(1), char(2), '…', 14), COALESCE(i.at, s.updated) AS at
             FROM search JOIN sessions s ON s.id = search.session JOIN projects p ON p.id = s.project LEFT JOIN items i ON i.id = search.item
             WHERE search MATCH ?1 ORDER BY (search.item = 0) DESC, at DESC LIMIT ?2",
        )?;
        let rows = q.query_map(params![terms.join(" "), limit], |r| Ok(Hit { session: r.get(0)?, item: r.get(1)?, title: r.get(2)?, project: r.get(3)?, snippet: r.get(4)?, at: r.get(5)? }))?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    // ---------------------------------------------------------------- file versions and changes

    /// Saves content under its hash (compressed) and returns the hash.
    pub fn put_blob(&self, data: &[u8]) -> Result<String> {
        use std::io::Write;
        let hash = crate::changes::hash(data);
        let db = self.db.lock().unwrap();
        if db.prepare_cached("SELECT 1 FROM blobs WHERE hash = ?1")?.exists([&hash])? {
            return Ok(hash);
        }
        let mut z = flate2::write::DeflateEncoder::new(Vec::with_capacity(data.len() / 2), flate2::Compression::fast());
        z.write_all(data)?;
        db.prepare_cached("INSERT INTO blobs(hash, data) VALUES(?1, ?2)")?.execute(params![hash, z.finish()?])?;
        Ok(hash)
    }

    pub fn blob(&self, hash: &str) -> Result<Vec<u8>> {
        use std::io::Read;
        let packed: Vec<u8> = self.db.lock().unwrap().prepare_cached("SELECT data FROM blobs WHERE hash = ?1")?.query_row([hash], |r| r.get(0)).context("the saved version of this file is missing")?;
        let mut out = Vec::new();
        flate2::read::DeflateDecoder::new(&packed[..]).read_to_end(&mut out)?;
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_change(&self, session: &str, turn: u32, path: &str, before: Option<&str>, after: Option<&str>, added: u32, removed: u32) -> Result<i64> {
        let db = self.db.lock().unwrap();
        db.prepare_cached("INSERT INTO changes(session, turn, path, before, after, added, removed, at) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")?.execute(params![session, turn, path, before, after, added, removed, now_ms()])?;
        Ok(db.last_insert_rowid())
    }

    pub fn changes(&self, session: &str) -> Result<Vec<Change>> {
        let db = self.db.lock().unwrap();
        let mut q = db.prepare_cached("SELECT * FROM changes WHERE session = ?1 ORDER BY id")?;
        let rows = q.query_map([session], change_row)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn set_undone(&self, ids: &[i64], undone: bool) -> Result<()> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        for id in ids {
            tx.execute("UPDATE changes SET undone = ?2 WHERE id = ?1", params![id, undone])?;
        }
        tx.commit()?;
        Ok(())
    }

    // ---------------------------------------------------------------- guard decisions

    pub fn add_event(&self, e: &GuardEvent) -> Result<i64> {
        let db = self.db.lock().unwrap();
        db.prepare_cached("INSERT INTO events(session, at, verdict, layer, body) VALUES(?1, ?2, ?3, ?4, ?5)")?.execute(params![e.session, e.at, json(&e.verdict), e.layer, json(e)])?;
        Ok(db.last_insert_rowid())
    }

    pub fn update_event(&self, e: &GuardEvent) -> Result<()> {
        self.db.lock().unwrap().prepare_cached("UPDATE events SET verdict = ?2, body = ?3 WHERE id = ?1")?.execute(params![e.id, json(&e.verdict), json(e)])?;
        Ok(())
    }

    /// The newest decisions, newest first: of one session or of all, older than `before` when paging.
    pub fn events(&self, session: Option<&str>, before: Option<i64>, limit: u32) -> Result<Vec<GuardEvent>> {
        let db = self.db.lock().unwrap();
        let mut q = db.prepare_cached("SELECT id, body FROM events WHERE (?1 IS NULL OR session = ?1) AND id < ?2 ORDER BY id DESC LIMIT ?3")?;
        let rows = q.query_map(params![session, before.unwrap_or(i64::MAX), limit], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows.into_iter().filter_map(|(id, body)| serde_json::from_str::<GuardEvent>(&body).ok().map(|e| GuardEvent { id, ..e })).collect())
    }

    /// Removes decisions older than `days`; sessions and file versions are kept until you delete them.
    pub fn prune_events(&self, days: i64) -> Result<usize> {
        Ok(self.db.lock().unwrap().execute("DELETE FROM events WHERE at < ?1", [now_ms() - days * 86_400_000])?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (Store, SessionMeta) {
        let s = Store::in_memory().unwrap();
        let p = s.open_project(&std::env::temp_dir()).unwrap();
        let m = s.create_session(p.id, Mode::Original, Permission::Auto).unwrap();
        (s, m)
    }
    fn user(t: &str) -> ItemBody {
        ItemBody::User { text: t.into(), files: vec![] }
    }

    #[test]
    fn sessions_survive_and_rewind() {
        let (s, m) = store();
        for turn in 1..=3u32 {
            s.begin_turn(&m.id, turn, &[serde_json::json!({"turn": turn})]).unwrap();
            s.add_item(&m.id, turn, user(&format!("message {turn}"))).unwrap();
            s.add_item(&m.id, turn, ItemBody::Assistant { text: format!("answer {turn}") }).unwrap();
        }
        assert_eq!(s.session(&m.id).unwrap().turns, 3);
        s.rewind(&m.id, 2).unwrap();
        assert_eq!(s.items(&m.id).unwrap().len(), 2);
        assert_eq!(s.prompt(&m.id).unwrap(), vec![serde_json::json!({"turn": 2})]);
        assert!(s.search("answer 3", 10).unwrap().is_empty() && s.search("answer 1", 10).unwrap().len() == 1);
        assert!(s.rewind(&m.id, 9).is_err());
    }

    #[test]
    fn search_finds_titles_text_and_beginnings_of_words() {
        let (s, mut m) = store();
        m.title = "Fix the login form".into();
        s.update_session(&m, true).unwrap();
        let mut item = s.add_item(&m.id, 1, ItemBody::Assistant { text: "The café".into() }).unwrap();
        item.body = ItemBody::Assistant { text: "The café's parser was wrong".into() };
        s.update_item(&item).unwrap();
        assert_eq!(s.search("logi", 5).unwrap()[0].item, 0);
        let hit = &s.search("cafe pars", 5).unwrap()[0];
        assert!(hit.item == item.id && hit.snippet.contains("\u{1}parser\u{2}"), "{hit:?}");
        // characters that mean something in the search syntax are harmless
        for q in ["\"", "a AND", "login*", "(", "NEAR(", "-x", ""] {
            s.search(q, 5).unwrap();
        }
    }

    #[test]
    fn deleting_a_session_removes_its_file_versions() {
        let (s, m) = store();
        let a = s.put_blob(b"one").unwrap();
        let b = s.put_blob("two ".repeat(1000).as_bytes()).unwrap();
        assert_eq!(s.blob(&b).unwrap().len(), 4000);
        s.add_change(&m.id, 1, "a.txt", Some(&a), Some(&b), 5, 2).unwrap();
        assert_eq!((s.session(&m.id).unwrap().added, s.session(&m.id).unwrap().removed), (5, 2));
        s.delete_session(&m.id).unwrap();
        assert!(s.blob(&a).is_err() && s.session(&m.id).is_err() && s.sessions().unwrap().is_empty());
    }
}
