//! Detail capture: a per-region checklist of what the reference shows, on
//! a hard-surface panel and an organic form, each with the details there
//! and with them removed by fault injection.

mod common;

use genos_meshkernel::grade::corpus::Entry;
use genos_meshkernel::grade::harness::{markdown, validate};
use genos_meshkernel::grade::mutate::{curves_markdown, dose_response, mutant, Mutation, Op};
use genos_meshkernel::grade::{Check, Region};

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

/// The panel's checklist, as read off a concept sheet: two seams and six
/// rivets on the face, a chamfered bracket.
fn panel_checks() -> Vec<Check> {
    vec![
        check(
            r#"{"name": "panel_face_details", "evaluator": "details", "region": "face",
                "params": {"items": [
                    {"name": "seams", "cue": "groove", "min": 2, "max": 2, "min_length": 0.4},
                    {"name": "rivets", "cue": "bump", "min": 6, "max": 6},
                    {"name": "trim", "cue": "ridge", "min": 0, "max": 0},
                    {"name": "holes", "cue": "pit", "min": 0, "max": 0}]},
                "detects": ["panel_details_missing", "panel_flaws"]}"#,
        ),
        check(
            r#"{"name": "bracket_bevels", "evaluator": "details", "region": "bracket",
                "params": {"items": [{"name": "chamfered edges", "cue": "bevelled"}]},
                "detects": ["bevel_missing"]}"#,
        ),
    ]
}

fn organic_checks() -> Vec<Check> {
    vec![check(
        r#"{"name": "face_details", "evaluator": "details", "region": "face",
            "params": {"items": [
                {"name": "brow ridge", "cue": "ridge", "min_length": 0.3},
                {"name": "lid crease", "cue": "groove", "min_length": 0.3},
                {"name": "nostrils", "cue": "pit", "min": 2}]},
            "detects": ["face_details_missing"]}"#,
    )]
}

fn panel_entry(id: &str, seams: bool, rivets: bool, bevelled: bool) -> Entry {
    Entry::synthetic(
        id,
        "hard_surface",
        "panel with seams, rivets and a bracket",
        common::panel(seams, rivets, bevelled),
    )
    .region(
        "face",
        Region {
            exclude: vec!["bracket".into()],
            ..Region::default()
        },
    )
    .region("bracket", Region::part("bracket"))
    .region("seams", Region::ball([0.0, 0.0, -0.2], 0.5))
    .region("rivets", Region::ball([0.0, 0.0, 0.3], 0.4))
}

fn ball_entry(id: &str, brow: bool, crease: bool, pits: bool) -> Entry {
    Entry::synthetic(
        id,
        "organic",
        "ball with a brow, a lid crease and nostrils",
        common::detailed_ball(brow, crease, pits),
    )
    .region("face", Region::ball([0.0, 0.0, 1.0], 0.75))
    .region("upper", Region::ball([0.0, 0.3, 0.95], 0.45))
    .region("lower", Region::ball([0.0, -0.35, 0.94], 0.25))
}

/// Each checklist claims its own kind, so it is only ever asked about the
/// region it was written for.
fn label(e: Entry, region: &str, kind: &str, bad: bool) -> Entry {
    if bad {
        e.label(region, &[kind], &[])
    } else if kind == PANEL {
        e.label(region, &[], &[kind, PANEL_FLAWS])
    } else {
        e.label(region, &[], &[kind])
    }
}

const PANEL: &str = "panel_details_missing";
const BEVEL: &str = "bevel_missing";
const FACE: &str = "face_details_missing";

#[test]
fn the_detail_checklist_on_built_controls_and_faults() {
    let entries = vec![
        label(
            label(
                panel_entry("panel-good", true, true, true),
                "face",
                PANEL,
                false,
            ),
            "bracket",
            BEVEL,
            false,
        ),
        label(
            panel_entry("panel-no-seams", false, true, true),
            "face",
            PANEL,
            true,
        ),
        label(
            panel_entry("panel-no-rivets", true, false, true),
            "face",
            PANEL,
            true,
        ),
        label(
            panel_entry("panel-sharp-bracket", true, true, false),
            "bracket",
            BEVEL,
            true,
        ),
        label(
            ball_entry("ball-detailed", true, true, true),
            "face",
            FACE,
            false,
        ),
        label(
            ball_entry("ball-no-brow", false, true, true),
            "face",
            FACE,
            true,
        ),
        label(
            ball_entry("ball-no-crease", true, false, true),
            "face",
            FACE,
            true,
        ),
        label(
            ball_entry("ball-no-nostrils", true, true, false),
            "face",
            FACE,
            true,
        ),
        label(
            ball_entry("ball-plain", false, false, false),
            "face",
            FACE,
            true,
        ),
    ];
    let mut checks = panel_checks();
    checks.extend(organic_checks());
    let tables = validate(&entries, &checks);
    let md = markdown(&tables);
    write_report("details-built", &md);
    for t in &tables {
        assert!(t.trusted(), "{}\n{md}", t.check);
    }
}

