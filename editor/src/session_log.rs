use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::net::Shutdown;
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::{
    fs::{FileExt, OpenOptionsExt},
    net::UnixStream,
};
use std::path::Path;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_LOGS: usize = 20;
const MAX_AGE: Duration = Duration::from_hours(30 * 24);
const MAX_BYTES: usize = 4 * 1024 * 1024;

pub(super) struct SessionLog {
    start: Instant,
    terminal: File,
    writer: UnixStream,
    worker: Option<JoinHandle<()>>,
}

pub(super) fn start(out: &Path, scene: &str) -> Option<SessionLog> {
    let dir = out.join("sessions");
    match open(&dir, scene) {
        Ok(log) => Some(log),
        Err(error) => {
            eprintln!("genos-editor: session log unavailable in {}: {error}", dir.display());
            None
        }
    }
}

fn open(dir: &Path, scene: &str) -> io::Result<SessionLog> {
    let terminal = File::from(io::stderr().as_fd().try_clone_to_owned()?);
    let mut mirror = terminal.try_clone()?;
    let (mut reader, writer) = UnixStream::pair()?;
    fs::create_dir_all(dir)?;
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let pid = std::process::id();
    let path = dir.join(format!("editor-{time}-{pid}.log"));
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    file.try_lock().map_err(io::Error::from)?;
    let header = format!("genos-editor unix_ms={time} pid={pid} scene={scene}\n");
    file.write_all(header.as_bytes())?;
    if let Err(error) = prune(dir) {
        eprintln!("genos-editor: could not prune session logs: {error}");
    }
    let worker = thread::Builder::new().name("editor-log".into()).spawn(move || {
        let mut buffer = [0; 8192];
        let mut size = header.len();
        let mut recording = true;
        loop {
            let count = match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => n,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    let _ = writeln!(mirror, "genos-editor: cannot read stderr: {error}");
                    break;
                }
            };
            let bytes = &buffer[..count];
            if recording {
                if let Err(error) = append(&mut file, &header, &mut size, bytes) {
                    let _ = writeln!(mirror, "genos-editor: session log write failed: {error}");
                    recording = false;
                }
            }
            let _ = mirror.write_all(bytes);
        }
    })?;
    redirect(&writer)?;
    eprintln!("genos-editor: session log {}", path.display());
    Ok(SessionLog {
        start: Instant::now(),
        terminal,
        writer,
        worker: Some(worker),
    })
}

fn append(file: &mut File, header: &str, size: &mut usize, bytes: &[u8]) -> io::Result<()> {
    if *size + bytes.len() > MAX_BYTES {
        let mut tail = vec![0; MAX_BYTES / 2];
        let offset = u64::try_from(*size - tail.len()).map_err(io::Error::other)?;
        file.read_exact_at(&mut tail, offset)?;
        file.rewind()?;
        writeln!(file, "{header}[earlier stderr discarded]")?;
        file.write_all(&tail)?;
        let end = file.stream_position()?;
        file.set_len(end)?;
        *size = usize::try_from(end).map_err(io::Error::other)?;
    }
    file.write_all(bytes)?;
    *size += bytes.len();
    Ok(())
}

fn redirect(source: &impl AsRawFd) -> io::Result<()> {
    unsafe extern "C" {
        fn dup2(old: i32, new: i32) -> i32;
    }
    // SAFETY: Both descriptors are live. dup2 atomically replaces stderr, leaving the source open.
    if unsafe { dup2(source.as_raw_fd(), io::stderr().as_raw_fd()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

impl SessionLog {
    pub(super) fn finish(self, code: i32) {
        eprintln!(
            "genos-editor: elapsed_ms={} exit={code}",
            self.start.elapsed().as_millis()
        );
    }
}

impl Drop for SessionLog {
    fn drop(&mut self) {
        let _ = redirect(&self.terminal);
        let _ = self.writer.shutdown(Shutdown::Write);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn prune(dir: &Path) -> io::Result<()> {
    let mut logs = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some((time, pid)) = name
            .to_str()
            .and_then(|s| s.strip_prefix("editor-"))
            .and_then(|s| s.strip_suffix(".log"))
            .and_then(|s| s.split_once('-'))
        else {
            continue;
        };
        if time.parse::<u64>().is_ok() && pid.parse::<u32>().is_ok() && entry.file_type()?.is_file() {
            logs.push((entry.metadata()?.modified()?, entry.path()));
        }
    }
    logs.sort_unstable_by(|a, b| b.cmp(a));
    for (index, (mtime, path)) in logs.into_iter().enumerate() {
        if index < MAX_LOGS && mtime.elapsed().unwrap_or_default() < MAX_AGE {
            continue;
        }
        let file = File::open(&path)?;
        if file.try_lock().is_ok() {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}
