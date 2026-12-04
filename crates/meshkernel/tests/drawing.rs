//! Reading reference drawings: the front profile of a side view with guide
//! lines, dimension marks and lettering left out, on the Fairbanks
//! proportion sheet and on line renders of our own heads with guide lines
//! drawn over them; and the landmarks as a reference record that a mesh
//! check reads its targets from.

use std::collections::BTreeSet;

use genos_meshkernel::grade::corpus::{load_manifest, Entry};
use genos_meshkernel::grade::drawing::{clean, front_profile, landmarks, record, Drawing, Read};
use genos_meshkernel::grade::lines::{LineImage, Style};
use genos_meshkernel::grade::mutate::{curves_markdown, dose_response, Mutation, Op};
use genos_meshkernel::grade::profile::{describe, Extremum};
use genos_meshkernel::grade::profile::{extrema, mesh_profile};
use genos_meshkernel::grade::{Check, Region};

#[expect(
    clippy::disallowed_methods,
    reason = "a test reads files outside the repo and writes its report where asked"
)]
mod io {
    pub fn root() -> String {
        std::env::var("GENOS_EVAL_CORPUS").unwrap_or_else(|_| "/workspace/ge-eval".into())
    }
    pub fn read(path: &str) -> Option<Vec<u8>> {
        std::fs::read(path).ok()
    }
    pub fn report(name: &str, text: &str) {
        eprintln!("{name}\n{text}");
        if let Ok(dir) = std::env::var("GENOS_EVAL_OUT") {
            let _ = std::fs::write(std::path::Path::new(&dir).join(name), text);
        }
    }
    pub fn png(name: &str, bytes: &[u8]) {
        if let Ok(dir) = std::env::var("GENOS_EVAL_OUT") {
            let _ = std::fs::write(std::path::Path::new(&dir).join(name), bytes);
        }
    }
}

fn saved(id: &str) -> Option<Entry> {
    load_manifest(
        include_str!("corpus/heads.json"),
        std::path::Path::new(&io::root()),
    )
    .ok()
    .and_then(|(e, _)| e.into_iter().find(|e| e.id == id))
}

fn real(n: usize) -> f64 {
    u32::try_from(n).map_or(f64::MAX, f64::from)
}

fn line_drawing(img: &LineImage) -> Drawing {
    Drawing {
        width: img.width,
        height: img.height,
        luma: img.luma(),
    }
}

/// The traced profile drawn red over the cleaned ink, for looking at.
fn overlay(d: &Drawing, read: &Read) -> Vec<u8> {
    let kept = clean(d, read);
    let profile = front_profile(&kept, d.width, d.height, read);
    let mut rgb: Vec<u8> = d
        .luma
        .iter()
        .zip(&kept)
        .flat_map(|(l, k)| {
            if *k {
                [0, 0, 0]
            } else if *l < read.ink_below {
                [190, 190, 255]
            } else {
                [255, 255, 255]
            }
        })
        .collect();
    for (row, f) in profile.iter().enumerate() {
        let Some(f) = f else { continue };
        let col = (0..d.width)
            .find(|c| {
                let fwd = if read.facing_right {
                    *c
                } else {
                    d.width - 1 - c
                };
                (real(fwd) - f).abs() < 0.5
            })
            .unwrap_or(0);
        let at = (row * d.width + col) * 3;
        rgb[at..at + 3].copy_from_slice(&[255, 0, 0]);
    }
    genos_meshkernel::raster::png(&rgb, d.width, d.height)
}

fn lines(found: &[Extremum]) -> String {
    let rec = record(found);
    let mut out = describe(found);
    out.push_str("\n\nrecord: ");
    out.push_str(
        &rec.iter()
            .map(|(k, v)| format!("{k} {v:.3}"))
            .collect::<Vec<_>>()
            .join(", "),
    );
    out
}

