//! The grading framework: regions, checks, packs, and the validation
//! harness's confusion counts, on the synthetic corpus (which needs no
//! files) and, when the saved head sessions are on this machine, on those.

mod common;

use std::collections::BTreeMap;
use std::fmt::Write as _;

use genos_meshkernel::grade::corpus::{load_manifest, Entry};
use genos_meshkernel::grade::harness::{markdown, validate, Table};
use genos_meshkernel::grade::{grade, pack, Check, Pack, Region};

fn checks(names: &[&str]) -> Vec<Check> {
    names
        .iter()
        .flat_map(|n| pack(n).map_or_else(|_| Vec::new(), |p| p.checks))
        .collect()
}

fn trusted(tables: &[Table], name: &str) -> bool {
    tables
        .iter()
        .find(|t| t.check == name)
        .is_some_and(Table::trusted)
}

/// The corpus folder, from `GENOS_EVAL_CORPUS`.
#[expect(
    clippy::disallowed_methods,
    reason = "a test finds the corpus folder that lives outside the repo"
)]
fn saved_root() -> String {
    std::env::var("GENOS_EVAL_CORPUS").unwrap_or_else(|_| "/workspace/ge-eval".into())
}

/// The saved sessions and imported controls, when present.
fn saved() -> Vec<Entry> {
    let root = saved_root();
    match load_manifest(
        include_str!("corpus/heads.json"),
        std::path::Path::new(&root),
    ) {
        Ok((entries, skipped)) => {
            for s in skipped {
                eprintln!("skipped {}: {}", s.id, s.why);
            }
            entries
        }
        Err(e) => {
            eprintln!("manifest: {e}");
            Vec::new()
        }
    }
}

/// Write the tables where `GENOS_EVAL_OUT` says, for the validation doc.
#[expect(
    clippy::disallowed_methods,
    reason = "a test writes its report where the caller asks"
)]
fn write_report(name: &str, md: &str) {
    if let Ok(dir) = std::env::var("GENOS_EVAL_OUT") {
        let _ = std::fs::write(std::path::Path::new(&dir).join(format!("{name}.md")), md);
    }
}

fn report(name: &str, tables: &[Table]) {
    let md = markdown(tables);
    eprintln!("{name}\n{md}");
    write_report(name, &md);
}

#[test]
fn every_shipped_pack_parses_and_names_known_evaluators() {
    for (name, text) in genos_meshkernel::grade::packs() {
        let parsed = Pack::parse(text);
        assert!(parsed.is_ok(), "{name}: {parsed:?}");
        let p = parsed.unwrap_or_else(|_| Pack {
            name: String::new(),
            about: String::new(),
            checks: vec![],
        });
        assert!(!p.checks.is_empty(), "{name}");
        for c in &p.checks {
            assert!(
                genos_meshkernel::grade::evaluator(&c.evaluator, &c.params).is_ok(),
                "{name}/{}: {}",
                c.name,
                c.evaluator
            );
        }
    }
}

#[test]
fn a_region_is_parts_then_a_ball_then_less_excluded_parts() {
    let mut mesh = common::smooth_ball();
    let front: Vec<u64> = mesh
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[2] > 0.5)
        .map(|(id, _)| *id)
        .collect();
    let _ = mesh.add_part("front", None, &front, &[]);
    let all = Region::whole().vertices(&mesh).unwrap_or_default();
    assert_eq!(all.len(), mesh.model.vertices.len());
    let part = Region::part("front").vertices(&mesh).unwrap_or_default();
    assert_eq!(part.len(), front.len());
    let ball = Region {
        parts: vec!["front".into()],
        ball: Some(([0.0, 0.0, 1.0], 0.3)),
        exclude: vec![],
    };
    let in_ball = ball.vertices(&mesh).unwrap_or_default();
    assert!(!in_ball.is_empty() && in_ball.len() < part.len());
    let without = Region {
        exclude: vec!["front".into()],
        ..Region::whole()
    };
    assert_eq!(
        without.vertices(&mesh).unwrap_or_default().len(),
        all.len() - front.len()
    );
    assert!(Region::part("nope").vertices(&mesh).is_err());
}

