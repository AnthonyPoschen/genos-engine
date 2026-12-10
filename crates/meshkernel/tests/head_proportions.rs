//! The head template against adult male face norms and the primary reference
//! photographs (`face_measure::NORMS`, `assets/source/head/`).
//!
//! Calibration (`mesh-critique/GATES.md`): every check that gates a fault the
//! user saw on the 2026-12-08 head must fail on that head (kept as a fixture);
//! the guards already passed there and keep the rebuild honest.

use std::collections::BTreeSet;
use std::path::PathBuf;

use genos_meshkernel::face_measure::{failures, measure_with, Photos, NORMS};
use genos_meshkernel::templates::base_head;
use genos_meshkernel::Mesh;

/// Norms the 2026-12-08 head already met: proportions it had right.
const GUARDS: [&str; 15] = [
    "head_breadth",
    "nose_width_al_al",
    "mouth_width_ch_ch",
    "upper_vermilion",
    "ear_length",
    "ear_breadth",
    "brow_ahead_of_cornea",
    "cheek_vector",
    "nasal_tip_protrusion",
    "upper_lip_to_e_line",
    "lower_lip_to_e_line",
    "mentolabial_depth",
    "nostril_facing_down",
    "side_outline_mean",
    "ear_concha_depth",
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn photos() -> Result<Photos, String> {
    let read = |p: &str| std::fs::read_to_string(root().join(p)).map_err(|e| format!("{p}: {e}"));
    Photos::parse(&read("assets/source/head/profile_side.csv")?, &read("assets/source/head/outline_front.csv")?)
}

#[test]
fn base_head_meets_the_face_norms_and_the_photo_outlines() -> Result<(), String> {
    let m = measure_with(&base_head(false)?, Some(&photos()?))?;
    let fails = failures(&m.values);
    assert!(fails.is_empty(), "the head template misses {} norms: {fails:?}", fails.len());
    Ok(())
}

#[test]
fn every_face_check_fails_on_the_old_head_except_the_guards() -> Result<(), String> {
    let text = std::fs::read_to_string(root().join("crates/meshkernel/tests/fixtures/base_head_2026-12-08.json")).map_err(|e| e.to_string())?;
    let old = Mesh::load_text(&text)?;
    let m = measure_with(&old, Some(&photos()?))?;
    let failed: BTreeSet<&str> = failures(&m.values).into_iter().map(|f| f.0).collect();
    let guards: BTreeSet<&str> = GUARDS.into_iter().collect();
    for n in NORMS {
        if guards.contains(n.name) {
            assert!(!failed.contains(n.name), "guard {} fails on the old head: it is a check, list it as one", n.name);
        } else {
            assert!(failed.contains(n.name), "{} passes on the old head that showed the fault: the check measures the wrong thing", n.name);
        }
    }
    Ok(())
}
