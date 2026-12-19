use crate::project::Project;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(10);

pub struct Endpoint {
    pub socket: PathBuf,
    uid: u32,
}

impl Endpoint {
    pub fn new(project: &Project, runtime: &Path) -> Result<Self, String> {
        if !runtime.is_absolute() {
            return Err("XDG_RUNTIME_DIR must be absolute".into());
        }
        let uid = fs::metadata("/proc/self").map_err(|e| e.to_string())?.uid();
        let dir = runtime.join("genos-projects");
        for path in [runtime, &dir] {
            if path == dir {
                match fs::DirBuilder::new().mode(0o700).create(path) {
                    Ok(()) => (),
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => (),
                    Err(e) => return Err(e.to_string()),
                }
            }
            let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
            if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
                return Err(format!(
                    "{} must be a private directory owned by this user",
                    path.display()
                ));
            }
        }
        let hash = genos_load::sha256(project.root.as_os_str().as_encoded_bytes());
        let socket = dir.join(format!("{}.sock", genos_load::hex(&hash[..12])));
        Ok(Self { socket, uid })
    }

    pub fn lock(&self, kind: &str) -> Result<File, String> {
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(self.socket.with_extension(kind))
            .map_err(|e| e.to_string())?;
        let deadline = Instant::now() + TIMEOUT;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(fs::TryLockError::WouldBlock)
                    if kind == "startup" && Instant::now() < deadline =>
                {
                    std::thread::park_timeout(Duration::from_millis(10));
                }
                Err(e) => return Err(format!("project {kind} lock: {e}")),
            }
        }
    }

    pub fn check(&self, stream: &UnixStream) -> Result<i32, String> {
        #[repr(C)]
        struct Credentials {
            pid: i32,
            uid: u32,
            gid: u32,
        }
        extern "C" {
            fn getsockopt(
                fd: i32,
                level: i32,
                option: i32,
                value: *mut Credentials,
                len: *mut u32,
            ) -> i32;
        }
        let mut peer = Credentials {
            pid: 0,
            uid: 0,
            gid: 0,
        };
        let size = u32::try_from(std::mem::size_of::<Credentials>()).map_err(|e| e.to_string())?;
        let mut len = size;
        // SAFETY: Linux SOL_SOCKET/SO_PEERCRED fills at most len bytes in the live ucred buffer.
        if unsafe { getsockopt(stream.as_raw_fd(), 1, 17, &raw mut peer, &raw mut len) } != 0 {
            return Err(io::Error::last_os_error().to_string());
        }
        if len != size || peer.uid != self.uid {
            return Err("project socket owner mismatch".into());
        }
        stream
            .set_read_timeout(Some(Duration::from_secs(60)))
            .and_then(|()| stream.set_write_timeout(Some(Duration::from_secs(60))))
            .map(|()| peer.pid)
            .map_err(|e| e.to_string())
    }

    pub fn generation(&self) -> Option<(u64, u64)> {
        self.socket
            .symlink_metadata()
            .ok()
            .map(|m| (m.dev(), m.ino()))
    }

    pub fn probe(&self) -> Result<Option<UnixStream>, String> {
        match UnixStream::connect(&self.socket) {
            Ok(stream) => {
                self.check(&stream)?;
                Ok(Some(stream))
            }
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => {
                Ok(None)
            }
            Err(e) => Err(format!("{}: {e}", self.socket.display())),
        }
    }

    pub fn connect(&self, project: &Project) -> Result<UnixStream, String> {
        if let Some(stream) = self.probe()? {
            return Ok(stream);
        }
        let _gate = self.lock("startup")?;
        if let Some(stream) = self.probe()? {
            return Ok(stream);
        }
        let log = self.socket.with_extension("log");
        let stderr = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(&log)
            .map_err(|e| e.to_string())?;
        let mut child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
            .args(["mcp", "backend", "--project"])
            .arg(&project.root)
            .current_dir(&project.root)
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(stderr)
            .spawn()
            .map_err(|e| e.to_string())?;
        let result = self.ready(&mut child);
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        result.map_err(|e| format!("{e}; see {}", log.display()))
    }

    fn ready(&self, child: &mut Child) -> Result<UnixStream, String> {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                return Err(format!("project backend exited ({status})"));
            }
            if let Some(stream) = self.probe()? {
                return Ok(stream);
            }
            if Instant::now() >= deadline {
                return Err("project backend startup timed out".into());
            }
            std::thread::park_timeout(Duration::from_millis(10));
        }
    }
}
