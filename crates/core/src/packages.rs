//! Optional packages: looks and companions that are installed separately from the app.
//!
//! A package runs inside the app's window, and code in there could also answer the guard's questions. So the app only
//! ever loads the exact files it was built with: their fingerprints are part of the program. They are checked when a
//! package is installed, and again before anything of it is handed out.

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::download::{self, Progress};

#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Package {
    pub id: String,
    pub name: String,
    pub version: String,
    pub about: String,
    /// The one file it consists of
    pub file: String,
    #[ts(type = "number")]
    pub size: u64,
    pub sha256: String,
    /// Where it is downloaded from. Empty: it comes beside the app
    pub url: String,
    #[serde(default)]
    pub installed: bool,
}

pub struct Shelf {
    list: Vec<Package>,
    /// Where installed packages are kept
    home: PathBuf,
    /// Folders they may come in
    beside: Vec<PathBuf>,
    /// Contents of the packages in use, read and checked once
    open: Mutex<HashMap<String, HashMap<String, Vec<u8>>>>,
}

impl Shelf {
    /// `index`: the packages this version of the app knows, with their fingerprints.
    pub fn new(index: &str, home: PathBuf, beside: Vec<PathBuf>) -> Shelf {
        Shelf { list: serde_json::from_str(index).expect("the list of packages is built into the app"), home, beside, open: Default::default() }
    }

    pub fn list(&self) -> Vec<Package> {
        // a file that is there but isn't the right one counts as not installed: installing it again repairs it
        self.list.iter().map(|p| Package { installed: self.read(&p.id, |_| ()).is_some(), ..p.clone() }).collect()
    }

    fn find(&self, id: &str) -> Result<&Package> {
        self.list.iter().find(|p| p.id == id).context("This version of the app doesn't know that package.")
    }
    fn place(&self, p: &Package) -> PathBuf {
        self.home.join(format!("{}.zip", p.id))
    }

    /// Takes the package that came beside the app, if there is one.
    fn take(&self, p: &Package) -> Result<bool> {
        let Some(from) = self.beside.iter().map(|d| d.join(&p.file)).find(|f| f.is_file()) else { return Ok(false) };
        let data = checked(p, &from)?;
        std::fs::create_dir_all(&self.home)?;
        let part = self.home.join(format!("{}.part", p.id));
        std::fs::write(&part, data)?;
        std::fs::rename(part, self.place(p))?;
        Ok(true)
    }

    pub async fn install(&self, id: &str, progress: Progress<'_>) -> Result<()> {
        let p = self.find(id)?;
        if self.take(p)? {
            return Ok(());
        }
        if p.url.is_empty() {
            bail!("{} is missing beside this copy of the app ({}).", p.name, p.file);
        }
        download::fetch(&p.url, &self.place(p), &p.sha256, progress).await.map(drop)
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        let place = self.place(self.find(id)?);
        self.open.lock().unwrap().remove(id);
        if place.exists() {
            std::fs::remove_file(place)?;
        }
        Ok(())
    }

    /// One file of an installed package, e.g. `eye/js/index.js`. None if the package is not installed or is not the one
    /// this app was built with.
    pub fn file(&self, path: &str) -> Option<Vec<u8>> {
        let (id, name) = path.split_once('/')?;
        self.read(id, |files| files.get(name).cloned())?
    }

    /// Looks into an installed package, after checking it.
    fn read<T>(&self, id: &str, look: impl FnOnce(&HashMap<String, Vec<u8>>) -> T) -> Option<T> {
        let p = self.find(id).ok()?;
        let mut open = self.open.lock().unwrap();
        if !open.contains_key(id) {
            let place = self.place(p);
            if !place.is_file() {
                return None;
            }
            // after an update of the app the installed one is the old version: the new one came with the app
            let data = checked(p, &place).or_else(|e| if self.take(p)? { checked(p, &place) } else { Err(e) }).ok()?;
            open.insert(id.into(), unpack(data).ok()?);
        }
        Some(look(&open[id]))
    }
}

