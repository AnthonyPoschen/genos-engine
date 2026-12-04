//! The grading framework: regions, checks, packs, and the validation
//! harness's confusion counts, on the synthetic corpus (which needs no
//! files) and, when the saved head sessions are on this machine, on those.

mod common;

use std::collections::BTreeMap;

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

/// The saved sessions, when present.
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
        ..Region::default()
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
    let on_whole = checks.iter().filter(|c| c.region == "whole").count();
    assert!(on_whole < checks.len(), "hard_surface_clean needs a panel");
    assert_eq!(results.len(), on_whole);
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
    // Opt-in checks (outline_fit) have no labelled cases until a region
    // supplies an outline and a form_off label; that is not evidence.
    assert!(
        tables
            .iter()
            .all(|t| !t.cases.is_empty() || t.total.verdict().starts_with("no positives")),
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
fn the_grade_command_fills_the_reference_record_from_a_drawing() {
    use genos_json::{parse, Value};
    use genos_meshkernel::grade::lines::Style;
    use genos_meshkernel::primitives;
    use genos_meshkernel::reference::{Reference, View};

    let mut docs = genos_meshkernel::document::Documents::new();
    let mut mesh = primitives::uv_sphere(0.5, 48, 36).unwrap_or_default();
    let camera = mesh.frame(&std::collections::BTreeSet::new(), 90.0, 0.0);
    let img = mesh.line_render(&camera, 256, Style::default());
    mesh.references.insert(
        "side".into(),
        Reference {
            view: View::Side,
            path: String::new(),
            source: "generated: line render".into(),
            licence: "test".into(),
            width: img.width,
            height: img.height,
            cells: img.ink.iter().map(|on| u8::from(*on)).collect(),
            luma: img.luma(),
        },
    );
    docs.open("g", mesh).ok();
    let mut run = |text: &str| {
        docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
            .map_err(|e| format!("{e:?}"))
            .map(|v| v.get("reply").cloned().unwrap_or(v))
    };
    let reply = run(r#"{"command":"grade","drawing":{"reference":"side"}}"#).unwrap_or(Value::Null);
    assert!(
        reply
            .get("reference")
            .and_then(|r| r.get("profile.peak.0"))
            .is_some(),
        "{reply:?}"
    );
    assert_eq!(
        reply
            .get("results")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(0),
        "{reply:?}"
    );

    // A path on disk, when the Fairbanks sheet is here, must fill the same
    // record the kernel reader already produced (chin near 1.45).
    let path = format!("{}/refs/proportions-male.jpg", saved_root());
    if std::path::Path::new(&path).is_file() {
        let cmd =
            format!(r#"{{"command":"grade","drawing":{{"png":{path:?},"crop":[0,0,1050,880]}}}}"#);
        let fair = run(&cmd).unwrap_or(Value::Null);
        let chin = fair
            .get("reference")
            .and_then(|r| r.get("profile.peak.1"))
            .and_then(Value::as_f64);
        assert!(chin.is_some_and(|c| (1.38..1.49).contains(&c)), "{fair:?}");
    }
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
    let tables = validate(&all, &checks(&["legacy", "surface", "head"]));
    report("corpus-all", &tables);
    // The scores the agent leaned on were read as quality; on the faces they
    // pass heads labelled bad, which is why they are not trusted.
    for legacy in [
        "silhouette_front_as_quality",
        "detail_front_as_quality",
        "surface_organic_as_quality",
    ] {
        assert!(!trusted(&tables, legacy), "{legacy}\n{}", markdown(&tables));
    }
    // b11 is a labelled mouth_line fault (0.732 vs Fairbanks 0.64); c3 is
    // the control. g5's carved mouth, named lip_upper, is a head control
    // for lips_attached (b11 and c3 remain faults).
    for name in ["mouth_line", "lips_attached"] {
        assert!(trusted(&tables, name), "{name}\n{}", markdown(&tables));
    }
}

#[test]
fn the_structural_checks_on_synthetic_controls_and_faults() {
    let tables = validate(&common::structural(), &checks(&["head"]));
    report("synthetic-structure", &tables);
    for name in ["lid_coverage", "lips_attached", "eye_loops"] {
        assert!(trusted(&tables, name), "{name}\n{}", markdown(&tables));
    }
}

#[test]
fn a_proportion_takes_its_target_from_the_subjects_reference_record() {
    let pack = pack("head").map_or_else(|_| Vec::new(), |p| p.checks);
    let eye = pack.iter().find(|c| c.name == "eye_line");
    assert!(eye.is_some(), "head pack lacks eye_line");
    let Some(eye) = eye else { return };
    let target = |c: &Check| c.params.get("target").and_then(genos_json::Value::as_f64);
    assert_eq!(target(eye), Some(0.5), "the Fairbanks fallback");
    let record = BTreeMap::from([("eye_line".to_owned(), 0.46)]);
    assert_eq!(target(&eye.against(&record)), Some(0.46));
    let other = BTreeMap::from([("wheelbase".to_owned(), 0.6)]);
    assert_eq!(target(&eye.against(&other)), Some(0.5));
}
