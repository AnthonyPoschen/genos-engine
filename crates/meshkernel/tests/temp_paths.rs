//! Test files must not share temp paths: the tests run in parallel.

mod common;

#[test]
fn every_call_gets_its_own_directory_even_across_threads() {
    let mut seen: Vec<std::path::PathBuf> = (0..8)
        .map(|_| std::thread::spawn(common::unique_temp_dir))
        .filter_map(|h| h.join().ok())
        .collect();
    seen.push(common::unique_temp_dir());
    seen.push(common::unique_temp_dir());
    let distinct: std::collections::BTreeSet<_> = seen.iter().collect();
    assert_eq!(distinct.len(), seen.len());
    assert!(seen.iter().all(|d| d.is_dir()));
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
            && std::fs::read_to_string(&path)
                .unwrap_or_default()
                .contains(&needle)
        {
            offenders.push(path.display().to_string());
        }
    }
    assert!(
        offenders.is_empty(),
        "use common::unique_temp_dir: {offenders:?}"
    );
}
