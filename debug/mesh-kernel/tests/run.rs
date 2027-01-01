//! Small runs of the scale benchmark with a sphere and a loft.

use genos_mesh_kernel_debug::{parse_args, run, Options};

#[path = "../../../tests/scratch.rs"]
mod scratch;

#[test]
fn a_loft_master_loads_for_plain_and_mirrored_strokes() -> Result<(), String> {
    let out = scratch::unique_temp_dir();
    let master = out.join("loft.primitive.json");
    std::fs::write(&master, r#"{"kind":"loft","sections":[[0,0,0,1,0.5],[1,0,0.1,0.6,0.4],[2,0,0,0.8,0.5]],"segments":8}"#).map_err(|e| e.to_string())?;
    let report = run(&Options {
        master: Some(master),
        out: Some(out),
        strokes: 2,
        undo: 1,
        mirror_strokes: 2,
        mirror_undo: 1,
        selects: 0,
        ..Options::default()
    })?;
    assert_eq!(report.low_faces, 18);
    assert!(report.undo_exact && report.mirror_undo_exact);
    Ok(())
}

#[test]
fn a_small_run_undoes_exactly_and_writes_its_metrics() {
    let out = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("mesh-scale-run");
    let options = Options { strokes: 12, undo: 5, radius: 0.1, selects: 4, mirror_strokes: 8, mirror_undo: 3, out: Some(out.clone()), ..Options::default() };
    let report = run(&options);
    let Ok(report) = report else {
        assert_eq!(format!("{report:?}"), "ok");
        return;
    };
    assert!(report.high_faces > report.low_faces && report.low_faces > 0, "{report:?}");
    assert_eq!((report.strokes.len(), report.undos.len()), (12, 5));
    assert!(report.undo_exact);
    assert_eq!((report.selects.len(), report.mirror_strokes.len(), report.mirror_undos.len()), (5, 8, 3));
    assert!(report.mirror_undo_exact);
    assert!(report.saved_bytes > 0);
    let names: Vec<&str> = report.phases.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["load", "grow", "multires", "strokes", "undo", "save", "select", "mirror_setup", "mirror_multires", "mirror_strokes", "mirror_undo"]);
    assert!(out.join("metrics.json").exists());
    assert!(!out.join("scale.gmesh").exists(), "the saved file is removed without --keep");
}

#[test]
fn arguments_read_and_a_bad_one_is_named() {
    let args = ["--strokes", "3", "--kinds", "draw,smooth", "--gate", "--target-faces", "5000000", "--mirror-strokes", "7", "--selects", "0", "--subdivide", "3"].map(String::from);
    let options = parse_args(args);
    assert_eq!(options.as_ref().map(|o| (o.strokes, o.kinds.len(), o.gate, o.target_faces, o.mirror_strokes, o.selects, o.subdivide)), Ok((3, 2, true, 5_000_000, 7, 0, 3)));
    assert!(parse_args(["--nope".to_owned()]).err().unwrap_or_default().contains("--nope"));
    assert!(parse_args(["--levels".to_owned()]).is_err());
}
