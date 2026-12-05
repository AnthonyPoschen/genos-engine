//! Shared test helpers.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A fresh, empty directory for one test's files. Tests run in parallel
/// threads and processes, so a path built from the process id alone is
/// shared and races; every call here gets its own directory.
#[must_use]
pub fn unique_temp_dir() -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(
        format!(
            "genos-test-{}-{n}-{:?}",
            std::process::id(),
            std::thread::current().id()
        )
        .replace(['(', ')'], ""),
    );
    let _ = std::fs::create_dir_all(&dir);
    dir
}
