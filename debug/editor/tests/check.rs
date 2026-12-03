//! Argument parsing for the editor debug binary.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_editor_debug::{apply_mirror, execute, parse_args, Options};

#[test]
fn help_lists_the_arguments() {
    let options = parse_args(["--help".to_string()]).expect("parse");
    let text = execute(&options).expect("help");
    assert!(text.contains("--out"));
    assert!(text.contains("--mutate"));
    assert!(text.contains("GENOS_EDITOR_OUT"));
}

#[test]
fn out_wins_over_the_mirror() {
    let mut options = Options {
        check: true,
        out: Some("given".into()),
        mutate: None,
        help: false,
    };
    apply_mirror(&mut options, Some("mirrored".into())).expect("mirror");
    let out = options.out.expect("out");
    assert_eq!(out.as_os_str(), "given");
}

#[test]
fn an_empty_mirror_is_an_error() {
    let mut options = Options {
        check: false,
        out: None,
        mutate: None,
        help: false,
    };
    assert!(apply_mirror(&mut options, Some(String::new())).is_err());
}
