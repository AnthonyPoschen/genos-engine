use crate::json::{self, Value};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const SCHEMA: i64 = 1;

#[derive(Clone, Copy)]
pub(super) enum OpenMode<'a> {
    Recover,
    Resume(&'a Value),
}

pub(super) struct Journal {
    scene: PathBuf,
    path: PathBuf,
}

#[derive(Clone, Debug)]
pub(super) struct Record {
    pub(super) revision: u64,
    pub(super) saved_revision: u64,
    pub(super) text: String,
    pub(super) history: Value,
}

struct EncodedRecord {
    digest: String,
    data: String,
}

#[derive(Clone, Copy)]
enum Phase {
    Edit,
    Saving,
    Saved,
}

impl Journal {
    pub(super) fn new(directory: &Path, scene: &Path, mode: OpenMode<'_>) -> Result<Self, String> {
        let root = directory
            .canonicalize()
            .map_err(|e| format!("{}: {e}", directory.display()))?;
        let scene = scene
            .canonicalize()
            .map_err(|e| format!("{}: {e}", scene.display()))?;
        if !scene.starts_with(&root) || scene.to_str().is_none() {
            return Err("The scene must have a UTF-8 path inside the project".into());
        }
        let debug = root.join("genos-debug");
        let dir = debug.join("project-server");
        for path in [&debug, &dir] {
            let failure = |e| format!("{}: {e}", path.display());
            if matches!(mode, OpenMode::Recover) {
                let builder = &mut fs::DirBuilder::new();
                #[cfg(unix)]
                builder.mode(0o700);
                match builder.create(path) {
                    Ok(()) => sync_parent(path).map_err(failure)?,
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => (),
                    Err(e) => return Err(failure(e)),
                }
            }
            let meta = path.symlink_metadata().map_err(failure)?;
            if !meta.is_dir() {
                return Err(format!(
                    "{} must be a directory without symlinks",
                    path.display()
                ));
            }
        }
        let key = genos_load::hex(&genos_load::sha256(scene.as_os_str().as_encoded_bytes()));
        Ok(Self {
            scene,
            path: dir.join(format!("{key}.json")),
        })
    }

    fn failure(&self, reason: impl std::fmt::Display) -> String {
        format!(
            "Recovery file {} for {}: {reason}",
            self.path.display(),
            self.scene.display()
        )
    }

    fn check_path(&self) -> Result<Option<fs::Metadata>, String> {
        let parent = self.path.parent().ok_or("missing recovery directory")?;
        if parent.canonicalize().as_deref().ok() != Some(parent) {
            return Err(self.failure("the recovery directory changed"));
        }
        #[cfg(unix)]
        {
            let meta = parent.metadata().map_err(|e| self.failure(e))?;
            #[cfg(target_os = "linux")]
            if meta.uid()
                != fs::metadata("/proc/self")
                    .map_err(|e| self.failure(e))?
                    .uid()
            {
                return Err(self.failure("the recovery directory must belong to this user"));
            }
            if meta.mode() & 0o077 != 0 {
                return Err(self.failure("the recovery directory must be private (mode 0700)"));
            }
        }
        match self.path.symlink_metadata() {
            Ok(meta) if meta.is_file() => {
                #[cfg(unix)]
                if meta.mode() & 0o077 != 0 || meta.nlink() != 1 {
                    return Err(self.failure("expected a private file without links"));
                }
                Ok(Some(meta))
            }
            Ok(_) => Err(self.failure("expected a regular file without symlinks")),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(self.failure(e)),
        }
    }

    fn activity(root: &Path) -> Self {
        Self {
            scene: root.into(),
            path: root.join("genos-debug/project-server/activity.log"),
        }
    }

    pub(super) fn load_activity(root: &Path) -> Result<Value, String> {
        let log = Self::activity(root);
        let Some(meta) = log.check_path()? else {
            return Ok(json::array(Vec::new()));
        };
        if meta.len() > 4 * 1024 * 1024 {
            return Err(log.failure("activity log exceeds 4 MiB"));
        }
        json::parse(&fs::read_to_string(&log.path).map_err(|e| log.failure(e))?)
    }

