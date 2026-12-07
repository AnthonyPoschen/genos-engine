//! The project's asset registry (ADR 0047): one file, `asset-registry.jsonl`
//! at the project root, with one line per asset under `assets/` and
//! `debug/scenes/`: its key, its path, the SHA-256 of its content, its size,
//! when it was first recorded and when its content last changed.
//!
//! The registry is how a file that cannot hold a key has one, and how a file
//! that moved is found again: by its key when it is a document that holds
//! one, else by its content hash. A file that moved and changed is lost; the
//! registry keeps its last path, hash and time so an agent can trace it in git
//! history, or a person can name it.
//!
//! [`sync`] brings the registry up to date with the files. Lines are sorted by
//! path, so a diff and a merge touch only the assets that changed.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use genos_json::{encode, int, object, string, Value};

use crate::key::Key;

/// The registry file, at the project root.
pub const FILE: &str = "asset-registry.jsonl";
/// The folders whose assets are registered. Scratch output under
/// `genos-debug/` is listed by the asset browser but never registered.
pub const ROOTS: [&str; 2] = ["assets/", "debug/scenes/"];
const FORMAT: &str = "genos-asset-registry";
const VERSION: i64 = 1;
/// The first line of a Git LFS pointer file.
pub const LFS_POINTER: &str = "version https://git-lfs.github.com/spec/v1";

/// One registered asset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub key: Key,
    pub path: String,
    /// Lowercase hex SHA-256 of the content: of the file, or for a Git LFS
    /// pointer the object it points to, or for a folder asset its files.
    pub sha256: String,
    pub bytes: u64,
    /// UTC, `YYYY-MM-DDTHH:MM:SSZ`.
    pub created: String,
    /// When the content last changed, or the asset moved.
    pub updated: String,
}

impl Entry {
    fn to_line(&self) -> String {
        encode(&object([
            ("key", string(self.key.as_str())),
            ("path", string(self.path.clone())),
            ("sha256", string(self.sha256.clone())),
            ("bytes", int(i64::try_from(self.bytes).unwrap_or(i64::MAX))),
            ("created", string(self.created.clone())),
            ("updated", string(self.updated.clone())),
        ]))
    }

    fn from_line(line: &str) -> Result<Entry, String> {
        let v = genos_json::parse(line)?;
        let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned).ok_or_else(|| format!("a registry line needs {k}"));
        Ok(Entry {
            key: Key::parse(&text("key")?)?,
            path: text("path")?,
            sha256: text("sha256")?,
            bytes: v.get("bytes").and_then(Value::as_u64).ok_or("a registry line needs bytes")?,
            created: text("created")?,
            updated: text("updated")?,
        })
    }
}

/// The registry's lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Registry {
    entries: Vec<Entry>,
}

impl Registry {
    /// Read `root`'s registry. A project with no registry file has an empty one.
    ///
    /// # Errors
    /// The file is there and a line does not parse; the error names the line.
    pub fn load(root: &Path) -> Result<Registry, String> {
        match std::fs::read_to_string(root.join(FILE)) {
            Ok(text) => Registry::from_text(&text),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Registry::default()),
            Err(err) => Err(format!("{FILE}: {err}")),
        }
    }

    /// # Errors
    /// The header or a line does not parse.
    pub fn from_text(text: &str) -> Result<Registry, String> {
        let mut lines = text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty());
        if let Some((_, head)) = lines.next() {
            let v = genos_json::parse(head).map_err(|e| format!("{FILE} line 1: {e}"))?;
            if v.get("format").and_then(Value::as_str) != Some(FORMAT) || v.get("version").and_then(Value::as_i64) != Some(VERSION) {
                return Err(format!("{FILE} line 1: not a {FORMAT} version {VERSION} file"));
            }
        }
        let mut entries = lines.map(|(n, l)| Entry::from_line(l).map_err(|e| format!("{FILE} line {}: {e}", n + 1))).collect::<Result<Vec<_>, _>>()?;
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(Registry { entries })
    }

    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = encode(&object([("format", string(FORMAT)), ("version", int(VERSION))]));
        out.push('\n');
        for entry in &self.entries {
            out.push_str(&entry.to_line());
            out.push('\n');
        }
        out
    }

    /// Write `root`'s registry.
    ///
    /// # Errors
    /// The file cannot be written.
    pub fn save(&self, root: &Path) -> Result<(), String> {
        std::fs::write(root.join(FILE), self.to_text()).map_err(|err| format!("{FILE}: {err}"))
    }

    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    #[must_use]
    pub fn by_path(&self, path: &str) -> Option<&Entry> {
        self.entries.binary_search_by(|e| e.path.as_str().cmp(path)).ok().map(|i| &self.entries[i])
    }

    #[must_use]
    pub fn by_key(&self, key: &Key) -> Option<&Entry> {
        self.entries.iter().find(|e| &e.key == key)
    }

    /// Add or replace the line for `entry.path`.
    pub fn put(&mut self, entry: Entry) {
        match self.entries.binary_search_by(|e| e.path.cmp(&entry.path)) {
            Ok(i) => self.entries[i] = entry,
            Err(i) => self.entries.insert(i, entry),
        }
    }

    fn remove(&mut self, path: &str) -> Option<Entry> {
        self.entries.binary_search_by(|e| e.path.as_str().cmp(path)).ok().map(|i| self.entries.remove(i))
    }

    /// Drop the entry for a path or a key. Returns it.
    pub fn forget(&mut self, path_or_key: &str) -> Option<Entry> {
        let path = self.entries.iter().find(|e| e.path == path_or_key || e.key.as_str() == path_or_key).map(|e| e.path.clone())?;
        self.remove(&path)
    }
}