#[test]
fn the_fairbanks_sheet_reads_as_a_profile_without_its_guide_lines() {
    let path = format!("{}/refs/proportions-male.jpg", io::root());
    let Some(bytes) = io::read(&path) else {
        eprintln!("skipped: {path} is not here");
        return;
    };
    let side = Drawing::decode(&bytes, Some([0, 0, 1050, 880]));
    assert!(side.is_ok(), "{side:?}");
    let Ok(side) = side else { return };
    let read = Read::default();
    let found = landmarks(&side, &read);
    io::png("drawing-fairbanks-side.png", &overlay(&side, &read));
    let text = lines(&found);
    io::report("drawing-fairbanks.md", &text);
    let main = found.iter().find(|e| e.peak && (e.at - 1.0).abs() < 1e-9);
    assert!(main.is_some_and(|e| (e.row - 566.0).abs() < 15.0), "{text}");
    // Fairbanks: crown to chin 9 in, crown to the nose tip about 6.2 in, so
    // the chin sits near 1.45 of crown-to-nose. The trace must not have run
    // up a dimension line (which would lower this) or stopped at the brow.
    let chin = record(&found).get("profile.peak.1").copied();
    assert!(chin.is_some_and(|c| (1.38..1.49).contains(&c)), "{text}");
}

/// Draw a proportion sheet's furniture over a drawing: guide lines across
/// the whole width, dimension lines down the free side with end ticks and
/// arrowheads, and blocks of lettering beside them.
fn add_guides(img: &mut LineImage, free_left: bool) {
    let (w, h) = (real(img.width), real(img.height));
    for share in [0.08, 0.3, 0.47, 0.62, 0.78] {
        img.rule((0.0, share * h), (w - 1.0, share * h), 2);
    }
    let cols = if free_left {
        [0.03, 0.08]
    } else {
        [0.92, 0.97]
    };
    for c in cols {
        let x = c * w;
        img.rule((x, 0.05 * h), (x, 0.95 * h), 1);
        for share in [0.12, 0.35, 0.58, 0.83] {
            let y = share * h;
            img.rule((x - 6.0, y), (x + 6.0, y), 1);
            img.rule((x, y), (x - 4.0, y + 7.0), 1);
            img.rule((x, y), (x + 4.0, y + 7.0), 1);
            for k in 0..3 {
                let tx = x + 8.0 + 7.0 * real(k);
                img.rule((tx, y + 12.0), (tx + 4.0, y + 20.0), 1);
                img.rule((tx + 4.0, y + 12.0), (tx, y + 20.0), 1);
            }
        }
    }
}

fn side_render(e: &Entry) -> LineImage {
    e.mesh.line_render(
        &e.mesh.frame(&BTreeSet::new(), 90.0, 0.0),
        512,
        Style::default(),
    )
}

/// Nearest landmark of the same kind in `other`, as a difference in share.
fn worst_gap(ours: &[Extremum], other: &[Extremum]) -> f64 {
    ours.iter()
        .filter(|e| e.at.is_finite())
        .map(|e| {
            other
                .iter()
                .filter(|o| o.peak == e.peak && o.at.is_finite())
                .map(|o| (o.at - e.at).abs())
                .fold(f64::INFINITY, f64::min)
        })
        .fold(0.0, f64::max)
}

const LEFT: Read = Read {
    facing_right: false,
    ink_below: 120,
    line_share: 0.15,
    short_share: 0.03,
    min_share: 0.06,
    straight_share: 0.5,
    jump_share: 0.03,
    smooth: 0.015,
    reach: 0.12,
    min_prominence: 0.006,
};