#[test]
fn the_harness_counts_each_labelled_case_once_and_skips_unlabelled_ones() {
    let check: Vec<Check> = checks(&["surface"])
        .into_iter()
        .filter(|c| c.name == "relief_organic")
        .collect();
    assert_eq!(check.len(), 1);
    let entries = vec![
        Entry::synthetic("smooth", "a", "", common::smooth_ball()).label(
            "whole",
            &[],
            &["stroke_marks", "lumps"],
        ),
        Entry::synthetic("stroked", "b", "", common::stroked_ball()).label(
            "whole",
            &["stroke_marks"],
            &[],
        ),
        // Clean of strokes but silent on lumps: not evidence for a check
        // that claims both, so left out.
        Entry::synthetic("half", "a", "", common::smooth_ball()).label(
            "whole",
            &[],
            &["stroke_marks"],
        ),
        // No such region on this entry.
        Entry::synthetic("other", "a", "", common::smooth_ball()).label(
            "eye",
            &["stroke_marks"],
            &[],
        ),
    ];
    let t = &validate(&entries, &check)[0];
    assert_eq!(t.cases.len(), 2);
    assert!(t.cases.iter().all(|c| c.region == "whole"));
    assert_eq!(
        (t.total.tp, t.total.tn, t.total.fp, t.total.fn_),
        (1, 1, 0, 0)
    );
    assert!(t.trusted());
    assert_eq!(t.by_subject.len(), 2);
}

#[test]
fn a_check_with_nothing_to_measure_is_not_applicable_and_never_trusted() {
    let entries = vec![
        Entry::synthetic("plain", "a", "", common::smooth_ball()).label(
            "whole",
            &[],
            &["silhouette"],
        ),
        Entry::synthetic("plain2", "a", "", common::smooth_ball()).label(
            "whole",
            &["silhouette"],
            &[],
        ),
    ];
    let t = &validate(&entries, &checks(&["surface"])[..1])[0];
    assert_eq!((t.total.unmet, t.total.tp, t.total.tn), (2, 0, 0));
    assert!(!t.trusted());
    assert!(t.total.verdict().contains("no positives"));
}

#[test]
fn grade_runs_only_the_checks_whose_region_the_caller_named() {
    let mesh = common::stroked_ball();
    let checks = checks(&["surface"]);
    let regions = BTreeMap::from([("whole".to_owned(), Region::whole())]);
    let results = grade(&mesh, &checks, &regions);
    assert_eq!(results.len(), checks.len());
    let organic = results
        .iter()
        .find(|(c, _)| c.name == "relief_organic")
        .map(|(_, r)| r.clone());
    assert_eq!(organic.and_then(Result::ok).map(|v| v.flagged), Some(true));
    assert_eq!(grade(&mesh, &checks, &BTreeMap::new()).len(), 0);
}

#[test]
fn the_synthetic_corpus_validates_the_generic_checks() {
    let tables = validate(&common::generic(), &checks(&["surface"]));
    report("synthetic-surface", &tables);
    // The outline check earns trust for what it claims: the outline.
    assert!(
        trusted(&tables, "silhouette_front"),
        "{}",
        markdown(&tables)
    );
    assert!(
        tables.iter().all(|t| !t.cases.is_empty()),
        "{}",
        markdown(&tables)
    );
}