/// Whether `path` is under a registered folder.
#[must_use]
pub fn registered(path: &str) -> bool {
    ROOTS.iter().any(|r| path.starts_with(r))
}

/// An asset on disk, as [`sync`] sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Live {
    pub path: String,
    /// The key the document holds itself, when it is one that does.
    pub doc_key: Option<Key>,
    pub sha256: String,
    pub bytes: u64,
}

/// What [`sync`] changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Added { path: String, key: Key },
    /// `by` is `key` (the document holds it) or `content` (the hash matched).
    Moved { from: String, to: String, key: Key, by: &'static str },
    Changed { path: String },
    /// The document holds a different key from its line; the document wins.
    Rekeyed { path: String, from: Key, to: Key },
    /// The file is gone and nothing matched it. The line stays.
    Lost { path: String, key: Key },
    Forgotten { path: String, key: Key },
}

impl Change {
    #[must_use]
    pub fn line(&self) -> String {
        match self {
            Change::Added { path, key } => format!("added {path} key {key}"),
            Change::Moved { from, to, key, by } => format!("moved {from} -> {to} key {key} (by {by})"),
            Change::Changed { path } => format!("changed {path}"),
            Change::Rekeyed { path, from, to } => format!("rekeyed {path} {from} -> {to} (the document's key wins)"),
            Change::Lost { path, key } => format!("lost {path} key {key}"),
            Change::Forgotten { path, key } => format!("forgot {path} key {key}"),
        }
    }
}

/// Bring `registry` up to date with `live` (every registered asset on disk).
/// A line whose file is gone moves to an unregistered asset that holds its key
/// or, failing that, to the one asset with its content hash. An asset nothing
/// matched gets a line: its document's key, or a new one. A line still
/// unmatched is lost; `forget` says which lost lines to drop (unreferenced
/// ones, for `--prune`).
///
/// # Errors
/// A new key cannot be made.
pub fn sync(registry: &mut Registry, live: &[Live], now: &str, forget: &dyn Fn(&Entry) -> bool) -> Result<Vec<Change>, String> {
    let mut changes = Vec::new();
    let mut unmatched: Vec<&Live> = Vec::new();
    for asset in live {
        let Some(old) = registry.by_path(&asset.path).cloned() else {
            unmatched.push(asset);
            continue;
        };
        let mut entry = old.clone();
        if let Some(doc) = asset.doc_key.as_ref().filter(|k| **k != old.key) {
            changes.push(Change::Rekeyed { path: asset.path.clone(), from: old.key.clone(), to: doc.clone() });
            entry.key = doc.clone();
        }
        if asset.sha256 != old.sha256 {
            changes.push(Change::Changed { path: asset.path.clone() });
            entry.sha256.clone_from(&asset.sha256);
            entry.bytes = asset.bytes;
            now.clone_into(&mut entry.updated);
        }
        registry.put(entry);
    }
    let live_paths: std::collections::BTreeSet<&str> = live.iter().map(|a| a.path.as_str()).collect();
    let mut lost: Vec<Entry> = registry.entries.iter().filter(|e| !live_paths.contains(e.path.as_str())).cloned().collect();
    for asset in unmatched {
        let by_key = asset.doc_key.as_ref().and_then(|k| lost.iter().position(|e| &e.key == k));
        let by_content = || {
            let same: Vec<usize> = lost.iter().enumerate().filter(|(_, e)| e.sha256 == asset.sha256).map(|(i, _)| i).collect();
            match same.as_slice() {
                [one] if live.iter().filter(|a| a.sha256 == asset.sha256).count() == 1 => Some(*one),
                _ => None,
            }
        };
        let (found, by) = match by_key {
            Some(i) => (Some(i), "key"),
            None => (by_content(), "content"),
        };
        if let Some(i) = found {
            let old = lost.remove(i);
            registry.remove(&old.path);
            changes.push(Change::Moved { from: old.path.clone(), to: asset.path.clone(), key: old.key.clone(), by });
            registry.put(Entry { path: asset.path.clone(), sha256: asset.sha256.clone(), bytes: asset.bytes, updated: now.to_owned(), ..old });
            continue;
        }
        let key = match &asset.doc_key {
            Some(k) if registry.by_key(k).is_none() => k.clone(),
            Some(_) | None => Key::mint()?,
        };
        changes.push(Change::Added { path: asset.path.clone(), key: key.clone() });
        registry.put(Entry { key, path: asset.path.clone(), sha256: asset.sha256.clone(), bytes: asset.bytes, created: now.to_owned(), updated: now.to_owned() });
    }
    for entry in lost {
        if forget(&entry) {
            registry.remove(&entry.path);
            changes.push(Change::Forgotten { path: entry.path, key: entry.key });
        } else {
            changes.push(Change::Lost { path: entry.path, key: entry.key });
        }
    }
    Ok(changes)
}

