use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use genos_cook::{cook_sidecar, sidecar_dependencies, Outcome, Threads};
use genos_load::{set_model_observer, sidecar_path_for};

const POLL: Duration = Duration::from_secs(1);
const MAX_MODELS: usize = 16_384;

pub(super) struct Session(Option<JoinHandle<()>>);

pub(super) fn start() -> Option<Session> {
    let (send, receive) = mpsc::channel();
    let worker = thread::Builder::new()
        .name("editor-cook".into())
        .spawn(move || watch(&receive))
        .map_err(|error| eprintln!("genos-editor: cannot start background cook: {error}"))
        .ok()?;
    let observed = Mutex::new(HashMap::<PathBuf, PathBuf>::new());
    #[cfg(test)]
    let owner = thread::current().id();
    set_model_observer(Some(Box::new(move |path| {
        #[cfg(test)]
        if thread::current().id() != owner {
            return;
        }
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("glb") || ext.eq_ignore_ascii_case("gltf"))
        {
            return;
        }
        let mut paths = observed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let output = sidecar_path_for(path);
        if let Some(first) = paths.get(&output) {
            if first != path {
                eprintln!(
                    "genos-editor: cannot cook {} because {} already uses {}",
                    path.display(),
                    first.display(),
                    output.display()
                );
            }
            return;
        }
        if paths.len() == MAX_MODELS {
            return;
        }
        paths.insert(output, path.to_owned());
        if paths.len() == MAX_MODELS {
            eprintln!("genos-editor: background cook reached the {MAX_MODELS} model limit");
        }
        if send.send(path.to_owned()).is_err() {
            eprintln!(
                "genos-editor: background cook stopped before {}",
                path.display()
            );
        }
    })));
    Some(Session(Some(worker)))
}

impl Drop for Session {
    fn drop(&mut self) {
        set_model_observer(None);
        if self.0.take().is_some_and(|worker| worker.join().is_err()) {
            eprintln!("genos-editor: background cook failed");
        }
    }
}

fn watch(receive: &mpsc::Receiver<PathBuf>) {
    let mut models = Vec::new();
    let mut next = Instant::now() + POLL;
    loop {
        let result = receive.recv_timeout(next.saturating_duration_since(Instant::now()));
        let closing = matches!(result, Err(mpsc::RecvTimeoutError::Disconnected));
        if let Ok(source) = result {
            models.push(Model::cook(source));
        }
        if closing || Instant::now() >= next {
            for model in &mut models {
                if model.files.iter().any(|(path, old)| stamp(path) != *old) {
                    *model = Model::cook(model.source.clone());
                }
            }
            if closing {
                return;
            }
            next = Instant::now() + POLL;
        }
    }
}

type Stamp = Option<(SystemTime, u64)>;

fn stamp(path: &Path) -> Stamp {
    let meta = path.metadata().ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

struct Model {
    source: PathBuf,
    files: Vec<(PathBuf, Stamp)>,
}

impl Model {
    fn cook(source: PathBuf) -> Self {
        let mut files = vec![(source.clone(), stamp(&source))];
        let result = sidecar_dependencies(&source).and_then(|inputs| {
            for path in inputs {
                files.push((path.clone(), stamp(&path)));
            }
            cook_sidecar(&source, Threads::ONE)
        });
        match result {
            Ok((Outcome::Cooked, path)) => eprintln!("genos-editor: cooked {}", path.display()),
            Ok((Outcome::UpToDate, _)) => {}
            Err(error) => eprintln!("genos-editor: cannot cook {}: {error}", source.display()),
        }
        let output = sidecar_path_for(&source);
        files.push((output.clone(), stamp(&output)));
        Self { source, files }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::time::{Duration, Instant};

    fn wait_for_buffer(sidecar: &Path, bytes: &[u8]) {
        let hash = genos_load::sha256(bytes);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if genos_cook::load_cooked(sidecar).is_ok_and(|record| {
                record
                    .inputs
                    .iter()
                    .any(|input| input.uri == "tri.bin" && input.hash == hash)
            }) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "no current sidecar at {}",
                sidecar.display()
            );
            std::thread::park_timeout(Duration::from_millis(20));
        }
    }

    #[test]
    fn editor_load_tracks_external_changes_until_exit() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("genos-editor-cook-{}", std::process::id()));
        fs::create_dir(&dir)?;
        for name in ["tri.gltf", "tri.bin", "quad.png"] {
            fs::copy(
                Path::new("../crates/load/fixtures").join(name),
                dir.join(name),
            )?;
        }
        let source = dir.join("tri.gltf");
        let output = dir.join("tri.gcook");
        let buffer = dir.join("tri.bin");
        let mut bytes = fs::read(&buffer)?;
        let session = super::start().ok_or("worker did not start")?;
        genos_load::load_gltf_file(&source)?;
        wait_for_buffer(&output, &bytes);
        bytes[..4].copy_from_slice(&0.25_f32.to_le_bytes());
        bytes.extend([0; 4]);
        genos_load::write_atomic(&buffer, &bytes)?;
        wait_for_buffer(&output, &bytes);
        drop(session);
        fs::remove_file(&output)?;
        genos_load::load_gltf_file(&source)?;
        assert!(!output.exists());
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
