//! Scratch space for Cargo integration tests. A path can outlive the helper
//! that built it (including after conversion to a string), but not its thread.

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

struct TestRoot {
    path: PathBuf,
    next: Cell<usize>,
}

impl TestRoot {
    #[expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]
    fn create() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let base = Path::new(env!("CARGO_TARGET_TMPDIR"));
        fs::create_dir_all(base).expect("create Cargo test scratch space");
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!("genos-test-{}-{id}", std::process::id()));
            // A killed process can leave a directory behind and its PID can
            // be reused. Claim a fresh directory without touching the old one.
            let result = fs::create_dir(&path);
            if result.as_ref().is_err_and(|e| e.kind() == std::io::ErrorKind::AlreadyExists) {
                continue;
            }
            result.expect("create test thread directory");
            return Self { path, next: Cell::new(0) };
        }
    }
}

impl Drop for TestRoot {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.path) {
            eprintln!("could not clean {}: {error}", self.path.display());
        }
    }
}

thread_local! {
    static ROOT: TestRoot = TestRoot::create();
}

/// A new empty directory, removed with its contents when the test thread exits.
#[must_use]
#[expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]
pub fn unique_temp_dir() -> PathBuf {
    ROOT.with(|root| {
        let id = root.next.get();
        root.next.set(id + 1);
        let dir = root.path.join(id.to_string());
        fs::create_dir(&dir).expect("create test directory");
        dir
    })
}