#[test]
fn erasing_details_on_a_good_mesh_is_caught_from_some_dose() {
    let doses = [0.25, 0.5, 0.75, 1.0];
    let erase = |region: &str| Op::Erase {
        scale: if region == "lower" { 0.1 } else { 0.05 },
    };
    let panel = label(
        panel_entry("panel-good", true, true, true),
        "face",
        PANEL,
        false,
    );
    let ball = ball_entry("ball-detailed", true, true, true);
    let mut curves = Vec::new();
    let mut variants = Vec::new();
    for (base, checks, regions, kind) in [
        (&panel, panel_checks(), ["seams", "rivets"], PANEL),
        (&ball, organic_checks(), ["upper", "lower"], FACE),
    ] {
        for region in regions {
            let m = Mutation::new(
                &format!("{region}_erased"),
                erase(region),
                region,
                "face",
                kind,
            );
            curves.extend(dose_response(base, &m, &doses, &checks));
            for d in [0.0, 1.0] {
                if let Ok(v) = mutant(base, &m, d) {
                    variants.push(v);
                }
            }
        }
        let grain = Mutation::harmless(
            "grain",
            Op::Noise { wavelength: 0.01 },
            "face",
            "face",
            &[kind],
        );
        curves.extend(dose_response(base, &grain, &[0.0002, 0.0005], &checks));
    }
    let mut checks = panel_checks();
    checks.extend(organic_checks());
    let mut md = curves_markdown(&curves);
    md.push_str("\n### Confusion over the controls and the fully erased variants\n\n");
    md.push_str(&markdown(&validate(&variants, &checks)));
    write_report("details-dose", &md);
    for c in &curves {
        assert!(c.right(), "{}\n{md}", c.mutation);
    }
}

/// The shipped `hard_surface_clean` check, pointed at a region.
fn clean_check(region: &str) -> Vec<Check> {
    let pack = genos_meshkernel::grade::pack("surface");
    let mut out: Vec<Check> = pack
        .map_or_else(|_| Vec::new(), |p| p.checks)
        .into_iter()
        .filter(|c| c.name == "hard_surface_clean")
        .collect();
    assert_eq!(out.len(), 1, "surface pack lacks hard_surface_clean");
    for c in &mut out {
        region.clone_into(&mut c.region);
    }
    out
}

const FLAWS: &str = "hard_surface_flaws";
const PANEL_FLAWS: &str = "panel_flaws";

/// Hard-surface relief faults (a dent, stroke bands, a lump) on a plain
/// plate and on the detailed panel, by dose, with fine grain as the
/// harmless control. The plain plate is judged by `hard_surface_clean`
/// (nothing allowed), the panel by its own checklist's max counts.
#[test]
fn hard_surface_flaws_are_caught_from_some_dose() {
    let doses = [0.0005, 0.001, 0.002, 0.004, 0.008];
    let plate = panel_entry("plate", false, false, true)
        .region("spot", Region::ball([0.1, 0.0, 0.1], 0.06))
        .region("lump", Region::ball([-0.2, 0.0, 0.0], 0.04));
    let panel = label(
        panel_entry("panel-good", true, true, true),
        "face",
        PANEL,
        false,
    )
    .region("spot", Region::ball([0.1, 0.0, 0.1], 0.06))
    .region("lump", Region::ball([-0.2, 0.0, 0.1], 0.04));
    let bands = Op::Bands {
        axis: [1.0, 0.0, 0.0],
        wavelength: 0.05,
    };
    let mut curves = Vec::new();
    let mut variants = Vec::new();
    for (base, checks, kind) in [
        (&plate, clean_check("face"), FLAWS),
        (&panel, panel_checks(), PANEL_FLAWS),
    ] {
        let lump = Mutation::new(
            "lump",
            Op::Shift {
                dir: [0.0, 1.0, 0.0],
            },
            "lump",
            "face",
            kind,
        );
        for m in [
            Mutation::new("dent", Op::Dent, "spot", "face", kind),
            Mutation::new("bands", bands.clone(), "face", "face", kind),
        ] {
            curves.extend(dose_response(base, &m, &doses, &checks));
            for d in [0.0, 0.008] {
                if let Ok(v) = mutant(base, &m, d) {
                    variants.push(v);
                }
            }
        }
        curves.extend(dose_response(base, &lump, &doses, &checks));
        let grain = Mutation::harmless(
            "grain",
            Op::Noise { wavelength: 0.01 },
            "face",
            "face",
            &[kind],
        );
        curves.extend(dose_response(base, &grain, &[0.0002, 0.0005], &checks));
    }
    let mut checks = clean_check("face");
    checks.extend(panel_checks());
    let mut md = curves_markdown(&curves);
    md.push_str("\n### Confusion over the controls and the 0.008 variants\n\n");
    md.push_str(&markdown(&validate(&variants, &checks)));
    write_report("details-hard-surface", &md);
    for c in &curves {
        assert!(c.right(), "{} {}\n{md}", c.check, c.mutation);
    }
}
