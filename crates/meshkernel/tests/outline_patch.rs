//! Re-blocking a feature from an outline drawn in a view: rings follow the
//! outline, the patch joins the surface with no cracks, faces point out.

mod common;

use std::collections::BTreeMap;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, Mesh};

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

fn edge_uses(mesh: &Mesh) -> BTreeMap<[u64; 2], usize> {
    let mut uses = BTreeMap::new();
    for c in mesh.model.faces.values() {
        for i in 0..c.len() {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            *uses.entry(if a < b { [a, b] } else { [b, a] }).or_insert(0) += 1;
        }
    }
    uses
}

/// Directed edges used twice mean two faces disagree about which way is out.
fn consistent(mesh: &Mesh) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    mesh.model
        .faces
        .values()
        .all(|c| (0..c.len()).all(|i| seen.insert((c[i], c[(i + 1) % c.len()]))))
}

const LIPS: &str = r#"{"command":"outline_patch","center":[0,0,0],"yaw":0,
  "outline":[[0.16,0],[0.1,0.05],[0.03,0.06],[0,0.05],[-0.03,0.06],[-0.1,0.05],[-0.16,0],[-0.1,-0.06],[0,-0.07],[0.1,-0.06]],
  "parting":[[0.15,0],[0.05,0.005],[0,0],[-0.05,0.005],[-0.15,0]],"parting_depth":0.004,
  "rings":4,"bulge":[0.12,0.18]}"#;

#[test]
fn lips_from_an_outline_close_the_surface_with_rings_and_a_parting_line() {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 48, 32).unwrap_or_default())
        .ok();
    let reply = go(&mut docs, LIPS);
    let Ok(reply) = reply else {
        return assert!(reply.is_ok(), "{reply:?}");
    };
    assert!(
        reply
            .get("added_faces")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            > 40,
        "{reply:?}"
    );
    let quality = go(
        &mut docs,
        r#"{"command":"surface_quality","ball":{"center":[0,0,0.5],"radius":0.25}}"#,
    );
    assert!(quality.is_ok(), "{quality:?}");
    let saved =
        common::unique_temp_dir().join(format!("genos-outline-{}.json", std::process::id()));
    let save = format!(r#"{{"command":"save","path":"{}"}}"#, saved.display());
    assert!(go(&mut docs, &save).is_ok());
    let mesh =
        genos_meshkernel::Mesh::load_text(&std::fs::read_to_string(&saved).unwrap_or_default());
    let Ok(mesh) = mesh else {
        return assert!(mesh.is_ok(), "{mesh:?}");
    };
    let bad: Vec<(Vec<f64>, usize)> = edge_uses(&mesh)
        .into_iter()
        .filter(|(_, n)| *n != 2)
        .map(|(e, n)| {
            (
                [
                    mesh.model
                        .vertices
                        .get(&e[0])
                        .map_or_else(Vec::new, |p| p.to_vec()),
                    mesh.model
                        .vertices
                        .get(&e[1])
                        .map_or_else(Vec::new, |p| p.to_vec()),
                ]
                .concat(),
                n,
            )
        })
        .collect();
    assert!(
        bad.is_empty(),
        "closed: no cracks or holes: {} {:?}",
        bad.len(),
        &bad[..bad.len().min(6)]
    );
    assert!(consistent(&mesh), "every face winds the same way");
    assert!(
        mesh.model
            .faces
            .values()
            .all(|c| c.len() == 3 || c.len() == 4),
        "quads and triangles only"
    );
}

#[test]
fn an_open_outline_leaves_an_opening_ringed_by_loops() {
    let mut mesh = primitives::uv_sphere(0.5, 48, 32).unwrap_or_default();
    let patch = genos_meshkernel::OutlinePatch {
        camera: genos_meshkernel::shade::Camera {
            yaw: 0.0,
            pitch: 0.0,
            center: [0.0; 3],
            extent: 1.0,
        },
        outline: vec![
            [0.12, 0.0],
            [0.06, 0.05],
            [-0.06, 0.05],
            [-0.12, 0.0],
            [-0.06, -0.04],
            [0.06, -0.04],
        ],
        inner: genos_meshkernel::Inner::Open(0.5),
        rings: 3,
        bulge: [0.1, 0.1],
        depth: 0.1,
        taper: true,
    };
    assert!(mesh.outline_patch(&patch).is_ok());
    let open = edge_uses(&mesh).values().filter(|n| **n == 1).count();
    assert!(open >= 6, "an opening is left: {open} border edges");
    assert!(consistent(&mesh));
}

