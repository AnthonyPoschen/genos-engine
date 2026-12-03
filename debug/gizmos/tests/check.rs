//! Argument parsing and the planted-bug check.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use std::path::PathBuf;

use genos_gizmos_debug::{execute, output_dir, parse_args, run_check, shipped_scenes, Options};

#[test]
fn help_parses_and_a_run_needs_a_scene_or_check() {
    let options = parse_args(["--help".to_string()]).expect("parse");
    assert!(options.help);
    let missing = execute(&Options {
        check: false,
        out: Some(PathBuf::from("genos-debug/gizmos-unused")),
        scene: None,
        mutate: None,
        loop_count: 1,
        help: false,
    });
    assert!(missing.is_err());
}

#[test]
fn the_check_passes_and_axis_free_fails() {
    let options = Options {
        check: true,
        out: None,
        scene: None,
        mutate: None,
        loop_count: 1,
        help: false,
    };
    let report = run_check(&options).expect("check");
    assert!((report.axis_delta_x - 1.0).abs() < 0.05);
    assert!(report.axis_off_axis < 1.0e-3);
    assert!((report.ring_degrees - 90.0).abs() < 1.5);
    assert!(report.strokes > 0);
    let mut broken = options.clone();
    broken.mutate = Some("axis_free".to_string());
    assert!(run_check(&broken).is_err());
}

#[test]
fn the_output_directory_follows_out_and_the_scenes_ship() {
    let options = parse_args([
        "--out".to_string(),
        "genos-debug/gizmos-custom".to_string(),
        "--scene".to_string(),
        "translate".to_string(),
        "--loop".to_string(),
        "2".to_string(),
    ])
    .expect("parse");
    assert_eq!(
        output_dir(&options),
        PathBuf::from("genos-debug/gizmos-custom")
    );
    assert_eq!(options.loop_count, 2);
    assert_eq!(shipped_scenes().len(), 4);
}

#[test]
fn a_second_loop_matches_the_first() {
    let options = Options {
        check: false,
        out: Some(PathBuf::from("target/gizmo-loop")),
        scene: Some("translate".to_string()),
        mutate: None,
        loop_count: 2,
        help: false,
    };
    let text = execute(&options).expect("scene");
    assert!(text.contains("\"loops\": 2"));
}
