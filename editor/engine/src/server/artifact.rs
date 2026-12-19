//! Identify the executable of the authenticated peer, even if a rebuild unlinks it.
use genos_load::{hex, Sha256};
use std::fs::{self, File};
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone)]
pub(super) struct Artifact {
    pub path: PathBuf,
    pub digest: String,
    file: Arc<File>,
}

impl Artifact {
    pub fn process(pid: i32, known: &[&Self]) -> Result<Self, String> {
        let exe = PathBuf::from(format!("/proc/{pid}/exe"));
        let path = fs::read_link(&exe).map_err(|e| e.to_string())?;
        Self::open(path, &exe, known)
    }

    fn open(path: PathBuf, source: &Path, known: &[&Self]) -> Result<Self, String> {
        let mut file = File::open(source).map_err(|e| format!("{}: {e}", source.display()))?;
        let meta = file.metadata().map_err(|e| e.to_string())?;
        // A running Linux executable cannot be modified in place. Reuse its digest only
        // while a live process holds that inode as its executable.
        for other in known {
            let m = other.file.metadata().map_err(|e| e.to_string())?;
            if (m.dev(), m.ino()) == (meta.dev(), meta.ino()) {
                return Ok(Self {
                    path,
                    ..(*other).clone()
                });
            }
        }
        let mut hash = Sha256::new();
        let mut buf = vec![0; 128 * 1024];
        loop {
            let n = file.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
        }
        Ok(Self {
            path,
            digest: hex(&hash.finish()),
            file: Arc::new(file),
        })
    }

    // Linux resolves the FD before closing it on exec. A rename cannot redirect a launch.
    pub fn executable(&self) -> PathBuf {
        PathBuf::from(format!("/proc/self/fd/{}", self.file.as_raw_fd()))
    }

    pub fn recheck(&self, running: &Self) -> Result<Self, String> {
        let now = Self::open(self.path.clone(), &self.path, &[running])
            .map_err(|e| format!("queued artifact changed or disappeared: {e}"))?;
        if self.digest != now.digest {
            return Err(format!(
                "queued artifact changed from {} to {}. Run mcp restart again to select this build",
                self.digest, now.digest
            ));
        }
        Ok(now)
    }
}
