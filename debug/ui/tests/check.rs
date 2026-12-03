//! Argument parsing and the planted-bug check.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use std::path::PathBuf;

use genos_ui_debug::{apply_mirror, execute, output_dir, parse_args, run_check, Options};

#[test]
fn help_parses_and_check_is_required() {
    let options = parse_args(["--help".to_string()]).expect("parse");
    assert!(options.help);
    let missing = execute(&Options {
        check: false,
        out: None,
        mutate: None,
        help: false,
    });
    assert!(missing.is_err());
}

#[test]
fn the_check_passes_and_skip_undo_fails() {
    let proof = run_check(None).expect("check");
    assert_eq!(proof.panels, 4);
    assert_eq!(proof.wires, 1);
    assert_eq!(proof.undo, 0);
    assert!(run_check(Some("skip_undo")).is_err());
}

#[test]
fn the_output_directory_follows_out_and_the_mirror() {
    let options =
        parse_args(["--out".to_string(), "genos-debug/ui-custom".to_string()]).expect("parse");
    assert_eq!(output_dir(&options), PathBuf::from("genos-debug/ui-custom"));
    let mut mirrored = Options {
        check: false,
        out: None,
        mutate: None,
        help: false,
    };
    apply_mirror(&mut mirrored, Some("genos-debug/ui-env".into())).expect("mirror");
    assert_eq!(output_dir(&mirrored), PathBuf::from("genos-debug/ui-env"));
    let mut kept = options;
    apply_mirror(&mut kept, Some("genos-debug/ui-other".into())).expect("mirror");
    assert_eq!(output_dir(&kept), PathBuf::from("genos-debug/ui-custom"));
}