/// Highest point (toward the viewer) of the surface near `[right, up]`.
fn front_at(mesh: &genos_meshkernel::Mesh, at: [f64; 2]) -> f64 {
    mesh.model
        .vertices
        .values()
        .filter(|p| (p[0] - at[0]).abs() < 0.02 && (p[1] - at[1]).abs() < 0.02)
        .map(|p| p[2])
        .fold(f64::MIN, f64::max)
}

#[test]
fn a_groove_without_taper_keeps_its_sides_full_to_its_ends() {
    let groove = |taper: bool| {
        let mut mesh = primitives::uv_sphere(0.5, 48, 32).unwrap_or_default();
        let patch = genos_meshkernel::OutlinePatch {
            camera: genos_meshkernel::shade::Camera {
                yaw: 0.0,
                pitch: 0.0,
                center: [0.0; 3],
                extent: 1.0,
            },
            outline: vec![
                [0.0, 0.12],
                [0.06, 0.12],
                [0.06, -0.12],
                [0.0, -0.12],
                [-0.06, -0.12],
                [-0.06, 0.12],
            ],
            inner: genos_meshkernel::Inner::Parting {
                line: vec![[0.0, 0.12], [0.0, 0.0], [0.0, -0.12]],
                depth: 0.005,
            },
            rings: 3,
            bulge: [0.1, 0.1],
            depth: 0.1,
            taper,
        };
        let laid = mesh.outline_patch(&patch);
        assert!(laid.is_ok(), "{laid:?}");
        mesh
    };
    let (full, tapered) = (groove(false), groove(true));
    // Near the groove's top end, the sides of the untapered groove stand
    // as proud as at its middle; the tapered one's have faded.
    let (end, middle) = (front_at(&full, [0.03, 0.09]), front_at(&full, [0.03, 0.0]));
    let sphere_end = (0.25_f64 - 0.03 * 0.03 - 0.09 * 0.09).sqrt();
    let sphere_middle = (0.25_f64 - 0.03 * 0.03).sqrt();
    assert!(
        end - sphere_end > 0.6 * (middle - sphere_middle),
        "full to the end: {end} {middle}"
    );
    assert!(
        front_at(&tapered, [0.03, 0.09]) < end,
        "the tapered one fades at the end"
    );
}

fn reading(docs: &mut Documents, extra: &str) -> (u64, u64) {
    let text = format!(
        r#"{{"command":"surface_quality","ball":{{"center":[0,0,0.5],"radius":0.25}}{extra}}}"#
    );
    let reply = go(docs, &text).unwrap_or(Value::Null);
    let reply = reply.get("reply").cloned().unwrap_or(reply);
    let get = |k: &str| reply.get(k).and_then(Value::as_u64).unwrap_or(u64::MAX);
    (get("rough"), get("measured"))
}