type Stamp = (u64, Option<SystemTime>);
/// A content hash and size, kept with the file's size and modified time.
type Hashed = HashMap<PathBuf, (Stamp, (String, u64))>;
static HASHES: Mutex<Option<Hashed>> = Mutex::new(None);

/// The content hash and size of the asset at `file`: the SHA-256 of a file,
/// the object a Git LFS pointer names, or for a folder the SHA-256 of its
/// files' paths and hashes in order. Kept per process while the size and
/// modified time stay the same.
///
/// # Errors
/// The file cannot be read.
pub fn content_hash(file: &Path) -> Result<(String, u64), String> {
    let meta = file.metadata().map_err(|err| format!("{}: {err}", file.display()))?;
    if meta.is_dir() {
        return folder_hash(file);
    }
    let stamp = (meta.len(), meta.modified().ok());
    {
        let cache = HASHES.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((then, found)) = cache.as_ref().and_then(|m| m.get(file)) {
            if *then == stamp {
                return Ok(found.clone());
            }
        }
    }
    let bytes = std::fs::read(file).map_err(|err| format!("{}: {err}", file.display()))?;
    let found = lfs_object(&bytes).unwrap_or_else(|| (genos_load::hex(&genos_load::sha256(&bytes)), meta.len()));
    HASHES.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_with(HashMap::new).insert(file.to_path_buf(), (stamp, found.clone()));
    Ok(found)
}

/// The object a Git LFS pointer names: its SHA-256 and size.
fn lfs_object(bytes: &[u8]) -> Option<(String, u64)> {
    let text = std::str::from_utf8(bytes.get(..bytes.len().min(512))?).ok()?;
    if !text.starts_with(LFS_POINTER) {
        return None;
    }
    let oid = text.lines().find_map(|l| l.strip_prefix("oid sha256:"))?.trim().to_owned();
    let size = text.lines().find_map(|l| l.strip_prefix("size "))?.trim().parse().ok()?;
    Some((oid, size))
}

fn folder_hash(dir: &Path) -> Result<(String, u64), String> {
    let mut files: BTreeMap<String, (String, u64)> = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(at) = stack.pop() {
        let entries = std::fs::read_dir(&at).map_err(|err| format!("{}: {err}", at.display()))?;
        for path in entries.filter_map(Result::ok).map(|e| e.path()) {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            if name.starts_with('.') || crate::SKIPPED.contains(&name) {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else {
                files.insert(crate::relative(dir, &path), content_hash(&path)?);
            }
        }
    }
    let mut listing = String::new();
    for (path, (hash, _)) in &files {
        listing.push_str(path);
        listing.push(' ');
        listing.push_str(hash);
        listing.push('\n');
    }
    Ok((genos_load::hex(&genos_load::sha256(listing.as_bytes())), files.values().map(|(_, b)| b).sum()))
}

/// `YYYY-MM-DDTHH:MM:SSZ` for seconds since 1970 (UTC).
#[must_use]
pub fn timestamp(seconds: u64) -> String {
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let rest = seconds % 86_400;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rest / 3600, rest / 60 % 60, rest % 60)
}

/// The time now, as [`timestamp`] writes it.
#[must_use]
pub fn now() -> String {
    timestamp(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs()))
}