#[test]
fn guide_lines_over_a_line_render_leave_its_landmarks_where_they_were() {
    let Some(c3) = saved("hd-c3") else {
        eprintln!("skipped: hd-c3 is not here");
        return;
    };
    let bare = side_render(&c3);
    let mut sheet = bare.clone();
    add_guides(&mut sheet, false);
    let plain = landmarks(&line_drawing(&bare), &LEFT);
    let marked = landmarks(&line_drawing(&sheet), &LEFT);
    io::png(
        "drawing-c3-sheet.png",
        &overlay(&line_drawing(&sheet), &LEFT),
    );
    // The same landmarks off the mesh's own midline.
    let ids: BTreeSet<u64> = c3.mesh.model.vertices.keys().copied().collect();
    let mesh = extrema(
        &mesh_profile(&c3.mesh, &ids, [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], 0.0, 512),
        8,
        61,
        0.006 * 512.0,
    );
    let gaps = (
        worst_gap(&plain, &marked),
        worst_gap(&marked, &plain),
        worst_gap(&mesh, &plain),
    );
    let text = format!(
        "bare render: {}\n\nwith guide lines: {}\n\nmesh midline: {}\n\nworst gaps (share): bare to marked {:.3}, marked to bare {:.3}, mesh to drawing {:.3}\n",
        lines(&plain),
        lines(&marked),
        describe(&mesh),
        gaps.0,
        gaps.1,
        gaps.2
    );
    io::report("drawing-c3.md", &text);
    assert!(!plain.is_empty(), "{text}");
    assert!(gaps.0 < 0.03 && gaps.1 < 0.03, "{text}");
}

/// The record read off a drawing sets a mesh check's targets: c3 against
/// its own line render passes, and its nose moved up or down is caught.
#[test]
fn a_mesh_is_held_to_the_landmarks_read_off_its_drawing() {
    let Some(mut c3) = saved("hd-c3") else {
        eprintln!("skipped: hd-c3 is not here");
        return;
    };
    let mut sheet = side_render(&c3);
    add_guides(&mut sheet, false);
    let rec = record(&landmarks(&line_drawing(&sheet), &LEFT));
    let expect: Vec<String> = rec
        .keys()
        .filter(|k| k.as_str() != "profile.peak.0")
        .map(|k| {
            let kind = if k.contains(".peak.") { "peak" } else { "valley" };
            format!(r#"{{"name": "{k}", "kind": "{kind}", "reference_key": "{k}", "target": 1, "tolerance": 0.05}}"#)
        })
        .collect();
    let text = format!(
        r#"{{"name": "side_profile", "evaluator": "profile", "region": "whole",
            "params": {{"rows": 512, "expect": [{}]}}, "detects": ["profile_landmark_moved"]}}"#,
        expect.join(", ")
    );
    let check = genos_json::parse(&text).and_then(|v| Check::from_value(&v));
    assert!(check.is_ok(), "{check:?}");
    let Ok(check) = check else { return };
    let tip = c3
        .mesh
        .model
        .vertices
        .values()
        .filter(|p| p[0].abs() < 0.01)
        .copied()
        .max_by(|a, b| a[2].total_cmp(&b[2]))
        .unwrap_or([0.0; 3]);
    c3.reference = rec.clone();
    c3.labels.clear();
    let c3 = c3.region("nose", Region::ball(tip, 0.03));
    let mut curves = Vec::new();
    for (name, dir) in [
        ("nose_up", [0.0, 1.0, 0.0]),
        ("nose_down", [0.0, -1.0, 0.0]),
    ] {
        let m = Mutation::new(
            name,
            Op::Shift { dir },
            "nose",
            "whole",
            "profile_landmark_moved",
        );
        curves.extend(dose_response(
            &c3,
            &m,
            &[0.01, 0.02, 0.04, 0.08],
            std::slice::from_ref(&check),
        ));
    }
    let said = check
        .against(&rec)
        .run(&c3.mesh, &Region::whole(), &c3.regions);
    let md = format!(
        "record: {rec:?}\n\ncontrol: {said:?}\n\n{}",
        curves_markdown(&curves)
    );
    io::report("drawing-c3-dose.md", &md);
    assert!(said.as_ref().is_ok_and(|v| !v.flagged), "{md}");
    for c in &curves {
        assert!(c.right(), "{md}");
    }
}