#[test]
fn an_intended_parting_line_can_be_left_out_of_the_roughness_and_survives_a_save() {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 48, 32).unwrap_or_default())
        .ok();
    assert!(go(&mut docs, LIPS).is_ok());
    let (rough_all, measured_all) = reading(&mut docs, "");
    let (rough_kept, measured_kept) = reading(&mut docs, r#","exclude_intended":true"#);
    assert!(
        measured_kept < measured_all,
        "the line and its neighbours are left out: {measured_kept} < {measured_all}"
    );
    assert!(
        rough_kept < rough_all,
        "the crease no longer counts as rough: {rough_kept} < {rough_all}"
    );
    // Nothing else is excused: a sphere with no feature lines reads the same.
    let mut plain = Documents::new();
    plain
        .open("g", primitives::uv_sphere(0.5, 48, 32).unwrap_or_default())
        .ok();
    assert_eq!(
        reading(&mut plain, ""),
        reading(&mut plain, r#","exclude_intended":true"#)
    );
    // The lines are saved with the document.
    let saved =
        common::unique_temp_dir().join(format!("genos-features-{}.json", std::process::id()));
    assert!(go(
        &mut docs,
        &format!(r#"{{"command":"save","path":"{}"}}"#, saved.display())
    )
    .is_ok());
    let mesh = Mesh::load_text(&std::fs::read_to_string(&saved).unwrap_or_default());
    std::fs::remove_file(&saved).ok();
    let Ok(mesh) = mesh else {
        return assert!(mesh.is_ok(), "{mesh:?}");
    };
    assert!(
        !mesh.live_feature_edges().is_empty(),
        "feature lines come back on load"
    );
}

const EAR: &str = r#"{"command":"outline_patch","center":[0,0,0],"yaw":90,
  "outline":[[0.0,0.2],[0.08,0.16],[0.11,0.05],[0.08,-0.08],[0.0,-0.12],[-0.06,-0.06],[-0.07,0.08],[-0.05,0.17]],
  "rings":4,"bulge":0.3"#;

fn added_sides(docs: &mut Documents, extra: &str) -> (Vec<[f64; 3]>, bool) {
    let start = primitives::uv_sphere(0.5, 48, 32).unwrap_or_default();
    let before: std::collections::BTreeSet<u64> = start.model.vertices.keys().copied().collect();
    docs.open("g", start).ok();
    let reply = go(docs, &format!("{EAR}{extra}}}"));
    assert!(reply.is_ok(), "{reply:?}");
    let saved =
        common::unique_temp_dir().join(format!("genos-opposite-{}.json", std::process::id()));
    assert!(go(
        docs,
        &format!(r#"{{"command":"save","path":"{}"}}"#, saved.display())
    )
    .is_ok());
    let mesh =
        genos_meshkernel::Mesh::load_text(&std::fs::read_to_string(&saved).unwrap_or_default())
            .unwrap_or_default();
    let added = mesh
        .model
        .vertices
        .iter()
        .filter(|(v, _)| !before.contains(v))
        .map(|(_, p)| *p)
        .collect();
    (
        added,
        edge_uses(&mesh).values().all(|n| *n == 2) && consistent(&mesh),
    )
}

/// `opposite` lays the same feature on the other side of the x = 0
/// symmetry plane (an ear on each side of a head); `mirror` alone only
/// completes a half outline within the one view and patches one side.
#[test]
fn opposite_lays_the_mirror_image_across_the_symmetry_plane() {
    let mut docs = Documents::new();
    let (one, closed) = added_sides(&mut docs, "");
    assert!(closed, "one side: closed and outward");
    assert!(
        one.iter().all(|p| p[0] > 0.0),
        "without opposite only the +x side is patched"
    );
    let (both, closed) = added_sides(&mut docs, r#","opposite":true"#);
    assert!(closed, "both sides: closed, faces outward");
    let side = |sign: f64| -> Vec<[f64; 3]> {
        both.iter()
            .filter(|p| p[0] * sign > 0.0)
            .map(|p| [p[0] * sign, p[1], p[2]])
            .collect()
    };
    let (left, right) = (side(-1.0), side(1.0));
    assert!(!left.is_empty(), "the -x side is patched too");
    let mean = |pts: &[[f64; 3]]| -> [f64; 3] {
        let n = f64::from(u32::try_from(pts.len().max(1)).unwrap_or(1));
        [0, 1, 2].map(|k| pts.iter().map(|p| p[k]).sum::<f64>() / n)
    };
    let span = |pts: &[[f64; 3]], k: usize| {
        pts.iter().map(|p| p[k]).fold(f64::MIN, f64::max)
            - pts.iter().map(|p| p[k]).fold(f64::MAX, f64::min)
    };
    let (l, r) = (mean(&left), mean(&right));
    let gap = ((l[0] - r[0]).powi(2) + (l[1] - r[1]).powi(2) + (l[2] - r[2]).powi(2)).sqrt();
    assert!(
        gap < 0.005,
        "the -x patch is the mirror image of the +x one: centres {l:?} vs {r:?}"
    );
    // The extent differs a little: the sphere's quads are cut along their
    // diagonals the same way on both sides, so the mirror image removes a
    // slightly different set of old faces at the patch edge.
    for k in [1, 2] {
        let (a, b) = (span(&left, k), span(&right, k));
        assert!(
            (a - b).abs() < 0.15 * b,
            "about the same extent on axis {k}: {a} vs {b}"
        );
    }
}
