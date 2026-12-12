//! Test files must not share temp paths: the tests run in parallel.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

mod common;

#[test]
fn parallel_workers_get_distinct_directories_and_leave_no_files() {
    let workers: Vec<_> = (0..8)
        .map(|_| std::thread::spawn(|| {
            let dirs = [common::unique_temp_dir(), common::unique_temp_dir()];
            for dir in &dirs {
                assert!(dir.is_dir());
                assert!(std::fs::create_dir(dir.join("nested")).is_ok());
                assert!(std::fs::write(dir.join("nested/history.json"), b"history").is_ok());
            }
            dirs
        }))
        .collect();
    let mut seen = std::collections::BTreeSet::new();
    for worker in workers {
        for dir in worker.join().expect("fixture worker") {
            assert!(!dir.exists(), "left scratch files at {}", dir.display());
            assert!(seen.insert(dir), "a scratch directory was reused");
        }
    }
}

#[test]
fn unwinding_a_worker_removes_its_scratch_files() {
    let worker = std::thread::spawn(|| {
        let dir = common::unique_temp_dir();
        std::fs::write(dir.join("partial"), b"incomplete").expect("write fixture");
        std::panic::resume_unwind(Box::new(dir));
    });
    let failure = worker.join().expect_err("worker should unwind");
    let dir = failure.downcast::<std::path::PathBuf>().expect("unwound with fixture path");
    assert!(!dir.exists(), "failed test left {}", dir.display());
}

#[test]
fn no_test_file_builds_a_temp_path_by_hand() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let needle = ["std::env::", "temp_dir()"].concat();
    let mut offenders = Vec::new();
    for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "rs")
            && path.file_name().is_some_and(|n| n != "temp_paths.rs")
            && std::fs::read_to_string(&path).is_ok_and(|s| s.contains(&needle) || s.contains("CARGO_TARGET_TMPDIR"))
        {
            offenders.push(path.display().to_string());
        }
    }
    assert!(offenders.is_empty(), "use common::unique_temp_dir: {offenders:?}");
}
