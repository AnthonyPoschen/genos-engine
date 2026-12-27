//! A checkout-local, read-only view into a standalone terrain window.
//! Connecting requests one fresh reply. No command bytes are accepted.
use crate::{
    discover::process_starttime,
    json::{self, Value},
};
use std::{
    fs,
    io::{Read, Write},
    os::unix::{
        fs::{FileTypeExt, MetadataExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const LIMIT: usize = 4 * 1024 * 1024;

#[allow(
    clippy::disallowed_methods,
    reason = "Use the same private Linux runtime as the project server"
)]
fn runtime() -> Option<PathBuf> {
    let uid = fs::metadata("/proc/self").ok()?.uid();
    let path = std::env::var_os("XDG_RUNTIME_DIR")
        .map_or_else(|| PathBuf::from(format!("/run/user/{uid}")), PathBuf::from);
    let meta = fs::symlink_metadata(&path).ok()?;
    (path.is_absolute() && meta.is_dir() && meta.uid() == uid && private_permissions(meta.mode()))
        .then_some(path)
}

fn private_permissions(mode: u32) -> bool {
    // Group and other access occupy the six least significant permission bits.
    mode.trailing_zeros() >= 6
}

fn prefix(root: &Path) -> String {
    let hash = genos_load::sha256(root.as_os_str().as_encoded_bytes());
    format!("genos-view-{}-", genos_load::hex(&hash[..12]))
}

/// The editor owns this listener for its window's lifetime.
pub struct Publisher {
    socket: UnixListener,
    path: PathBuf,
    root: PathBuf,
}

impl Publisher {
    /// Only game checkouts with a private runtime opt in.
    pub fn open() -> Option<Self> {
        let root = std::env::current_dir().ok()?.canonicalize().ok()?;
        if !root.join(".genos/project.toml").is_file() {
            return None;
        }
        Self::bind(root, &runtime()?)
    }

    fn bind(root: PathBuf, dir: &Path) -> Option<Self> {
        let pid = std::process::id();
        let path = dir.join(format!(
            "{}{pid}-{}",
            prefix(&root),
            process_starttime(pid)?
        ));
        let socket = UnixListener::bind(&path).ok()?;
        let publisher = Self { socket, path, root };
        publisher.socket.set_nonblocking(true).ok()?;
        Some(publisher)
    }

    /// Check for one waiting inspector. Do no scene I/O or serialization on idle frames.
    pub fn poll(&self, scene: Option<&Path>, context: impl FnOnce() -> Option<Value>) {
        let Ok((mut client, _)) = self.socket.accept() else {
            return;
        };
        let Some(path) = scene.and_then(|p| p.canonicalize().ok()) else {
            return;
        };
        if !path.starts_with(&self.root)
            || client
                .set_write_timeout(Some(Duration::from_millis(40)))
                .is_err()
        {
            return;
        }
        let Some(Value::Object(mut fields)) = context() else {
            return;
        };
        fields.retain(|(key, _)| matches!(key.as_str(), "scene" | "camera" | "marked_cells"));
        // A stalled inspector must never hold up presentation.
        let _ = std::thread::Builder::new()
            .name("terrain-view".into())
            .spawn(move || {
                let reply = json::encode(&Value::Object(fields));
                if reply.len() < LIMIT {
                    let _ = client.write_all(reply.as_bytes());
                }
            });
    }
}

impl Drop for Publisher {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// The newest responding standalone terrain window in this checkout, if one is open.
pub fn read(root: &Path) -> Option<Value> {
    read_in(root, &runtime()?)
}

fn read_in(root: &Path, dir: &Path) -> Option<Value> {
    let prefix = prefix(root);
    let mut candidates = Vec::new();
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let name = entry.file_name();
        let Some((pid, start)) = name
            .to_str()
            .and_then(|s| s.strip_prefix(&prefix))
            .and_then(|s| s.split_once('-'))
            .and_then(|(pid, start)| Some((pid.parse::<u32>().ok()?, start.parse::<u64>().ok()?)))
        else {
            continue;
        };
        if process_starttime(pid) != Some(start) {
            continue;
        }
        if fs::read_link(format!("/proc/{pid}/cwd")).as_deref().ok() != Some(root) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if meta.file_type().is_socket() {
            candidates.push((meta.modified().ok(), entry.path()));
        }
    }
    if candidates.is_empty() {
        return None;
    }
    candidates.sort_unstable();
    // A full socket backlog can block connect itself. Stop waiting for the
    // optional view even then, without delaying the shared document reply.
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let timeout = Duration::from_millis(500);
    std::thread::Builder::new()
        .name("terrain-inspector".into())
        .spawn(move || {
            let _ = tx.send(query(candidates.into_iter().rev().map(|(_, path)| path)));
        })
        .ok()?;
    rx.recv_timeout(timeout).ok().flatten()
}

fn query(mut candidates: impl Iterator<Item = PathBuf>) -> Option<Value> {
    let deadline = Instant::now() + Duration::from_millis(500);
    candidates.find_map(|path| {
        if Instant::now() >= deadline {
            return None;
        }
        let socket = UnixStream::connect(path).ok()?;
        socket
            .set_read_timeout(Some(deadline.saturating_duration_since(Instant::now())))
            .ok()?;
        let mut text = String::new();
        if socket
            .take(u64::try_from(LIMIT).ok()?)
            .read_to_string(&mut text)
            .ok()?
            >= LIMIT
        {
            return None;
        }
        let view = json::parse(&text).ok()?;
        view.get("marked_cells")?;
        Some(view)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_live_cells_in_the_selected_checkout() -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::current_dir()?.canonicalize()?;
        let dir = std::env::temp_dir().join(format!("genos-view-test-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let publisher = Publisher::bind(root.clone(), &dir).ok_or("publisher failed")?;
        let scene = root.join("Cargo.toml");
        assert!(read_in(&dir, &dir).is_none());
        for (path, n) in [(&dir, 0), (&scene, 1), (&scene, 2)] {
            let reply = std::thread::scope(|scope| {
                let reader = scope.spawn(|| read_in(&root, &dir));
                let deadline = Instant::now() + Duration::from_secs(2);
                while !reader.is_finished() && Instant::now() < deadline {
                    publisher.poll(Some(path), || {
                        Some(json::object([
                            ("scene", json::string("world")),
                            ("camera", json::object([])),
                            ("marked_cells", json::int(n)),
                            ("requests", json::array(Vec::new())),
                        ]))
                    });
                    std::thread::yield_now();
                }
                reader.join().ok().flatten()
            });
            if n == 0 {
                assert!(reply.is_none());
            } else {
                let view = reply.ok_or("missing view")?;
                assert_eq!(view.get("marked_cells"), Some(&json::int(n)));
                assert!(view.get("requests").is_none());
            }
        }
        drop(publisher);
        assert!(read_in(&root, &dir).is_none());
        fs::remove_dir(dir)?;
        Ok(())
    }
}