    pub(super) fn store_activity(root: &Path, rows: &Value) -> Result<(), String> {
        let log = Self::activity(root);
        if log.check_path()?.is_none() && rows.as_array().is_some_and(<[Value]>::is_empty) {
            return Ok(());
        }
        replace(&log.path, json::encode(rows).as_bytes()).map_err(|e| log.failure(e))
    }

    pub(super) fn load(&self, base: &str, mode: OpenMode<'_>) -> Result<Option<Record>, String> {
        if self.check_path()?.is_none() {
            return match mode {
                OpenMode::Recover => Ok(None),
                OpenMode::Resume(_) => Err(self.failure("missing checkpoint")),
            };
        }
        let raw = fs::read_to_string(&self.path).map_err(|e| self.failure(e))?;
        let file = json::parse(&raw).map_err(|e| self.failure(e))?;
        let snapshot = file
            .get("snapshot")
            .ok_or_else(|| self.failure("missing snapshot"))?;
        if snapshot.get("schema") != Some(&json::int(SCHEMA)) {
            return Err(self.failure("unsupported schema"));
        }
        if snapshot.get("scene").and_then(Value::as_str) != self.scene.to_str() {
            return Err(self.failure("scene path mismatch"));
        }
        let digest = hash(&json::encode(snapshot));
        if file.get("sha256").and_then(Value::as_str) != Some(&digest) {
            return Err(self.failure("snapshot checksum mismatch"));
        }
        let invalid = || self.failure("invalid snapshot");
        let mut record = Record {
            revision: snapshot
                .get("revision")
                .and_then(Value::as_u64)
                .ok_or_else(invalid)?,
            saved_revision: snapshot
                .get("saved_revision")
                .and_then(Value::as_u64)
                .ok_or_else(invalid)?,
            text: snapshot
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?
                .to_owned(),
            history: snapshot.get("history").ok_or_else(invalid)?.clone(),
        };
        let saving = snapshot
            .get("saving")
            .and_then(Value::as_bool)
            .ok_or_else(invalid)?;
        let original = snapshot
            .get("base_sha256")
            .and_then(Value::as_str)
            .ok_or_else(invalid)?;
        if record.saved_revision > record.revision
            || (record.saved_revision == record.revision && original != hash(&record.text))
        {
            return Err(invalid());
        }
        if let OpenMode::Resume(expected) = mode {
            if saving || original != hash(base) || self.manifest(&record, digest) != *expected {
                return Err(self.failure("checkpoint mismatch"));
            }
            return Ok(Some(record));
        }
        if saving && record.text == base {
            self.finish_save(&record)?;
            record.saved_revision = record.revision;
        } else if original != hash(base) {
            if saving || record.saved_revision != record.revision {
                return Err(self.failure(
                    "recovery conflict. The scene changed on disk. Compare snapshot.text with the scene before moving the recovery file aside",
                ));
            }
            let revision = record.revision.checked_add(1).ok_or_else(invalid)?;
            record = Record {
                revision,
                saved_revision: revision,
                text: base.into(),
                history: Value::Null,
            };
            self.write(base, &record, Phase::Saved)?;
        } else if saving {
            self.store(base, &record)?;
        }
        Ok(Some(record))
    }

    pub(super) fn checkpoint(&self, base: &str, record: &Record) -> Result<Value, String> {
        self.check_source(base)?;
        let encoded = self.encode(base, record, Phase::Edit)?;
        if self.check_path()?.is_some() {
            let current = fs::read(&self.path).map_err(|e| self.failure(e))?;
            if current != encoded.data.as_bytes() {
                return Err(self.failure("journal differs from the open document"));
            }
        } else if record.revision != 1 || record.saved_revision != 1 {
            return Err(self.failure("missing journal for the open document"));
        }
        self.persist(&encoded)?;
        Ok(self.manifest(record, encoded.digest))
    }