#[test]
fn the_grade_command_runs_a_pack_on_named_regions_and_says_how_far_to_trust_it() {
    use genos_json::{parse, Value};
    let mut docs = genos_meshkernel::document::Documents::new();
    docs.open("g", common::stroked_ball()).ok();
    let mut run = |text: &str| {
        docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
            .map_err(|e| format!("{e:?}"))
            .map(|v| v.get("reply").cloned().unwrap_or(v))
    };
    let packs = run(r#"{"command":"grade_packs"}"#).unwrap_or(Value::Null);
    assert!(packs
        .get("packs")
        .and_then(Value::as_array)
        .is_some_and(|p| p.len() >= 2));
    let reply = run(
        r#"{"command":"grade","pack":"surface","only":["relief_organic","silhouette_front"],
            "checks":[{"name":"front_patch","evaluator":"surface_quality","region":"front",
                       "detects":["stroke_marks"],"params":{"profile":"organic"}}],
            "regions":{"front":{"center":[0,0,1],"radius":0.5}}}"#,
    )
    .unwrap_or(Value::Null);
    let rows = reply
        .get("results")
        .and_then(Value::as_array)
        .unwrap_or(&[]);
    assert_eq!(rows.len(), 2, "{reply:?}");
    let flagged = |name: &str| {
        rows.iter()
            .find(|r| r.get("check").and_then(Value::as_str) == Some(name))
            .and_then(|r| r.get("flagged"))
            .and_then(Value::as_bool)
    };
    assert_eq!(flagged("relief_organic"), Some(true));
    let sil = rows
        .iter()
        .find(|r| r.get("check").and_then(Value::as_str) == Some("silhouette_front"));
    assert!(
        sil.and_then(|r| r.get("not_applicable")).is_some(),
        "{reply:?}"
    );
    assert!(run(r#"{"command":"grade"}"#).is_err());
}

#[test]
fn the_saved_sessions_and_the_synthetic_corpus_together() {
    let saved = saved();
    if saved.is_empty() {
        eprintln!("no saved sessions here; synthetic only");
        return;
    }
    let mut all = common::generic();
    all.extend(saved);
    all.extend(common::structural());
    let scans: Vec<Entry> = all
        .iter()
        .filter(|e| e.id.starts_with("scan-"))
        .cloned()
        .collect();
    all.extend(landmark_entries(&scans));
    let tables = validate(&all, &checks(&["legacy", "surface", "head"]));
    report("corpus-legacy-surface", &tables);
    // The scores the agent leaned on were read as quality; on the faces they
    // pass heads labelled bad, which is why they are not trusted.
    for legacy in [
        "silhouette_front_as_quality",
        "detail_front_as_quality",
        "surface_organic_as_quality",
    ] {
        assert!(!trusted(&tables, legacy), "{legacy}\n{}", markdown(&tables));
    }
}

#[test]
fn a_gltf_import_welds_the_seams_back_into_one_surface() {
    let root = saved_root();
    let path = std::path::Path::new(&root).join("scans/LeePerrySmith.glb");
    if !path.exists() {
        eprintln!("no scan here; skipped");
        return;
    }
    let mesh = genos_meshkernel::import::gltf(&path, 0.0);
    assert!(mesh.is_ok(), "{mesh:?}");
    let mesh = mesh.unwrap_or_default();
    let found = genos_meshcheck::topology::check(&mesh.model);
    // Welded: the only open edges are the cut at the shoulders, and the
    // surface is one part.
    assert_eq!(mesh.parts.len(), 1);
    assert!(
        found.boundary_edges < mesh.model.faces.len() / 20,
        "{}",
        found.boundary_edges
    );
}

#[test]
fn the_structural_checks_on_synthetic_controls_and_faults() {
    let tables = validate(&common::structural(), &checks(&["head"]));
    report("synthetic-structure", &tables);
    for name in ["lid_coverage", "lips_attached", "eye_loops"] {
        assert!(trusted(&tables, name), "{name}\n{}", markdown(&tables));
    }
}

/// Landmark truth on a scan: each named region's height, as a share of the
/// front figure's height from its lowest point.
fn truth_rows(entry: &Entry) -> Vec<(&'static str, f64)> {
    let ys: Vec<f64> = entry.mesh.model.vertices.values().map(|p| p[1]).collect();
    let (lo, hi) = ys
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), y| (a.min(*y), b.max(*y)));
    let y_of = |name: &str, forward: bool| {
        let ids = entry.regions.get(name)?.vertices(&entry.mesh).ok()?;
        let pts: Vec<[f64; 3]> = ids
            .iter()
            .filter_map(|v| entry.mesh.model.vertices.get(v).copied())
            .collect();
        if forward {
            pts.iter()
                .copied()
                .reduce(|a, b| if b[2] > a[2] { b } else { a })
                .map(|p| p[1])
        } else {
            Some(
                pts.iter().map(|p| p[1]).sum::<f64>()
                    / f64::from(u32::try_from(pts.len().max(1)).unwrap_or(1)),
            )
        }
    };
    let v = |y: f64| (y - lo) / (hi - lo);
    let mut out = Vec::new();
    if let (Some(l), Some(r)) = (y_of("eye_l", false), y_of("eye_r", false)) {
        out.push(("eyes", v(f64::midpoint(l, r))));
    }
    for (name, region, fwd) in [
        ("nose", "nose_base", false),
        ("mouth", "mouth", false),
        ("chin", "chin", true),
    ] {
        if let Some(y) = y_of(region, fwd) {
            out.push((name, v(y)));
        }
    }
    out
}