fn checked(p: &Package, path: &Path) -> Result<Vec<u8>> {
    let data = std::fs::read(path).with_context(|| format!("could not read {}", path.display()))?;
    if hex::encode(Sha256::digest(&data)) != p.sha256 {
        bail!("{} is not the file this version of the app was made for, so it is not used.", path.display());
    }
    Ok(data)
}

fn unpack(data: Vec<u8>) -> Result<HashMap<String, Vec<u8>>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(data))?;
    let mut out = HashMap::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        let mut content = Vec::new();
        f.read_to_end(&mut content)?;
        out.insert(f.name().to_string(), content);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn pack(text: &str) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        z.start_file("js/index.js", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(text.as_bytes()).unwrap();
        z.finish().unwrap().into_inner()
    }
    struct Lab(PathBuf);
    impl Drop for Lab {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    impl Lab {
        fn new(name: &str) -> Lab {
            let dir = std::env::temp_dir().join(format!("agent-packages-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("beside")).unwrap();
            Lab(dir)
        }
        /// The app as built with this content in its package
        fn app(&self, version: &str, content: &str) -> Shelf {
            let index = serde_json::json!([{ "id": "eye", "name": "The eye", "version": version, "about": "", "file": format!("eye-{version}.zip"), "size": 1, "sha256": hex::encode(Sha256::digest(pack(content))), "url": "" }]);
            Shelf::new(&index.to_string(), self.0.join("home"), vec![self.0.join("beside")])
        }
        fn ship(&self, version: &str, content: &str) {
            std::fs::write(self.0.join("beside").join(format!("eye-{version}.zip")), pack(content)).unwrap();
        }
    }
    fn text(s: &Shelf) -> Option<String> {
        s.file("eye/js/index.js").map(|b| String::from_utf8(b).unwrap())
    }

    #[tokio::test]
    async fn installs_serves_and_removes() {
        let lab = Lab::new("plain");
        let app = lab.app("1", "hello");
        assert!(app.install("eye", &|_, _| {}).await.unwrap_err().to_string().contains("is missing beside"));
        lab.ship("1", "hello");
        assert!(text(&app).is_none() && !app.list()[0].installed, "nothing is loaded before it is installed");
        app.install("eye", &|_, _| {}).await.unwrap();
        assert!(app.list()[0].installed);
        assert_eq!(text(&app).as_deref(), Some("hello"));
        for other in ["eye/js/none.js", "eye/../settings.json", "eye/js/../js/index.js", "other/js/index.js", "eye", ""] {
            assert!(app.file(other).is_none(), "{other}");
        }
        app.remove("eye").unwrap();
        assert!(text(&app).is_none() && !app.list()[0].installed);
        assert!(app.install("other", &|_, _| {}).await.is_err());
    }

    #[tokio::test]
    async fn only_the_exact_file_is_ever_used() {
        let lab = Lab::new("changed");
        let app = lab.app("1", "hello");
        lab.ship("1", "evil");
        assert!(app.install("eye", &|_, _| {}).await.is_err());
        assert!(!app.list()[0].installed, "nothing is left behind");
        // changed after it was installed
        lab.ship("1", "hello");
        app.install("eye", &|_, _| {}).await.unwrap();
        std::fs::remove_dir_all(lab.0.join("beside")).unwrap();
        std::fs::write(lab.0.join("home/eye.zip"), pack("evil")).unwrap();
        assert!(text(&app).is_none() && !app.list()[0].installed);
    }

    #[tokio::test]
    async fn an_updated_app_brings_its_own_version() {
        let lab = Lab::new("update");
        lab.ship("1", "old");
        lab.app("1", "old").install("eye", &|_, _| {}).await.unwrap();
        lab.ship("2", "new");
        let app = lab.app("2", "new");
        assert!(app.list()[0].installed);
        assert_eq!(text(&app).as_deref(), Some("new"));
    }
}