    fn manifest(&self, record: &Record, digest: String) -> Value {
        json::object([
            ("path", json::string(self.scene.display().to_string())),
            ("journal", json::string(self.path.display().to_string())),
            ("revision", super::number(record.revision)),
            ("saved_revision", super::number(record.saved_revision)),
            ("sha256", json::string(digest)),
        ])
    }

    pub(super) fn store(&self, base: &str, record: &Record) -> Result<(), String> {
        self.write(base, record, Phase::Edit)
    }

    pub(super) fn save(&self, base: &str, record: &Record) -> Result<(), String> {
        self.check_source(base)?;
        self.write(base, record, Phase::Saving)?;
        if let Err(error) = self
            .check_source(base)
            .and_then(|()| genos_scene_lib::replace_scene_text(&self.scene, &record.text))
        {
            self.store(base, record)
                .map_err(|e| format!("{error}. Cannot clear save intent. {e}"))?;
            return Err(error);
        }
        self.finish_save(record)
    }

    fn finish_save(&self, record: &Record) -> Result<(), String> {
        let committed = |e| format!("Scene replaced. Reopen before retrying. {e}");
        File::open(&self.scene)
            .and_then(|file| file.sync_all())
            .and_then(|()| sync_parent(&self.scene))
            .map_err(|e| committed(self.failure(e)))?;
        self.write(&record.text, record, Phase::Saved)
            .map_err(committed)
    }

    fn check_source(&self, base: &str) -> Result<(), String> {
        if self.scene.canonicalize().as_ref().ok() != Some(&self.scene)
            || fs::read_to_string(&self.scene).map_err(|e| self.failure(e))? != base
        {
            return Err(self.failure("scene changed on disk"));
        }
        Ok(())
    }

    fn write(&self, base: &str, record: &Record, phase: Phase) -> Result<(), String> {
        self.persist(&self.encode(base, record, phase)?)
    }

    fn encode(&self, base: &str, record: &Record, phase: Phase) -> Result<EncodedRecord, String> {
        let saved = if matches!(phase, Phase::Saved) {
            record.revision
        } else {
            record.saved_revision
        };
        let number = |n| {
            i64::try_from(n)
                .map(json::int)
                .map_err(|_| self.failure("revision overflow"))
        };
        let snapshot = json::object([
            ("schema", json::int(SCHEMA)),
            ("scene", json::string(self.scene.display().to_string())),
            ("base_sha256", json::string(hash(base))),
            ("saving", json::bool(matches!(phase, Phase::Saving))),
            ("revision", number(record.revision)?),
            ("saved_revision", number(saved)?),
            ("text", json::string(&record.text)),
            ("history", record.history.clone()),
        ]);
        let digest = hash(&json::encode(&snapshot));
        let data = json::encode(&json::object([
            ("sha256", json::string(&digest)),
            ("snapshot", snapshot),
        ]));
        Ok(EncodedRecord { digest, data })
    }

    fn persist(&self, encoded: &EncodedRecord) -> Result<(), String> {
        if self
            .check_path()?
            .is_some_and(|meta| meta.permissions().readonly())
        {
            return Err(self.failure("journal is read-only"));
        }
        replace(&self.path, encoded.data.as_bytes()).map_err(|e| self.failure(e))
    }
}

fn hash(text: &str) -> String {
    genos_load::hex(&genos_load::sha256(text.as_bytes()))
}

fn replace(path: &Path, data: &[u8]) -> io::Result<()> {
    let temp = path.with_extension("tmp");
    match fs::remove_file(&temp) {
        Ok(()) => (),
        Err(e) if e.kind() == ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    let mut options = File::options();
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.write(true).create_new(true).open(&temp)?;
    file.write_all(data)?;
    file.sync_all()?;
    fs::rename(&temp, path)?;
    sync_parent(path).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!(
                "Recovery file replaced but directory sync failed. Reopen to check revision. {e}"
            ),
        )
    })
}

fn sync_parent(path: &Path) -> io::Result<()> {
    let parent = path.parent().ok_or(ErrorKind::InvalidInput)?;
    File::open(parent)?.sync_all()
}

#[cfg(test)]
mod tests;
