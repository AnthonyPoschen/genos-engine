use super::{Display, Setting};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[expect(
    clippy::disallowed_methods,
    reason = "the launcher reads the config directory before contacting the worker"
)]
pub(crate) fn config_path() -> Option<PathBuf> {
    let absolute = |key| {
        std::env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let config =
        absolute("XDG_CONFIG_HOME").or_else(|| absolute("HOME").map(|p| p.join(".config")))?;
    Some(config.join("genos/editor-display.conf"))
}

fn setting(key: &str) -> Option<Setting> {
    Setting::all().find(|name| name.definition().0 == key)
}

pub(super) fn read(path: &Path) -> io::Result<(Display, String)> {
    let mut display = Display::default();
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok((display, String::new())),
        Err(error) => return Err(error),
        Ok(meta) if !meta.is_file() => return Err(io::Error::other("expected a regular file")),
        Ok(_) => (),
    }
    let input = fs::read_to_string(path)?;
    for (i, line) in input.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .filter(|(key, _)| !key.trim().is_empty())
            .ok_or_else(|| io::Error::other(format!("expected key=value on line {}", i + 1)))?;
        if let Some(name) = setting(key.trim()) {
            display
                .edit(name, value.trim())
                .map_err(|e| io::Error::other(format!("{key}: {e}")))?;
        }
    }
    Ok((display, input))
}

pub(super) fn save(path: &Path, change: Option<(&str, &str)>) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("missing settings directory"))?;
    fs::create_dir_all(parent)?;
    let directory = File::open(parent)?;
    let deadline = Instant::now() + Duration::from_millis(50);
    loop {
        match directory.try_lock() {
            Ok(()) => break,
            Err(fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::park_timeout(Duration::from_millis(1));
            }
            Err(error) => return Err(error.into()),
        }
    }
    let (_, old) = read(path)?;
    let mut text = String::new();
    for line in old.split_inclusive('\n') {
        if let Some((key, _)) = line.split_once('=') {
            if change.map_or_else(
                || setting(key.trim()).is_some(),
                |(name, _)| key.trim() == name,
            ) {
                continue;
            }
        }
        text.push_str(line);
    }
    if let Some((key, value)) = change {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(key);
        text.push('=');
        text.push_str(value);
        text.push('\n');
    }
    if text == old {
        return Ok(());
    }
    if path.try_exists()? && fs::metadata(path)?.permissions().readonly() {
        return Err(io::Error::other("settings file is read-only"));
    }
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temp)?;
    let result = file
        .write_all(text.as_bytes())
        .and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