/// Scans scored against their own front render (landmarks must agree) and
/// with the eye region raised 6% of the figure (they must not).
fn landmark_entries(scans: &[Entry]) -> Vec<Entry> {
    use genos_meshkernel::reference::View;
    let mut out = Vec::new();
    for scan in scans {
        let mut own = scan.clone();
        let reference = common::self_reference(&own.mesh, View::Front);
        own.mesh
            .references
            .insert("front".into(), reference.clone());
        own.id = format!("{}-own-front", scan.id);
        own.labels = vec![genos_meshkernel::grade::corpus::Label {
            region: "whole".into(),
            clean: ["landmark_misplaced".to_owned()].into(),
            ..Default::default()
        }];
        let mut raised = own.clone();
        raised.id = format!("{}-eyes-raised", scan.id);
        raised.labels[0].clean.clear();
        raised.labels[0].faults.insert("landmark_misplaced".into());
        let ys: Vec<f64> = raised.mesh.model.vertices.values().map(|p| p[1]).collect();
        let height =
            ys.iter().fold(f64::MIN, |a, b| a.max(*b)) - ys.iter().fold(f64::MAX, |a, b| a.min(*b));
        for eye in ["eye_l", "eye_r"] {
            let Some((c, r)) = raised.regions.get(eye).and_then(|g| g.ball) else {
                continue;
            };
            let reach = r * 2.5;
            let moves: Vec<(u64, f64)> = raised
                .mesh
                .model
                .vertices
                .iter()
                .filter_map(|(id, p)| {
                    let d = ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2))
                        .sqrt();
                    (d < reach).then(|| (*id, (1.0 - d / reach).powi(2)))
                })
                .collect();
            for (id, w) in moves {
                let _ = raised
                    .mesh
                    .translate_vertices(&[id], [0.0, 0.06 * height * w, 0.0]);
            }
        }
        out.push(own);
        out.push(raised);
    }
    out
}

#[test]
fn the_landmark_detector_against_known_rows_on_the_scans() {
    let scans: Vec<Entry> = saved()
        .into_iter()
        .filter(|e| e.id.starts_with("scan-"))
        .collect();
    if scans.is_empty() {
        eprintln!("no scans here; skipped");
        return;
    }
    let mut md = String::from("| scan | landmark | truth (v) | found (v) | error (figure heights) | strength |\n|---|---|---|---|---|---|\n");
    let entries = landmark_entries(&scans);
    for own in entries.iter().filter(|e| e.id.ends_with("-own-front")) {
        let found = own.mesh.reference_detail(
            "front",
            None,
            &genos_meshkernel::reference::Window::default(),
        );
        let Ok(found) = found else { continue };
        for (name, truth) in truth_rows(own) {
            let hit = found.landmarks.iter().find(|l| l.name == name);
            let (v, s) = hit.map_or((None, 0.0), |l| (l.reference, l.reference_strength));
            let _ = writeln!(
                md,
                "| {} | {name} | {truth:.3} | {} | {} | {s:.3} |",
                own.id.trim_end_matches("-own-front"),
                v.map_or("not found".into(), |v| format!("{v:.3}")),
                v.map_or("-".into(), |v| format!("{:+.3}", v - truth)),
            );
        }
    }
    let tables = validate(&entries, &checks(&["head"]));
    let table = tables
        .iter()
        .filter(|t| t.check == "landmark_rows")
        .cloned()
        .collect::<Vec<_>>();
    md.push('\n');
    md.push_str(&markdown(&table));
    eprintln!("{md}");
    write_report("landmark-detector", &md);
}
