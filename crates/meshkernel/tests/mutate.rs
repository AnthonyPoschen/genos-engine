//! Fault injection: known-bad variants of good meshes, and the smallest
//! severity each check catches (dose-response).

mod common;

use genos_meshkernel::grade::corpus::{load_manifest, Entry};
use genos_meshkernel::grade::harness::{markdown, validate};
use genos_meshkernel::grade::mutate::{
    curves_markdown, dose_response, mutant, Curve, Mutation, Op,
};
use genos_meshkernel::grade::{pack, Check, Region};

fn checks(names: &[&str]) -> Vec<Check> {
    names
        .iter()
        .flat_map(|n| pack(n).map_or_else(|_| Vec::new(), |p| p.checks))
        .collect()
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

fn moved(before: &Entry, after: &Entry) -> usize {
    before
        .mesh
        .model
        .vertices
        .iter()
        .filter(|(v, p)| after.mesh.model.vertices.get(*v) != Some(*p))
        .count()
}

#[test]
fn a_mutation_edits_only_its_region_and_labels_the_variant() {
    let base = common::generic()
        .into_iter()
        .find(|e| e.id == "ball-smooth")
        .map(|e| e.region("cap", Region::ball([0.0, 1.0, 0.0], 0.3)));
    let Some(base) = base else {
        return;
    };
    let dent = Mutation::new("cap_dent", Op::Dent, "cap", "cap", "lumps");
    let zero = mutant(&base, &dent, 0.0);
    assert!(zero.is_ok(), "{zero:?}");
    let zero = zero.unwrap_or_else(|_| base.clone());
    assert_eq!(moved(&base, &zero), 0);
    assert!(zero.labels[0].clean.contains("lumps"));
    let hit = mutant(&base, &dent, 0.02).unwrap_or_else(|_| base.clone());
    assert!(hit.labels[0].faults.contains("lumps"));
    let touched = moved(&base, &hit);
    assert!(touched > 0);
    // Nothing below the cap moves.
    assert!(base
        .mesh
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[1] < 0.6)
        .all(|(v, p)| hit.mesh.model.vertices.get(v) == Some(p)));
    let quiet = Mutation::harmless(
        "cap_grain",
        Op::Noise { wavelength: 0.01 },
        "cap",
        "cap",
        &["lumps"],
    );
    let grain = mutant(&base, &quiet, 0.001).unwrap_or_else(|_| base.clone());
    assert!(grain.labels[0].clean.contains("lumps"));
}

#[test]
fn a_detached_part_no_longer_shares_a_face_with_its_host() {
    let lip = common::structural()
        .into_iter()
        .find(|e| e.id == "lip-extruded");
    let Some(lip) = lip else { return };
    let cut = Mutation::new("lip_off", Op::Detach, "lip_upper", "lip_upper", "detached");
    let off = mutant(&lip, &cut, 0.02).unwrap_or_else(|_| lip.clone());
    let attached = checks(&["head"])
        .into_iter()
        .find(|c| c.name == "lips_attached");
    let Some(attached) = attached else { return };
    let region = off.regions.get("lip_upper").cloned().unwrap_or_default();
    let said = attached.run(&off.mesh, &region, &off.regions);
    assert!(said.as_ref().is_ok_and(|v| v.flagged), "{said:?}");
}

type Plan = Vec<(Entry, Vec<(Mutation, Vec<f64>)>)>;

const SURFACE: &[&str] = &["stroke_marks", "lumps", "banding"];

/// Depths as a share of the mesh's size.
const DEPTHS: &[f64] = &[0.0005, 0.001, 0.002, 0.004, 0.008];
/// Grain: no deeper than a tenth of its own width.
const GRAIN: &[f64] = &[0.0002, 0.0005, 0.001];

/// The surface mutations, on `area` (broad) and `spot` (lump sized).
fn surface_set(axis: [f64; 3]) -> Vec<(Mutation, Vec<f64>)> {
    vec![
        (
            Mutation::new(
                "bands",
                Op::Bands {
                    axis,
                    wavelength: 0.05,
                },
                "area",
                "area",
                "banding",
            ),
            DEPTHS.to_vec(),
        ),
        (
            Mutation::new("dent", Op::Dent, "spot", "spot", "lumps"),
            DEPTHS.to_vec(),
        ),
        (
            Mutation::harmless(
                "grain",
                Op::Noise { wavelength: 0.01 },
                "area",
                "area",
                SURFACE,
            ),
            GRAIN.to_vec(),
        ),
    ]
}

/// A small ball on the surface at the vertex furthest along `dir`.
fn spot(e: &Entry, dir: [f64; 3], share: f64) -> Region {
    let s = genos_meshkernel::grade::mutate::size(&e.mesh);
    let at = e
        .mesh
        .model
        .vertices
        .values()
        .copied()
        .reduce(|a, b| {
            if b[0] * dir[0] + b[1] * dir[1] + b[2] * dir[2]
                > a[0] * dir[0] + a[1] * dir[1] + a[2] * dir[2]
            {
                b
            } else {
                a
            }
        })
        .unwrap_or([0.0; 3]);
    Region::ball(at, share * s)
}

