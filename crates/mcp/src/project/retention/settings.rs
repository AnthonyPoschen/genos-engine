//! Project policy is shared by all native and MCP sessions in this checkout.
use super::super::{json, number, Value};
use std::{fs, io::Write, path::Path};

pub(crate) const HISTORY_LIMITS: [(&str, i64); 6] = [
    ("undo_limit", 10_000),
    ("history_mib", 512),
    ("receipt_limit", 65_536),
    ("activity_minutes", 1440),
    ("disconnected_minutes", 1440),
    ("idle_minutes", 1440),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistorySettings {
    pub undo_limit: usize,
    pub history_mib: usize,
    pub receipt_limit: usize,
    pub activity_minutes: u64,
    pub disconnected_minutes: u64,
    pub idle_minutes: u64,
}

impl Default for HistorySettings {
    fn default() -> Self {
        Self {
            undo_limit: 200,
            history_mib: 32,
            receipt_limit: 4096,
            activity_minutes: 60,
            disconnected_minutes: 30,
            idle_minutes: 10,
        }
    }
}

impl HistorySettings {
    pub(super) fn value(self) -> Value {
        json::object([
            (
                "undo_limit",
                number(u64::try_from(self.undo_limit).unwrap_or(u64::MAX)),
            ),
            (
                "history_mib",
                number(u64::try_from(self.history_mib).unwrap_or(u64::MAX)),
            ),
            (
                "receipt_limit",
                number(u64::try_from(self.receipt_limit).unwrap_or(u64::MAX)),
            ),
            ("activity_minutes", number(self.activity_minutes)),
            ("disconnected_minutes", number(self.disconnected_minutes)),
            ("idle_minutes", number(self.idle_minutes)),
        ])
    }

    pub(super) fn patch(mut self, patch: &Value) -> Result<Self, String> {
        let Value::Object(fields) = patch else {
            return Err("expected history settings object".into());
        };
        if fields.is_empty() {
            return Err("provide at least one history setting".into());
        }
        for (i, (key, value)) in fields.iter().enumerate() {
            if fields[..i].iter().any(|(k, _)| k == key) {
                return Err(format!("duplicate history setting {key}"));
            }
            let (_, max) = HISTORY_LIMITS
                .iter()
                .find(|(name, _)| name == key)
                .ok_or_else(|| format!("unknown history setting {key}"))?;
            let n = value
                .as_i64()
                .filter(|n| (1..=*max).contains(n))
                .ok_or_else(|| format!("{key} must be an integer from 1 through {max}"))?;
            let count = usize::try_from(n).map_err(|e| e.to_string())?;
            match key.as_str() {
                "undo_limit" => self.undo_limit = count,
                "history_mib" => self.history_mib = count,
                "receipt_limit" => self.receipt_limit = count,
                "activity_minutes" => self.activity_minutes = n.unsigned_abs(),
                "disconnected_minutes" => self.disconnected_minutes = n.unsigned_abs(),
                "idle_minutes" => self.idle_minutes = n.unsigned_abs(),
                _ => return Err(format!("unknown history setting {key}")),
            }
        }
        Ok(self)
    }

    pub(in crate::project) fn load(root: &Path) -> Result<Self, String> {
        let dir = root.join(".genos");
        let path = dir.join("history.json");
        if !dir.try_exists().map_err(|e| e.to_string())? {
            return Ok(Self::default());
        }
        if dir.canonicalize().as_deref().ok() != Some(dir.as_path()) {
            return Err("invalid .genos directory".into());
        }
        match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Ok(m) if m.is_file() && m.len() <= 4096 => (),
            _ => return Err("expected a regular .genos/history.json of at most 4096 bytes".into()),
        }
        let contents = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        json::parse(&contents)
            .and_then(|v| Self::default().patch(&v))
            .map_err(|e| format!("{}: {e}", path.display()))
    }

    pub(super) fn save(self, root: &Path, previous: Self) -> Result<(), String> {
        let dir = root.join(".genos");
        let path = dir.join("history.json");
        if Self::load(root)? != previous {
            return Err("History settings changed on disk. Reload the project first.".into());
        }
        if !dir.exists() {
            fs::create_dir(&dir).map_err(|e| e.to_string())?;
        }
        if dir.canonicalize().as_deref().ok() != Some(dir.as_path()) {
            return Err("invalid .genos directory".into());
        }
        let tmp = dir.join(format!(".history.{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
        let mut write = || -> std::io::Result<()> {
            writeln!(file, "{}", json::encode(&self.value()))?;
            file.sync_all()?;
            fs::rename(&tmp, &path)
        };
        if let Err(e) = write() {
            let _ = fs::remove_file(&tmp);
            return Err(format!("{}: {e}", path.display()));
        }
        Ok(())
    }
}
