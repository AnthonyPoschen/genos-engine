//! Midline-profile landmarks: the bumps and dips along a front profile,
//! found on a built profile with known bumps, moved by fault injection, and
//! listed on the saved heads.

mod common;

use genos_meshkernel::deform_ops::Brush;
use genos_meshkernel::grade::corpus::{load_manifest, Entry};
use genos_meshkernel::grade::harness::{markdown, validate};
use genos_meshkernel::grade::mutate::{curves_markdown, dose_response, mutant, Mutation, Op};
use genos_meshkernel::grade::{Check, Region};
use genos_meshkernel::primitives;
use genos_meshkernel::Mesh;

#[expect(
    clippy::disallowed_methods,
    reason = "a test writes its report where the caller asks"
)]
fn write_report(name: &str, md: &str) {
    eprintln!("{name}\n{md}");
    if let Ok(dir) = std::env::var("GENOS_EVAL_OUT") {
        let _ = std::fs::write(std::path::Path::new(&dir).join(format!("{name}.md")), md);
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "a test finds the corpus folder that lives outside the repo"
)]
fn saved() -> Vec<Entry> {
    let root = std::env::var("GENOS_EVAL_CORPUS").unwrap_or_else(|_| "/workspace/ge-eval".into());
    load_manifest(
        include_str!("corpus/heads.json"),
        std::path::Path::new(&root),
    )
    .map_or_else(|_| Vec::new(), |(e, _)| e)
}

fn check(text: &str) -> Check {
    let parsed = genos_json::parse(text).and_then(|v| Check::from_value(&v));
    assert!(parsed.is_ok(), "{parsed:?}");
    parsed.unwrap_or_else(|_| Check {
        name: String::new(),
        evaluator: String::new(),
        params: genos_json::Value::Null,
        region: String::new(),
        detects: Vec::new(),
        trust: String::new(),
    })
}

const MOVED: &str = "profile_landmark_moved";

/// A flat plate (facing +y, up +z, 1 tall) with three bumps down its
/// midline: a small one at z 0.3, the biggest at 0, one at -0.3. With the
/// crown at z 0.5 and the main (biggest) peak at 0, they sit at 0.4, 1 and
/// 1.6 of the span.
fn bumped() -> Mesh {
    let mut mesh = primitives::grid(1.0, 1.0, 120, 120).unwrap_or_default();
    for (z, radius, strength) in [(0.3, 0.05, 0.015), (0.0, 0.08, 0.03), (-0.3, 0.06, 0.02)] {
        let _ = mesh.brush(Brush::Draw, [0.0, 0.0, z], radius, strength, [0.0; 3]);
    }
    mesh.selection = genos_meshkernel::select::Selection::default();
    mesh
}

fn plate_check() -> Check {
    check(&format!(
        r#"{{"name": "plate_profile", "evaluator": "profile", "region": "whole",
            "params": {{"up": [0, 0, 1], "forward": [0, 1, 0], "rows": 100,
                "expect": [
                    {{"name": "upper bump", "kind": "peak", "target": 0.4, "tolerance": 0.06}},
                    {{"name": "lower bump", "kind": "peak", "target": 1.6, "tolerance": 0.06}}]}},
            "detects": ["{MOVED}"]}}"#
    ))
}

fn plate() -> Entry {
    Entry::synthetic(
        "plate-bumped",
        "profile",
        "plate with three bumps",
        bumped(),
    )
    .region("main", Region::ball([0.0, 0.0, 0.0], 0.12))
    .label("whole", &[], &[MOVED])
}

#[test]
fn profile_landmarks_sit_where_the_bumps_were_built_and_follow_a_moved_one() {
    let base = plate();
    let checks = vec![plate_check()];
    let said = checks[0].run(&base.mesh, &Region::whole(), &base.regions);
    assert!(
        said.as_ref().is_ok_and(|v| !v.flagged),
        "the built control: {said:?}"
    );
    let mut curves = Vec::new();
    let mut variants = vec![base.clone()];
    for (name, dir) in [
        ("main_up", [0.0, 0.0, 1.0]),
        ("main_down", [0.0, 0.0, -1.0]),
    ] {
        let m = Mutation::new(name, Op::Shift { dir }, "main", "whole", MOVED);
        curves.extend(dose_response(
            &base,
            &m,
            &[0.005, 0.01, 0.02, 0.04, 0.08],
            &checks,
        ));
        if let Ok(v) = mutant(&base, &m, 0.08) {
            variants.push(v);
        }
    }
    let grain = Mutation::harmless(
        "grain",
        Op::Noise { wavelength: 0.01 },
        "whole",
        "whole",
        &[MOVED],
    );
    curves.extend(dose_response(&base, &grain, &[0.0002, 0.0005], &checks));
    let mut md = curves_markdown(&curves);
    md.push_str("\n### Confusion over the control and the 0.08 moves\n\n");
    let tables = validate(&variants, &checks);
    md.push_str(&markdown(&tables));
    write_report("profile-synthetic", &md);
    for c in &curves {
        assert!(c.right(), "{}\n{md}", c.mutation);
    }
    assert!(
        tables
            .iter()
            .all(genos_meshkernel::grade::harness::Table::trusted),
        "{md}"
    );
}

/// The landmarks on each saved head's midline, for reading against its
/// reference; no claim is made on them here.
#[test]
fn the_saved_heads_midline_landmarks_are_listed() {
    let entries = saved();
    let probe = check(
        r#"{"name": "head_profile", "evaluator": "profile", "region": "whole",
            "params": {"expect": []}, "detects": ["listing"]}"#,
    );
    let mut md =
        String::from("| head | landmarks (share of crown to the main peak) |\n|---|---|\n");
    for e in &entries {
        let said = probe.run(&e.mesh, &Region::whole(), &e.regions);
        let text = said.map_or_else(|why| format!("{why:?}"), |v| v.note);
        md.push_str(&["| ", &e.id, " | ", &text.replace('|', "/"), " |\n"].concat());
    }
    write_report("profile-saved", &md);
}