/// The synthetic controls, each with the mutations that make sense on it.
fn synthetic_plan() -> Plan {
    let generic = common::generic();
    let structural = common::structural();
    let find = |set: &[Entry], id: &str| set.iter().find(|e| e.id == id).cloned();
    let mut plan = Vec::new();
    if let Some(ball) = find(&generic, "ball-smooth") {
        let area = spot(&ball, [0.0, 0.0, 1.0], 0.3);
        let small = spot(&ball, [0.0, 0.0, 1.0], 0.06);
        plan.push((
            ball.region("area", area).region("spot", small),
            surface_set([0.0, 1.0, 0.0]),
        ));
    }
    if let Some(block) = find(&generic, "block-rounded") {
        let area = spot(&block, [0.0, 1.0, 0.0], 0.3);
        let small = spot(&block, [0.0, 1.0, 0.0], 0.06);
        plan.push((
            block.region("area", area).region("spot", small),
            surface_set([1.0, 0.0, 0.0]),
        ));
    }
    if let Some(eye) = find(&structural, "eye-lidded") {
        let eye = eye.region("lid", Region::part("lid_l"));
        plan.push((
            eye,
            vec![(
                Mutation::new("lid_deleted", Op::Delete, "lid", "eye_l", "lid_missing"),
                vec![1.0],
            )],
        ));
    }
    for id in ["lip-extruded", "knob-extruded"] {
        if let Some(lip) = find(&structural, id) {
            plan.push((
                lip,
                vec![(
                    Mutation::new("detach", Op::Detach, "lip_upper", "lip_upper", "detached"),
                    vec![0.001, 0.005, 0.02, 0.05],
                )],
            ));
        }
    }
    plan
}

/// The saved head sessions, on regions they are labelled clean of the
/// fault being injected.
fn saved_plan() -> Plan {
    let mut plan = Vec::new();
    let shift = |dir: [f64; 3]| Op::Shift { dir };
    let offsets = vec![0.01, 0.02, 0.04, 0.06, 0.1];
    for e in saved() {
        if e.id.starts_with("h2-r5") || e.id == "hd-c3" {
            let area = spot(&e, [0.0, 1.0, 0.0], 0.2);
            // A lump or dent the relief checks claim: about 3% of the mesh
            // across. One 10% across is a change of form, not relief: on the
            // dense h2 heads no relief check sees it at any depth, and c3's
            // coarse crown only showed it because there it is a few-vertex
            // pit (2026-12-05 investigation).
            let small = spot(&e, [0.0, 1.0, 0.0], 0.015);
            plan.push((
                e.clone().region("area", area).region("spot", small),
                surface_set([0.0, 1.0, 0.0]),
            ));
        }
        if e.id == "hd-c3" {
            let e = e.clone().region(
                "eyes",
                Region {
                    parts: vec!["eye_l".into(), "eye_r".into()],
                    ..Region::default()
                },
            );
            let moves = [
                ("eyes_up", [0.0, 1.0, 0.0], "eyes", "eye_line"),
                ("eyes_down", [0.0, -1.0, 0.0], "eyes", "eye_line"),
                ("mouth_down", [0.0, -1.0, 0.0], "mouth", "mouth_line"),
                ("mouth_up", [0.0, 1.0, 0.0], "mouth", "mouth_line"),
                ("chin_back", [0.0, 0.0, -1.0], "chin", "chin_recessed"),
            ];
            plan.push((
                e,
                moves
                    .iter()
                    .map(|(name, dir, region, fault)| {
                        (
                            Mutation::new(name, shift(*dir), region, "whole", fault),
                            offsets.clone(),
                        )
                    })
                    .collect(),
            ));
        }
    }
    plan
}

/// The severity a check must catch to be trusted: a fault smaller than
/// this is reported on its curve but left out of the confusion table. For
/// a head 25 cm across, 0.004 is 1 mm of relief and 0.04 is 1 cm of
/// misplacement: loose on purpose.
fn must_catch(op: &Op) -> f64 {
    match op {
        Op::Shift { .. } | Op::Grow => 0.04,
        Op::Scale { .. } => 0.2,
        Op::Detach => 0.005,
        Op::Delete | Op::Erase { .. } | Op::Flatten => 1.0,
        Op::Bands { .. } | Op::Noise { .. } | Op::Dent => 0.004,
    }
}

fn run_plan(plan: &Plan, checks: &[Check]) -> (Vec<Curve>, Vec<Entry>) {
    let mut curves = Vec::new();
    let mut variants = Vec::new();
    for (base, mutations) in plan {
        for (m, doses) in mutations {
            curves.extend(dose_response(base, m, doses, checks));
            let floor = if m.harmless.is_empty() {
                must_catch(&m.op)
            } else {
                0.0
            };
            for d in std::iter::once(&0.0).chain(doses.iter().filter(|d| **d >= floor)) {
                if let Ok(v) = mutant(base, m, *d) {
                    variants.push(v);
                }
            }
        }
    }
    (curves, variants)
}

#[test]
fn dose_response_on_synthetic_controls() {
    let checks = checks(&["surface", "head"]);
    let (curves, variants) = run_plan(&synthetic_plan(), &checks);
    let mut md = curves_markdown(&curves);
    md.push_str(
        "\n### Confusion over the variants at or above the severity a check must catch\n\n",
    );
    md.push_str(&markdown(&validate(&variants, &checks)));
    write_report("dose-synthetic", &md);
    // The structural checks catch their injected faults on clean controls.
    for name in ["lid_coverage", "lips_attached"] {
        assert!(
            curves.iter().filter(|c| c.check == name).all(Curve::right),
            "{name}\n{md}"
        );
    }
}

#[test]
fn dose_response_on_saved_sessions() {
    let plan = saved_plan();
    if plan.is_empty() {
        eprintln!("no saved sessions here; skipped");
        return;
    }
    let checks = checks(&["surface", "head"]);
    let (curves, variants) = run_plan(&plan, &checks);
    let mut md = curves_markdown(&curves);
    md.push_str(
        "\n### Confusion over the variants at or above the severity a check must catch\n\n",
    );
    md.push_str(&markdown(&validate(&variants, &checks)));
    write_report("dose-saved", &md);
}
