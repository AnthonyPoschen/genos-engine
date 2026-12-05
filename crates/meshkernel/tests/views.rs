//! Inspection views: curvature and matcap shading, the reference overlay
//! and the compare evaluator against a region's photo.

mod common;

use std::collections::BTreeMap;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::regions::{Region, StoredOutline};
use genos_meshkernel::views::Shading;
use genos_meshkernel::{primitives, raster, Mesh};

fn sphere(r: f64) -> Mesh {
    primitives::uv_sphere(r, 64, 48).unwrap_or_default()
}

/// A 200 px photo of a white disc of radius 50 px at its centre.
fn disc_photo(name: &str) -> String {
    let mut rgb = vec![0_u8; 200 * 200 * 3];
    for row in 0..200_u32 {
        for col in 0..200_u32 {
            let (x, y) = (f64::from(col) + 0.5 - 100.0, f64::from(row) + 0.5 - 100.0);
            if x.hypot(y) <= 50.0 {
                let i = usize::try_from((row * 200 + col) * 3).unwrap_or(0);
                rgb[i..i + 3].copy_from_slice(&[255, 255, 255]);
            }
        }
    }
    let path = common::unique_temp_dir().join(format!("{name}.png"));
    std::fs::write(&path, raster::png(&rgb, 200, 200)).ok();
    path.display().to_string()
}

/// A front region over the disc photo: 200 px span 2 view units, so the
/// disc is a radius 0.5 circle; its outline stored, a landmark at its top.
fn region(photo: &str) -> Region {
    let outline: Vec<[f64; 2]> = (0..64)
        .map(|k| {
            let t = f64::from(k) / 64.0 * std::f64::consts::TAU;
            [100.0 + 50.0 * t.cos(), 100.0 + 50.0 * t.sin()]
        })
        .collect();
    Region {
        center: [0.0; 3],
        radius: 1.0,
        yaw: 0.0,
        pitch: 0.0,
        reference: Some(photo.to_owned()),
        crop: [0.0, 0.0, 1.0, 1.0],
        details: Vec::new(),
        landmarks: BTreeMap::from([("top".to_owned(), [100.0, 50.0])]),
        outline: Some(StoredOutline { points: outline, extract: Value::Null, ignore: Vec::new() }),
        marks: BTreeMap::new(),
    }
}

#[test]
fn a_sphere_has_mean_curvature_one_over_its_radius() {
    let mesh = sphere(0.5);
    let mut h: Vec<f64> = mesh.mean_curvature().values().copied().collect();
    h.sort_by(f64::total_cmp);
    let median = h[h.len() / 2];
    assert!((median - 2.0).abs() < 0.1, "median {median}");
    assert!(h.iter().all(|x| *x > 0.0), "convex everywhere");
}

#[test]
fn curvature_shading_is_warm_on_convex_and_blue_in_a_dent() {
    let mut mesh = sphere(0.5);
    // Push a dent into the front.
    let ids: Vec<u64> = mesh.model.vertices.iter().filter(|(_, p)| p[2] > 0.45).map(|(v, _)| *v).collect();
    for v in ids {
        if let Some(p) = mesh.model.vertices.get_mut(&v) {
            p[2] = 0.9 - p[2];
        }
    }
    let camera = genos_meshkernel::shade::Camera { yaw: 0.0, pitch: 0.0, center: [0.0; 3], extent: 0.6 };
    let out = mesh.render_shaded(&camera, 128, Shading::Curvature { range: Some(3.0) });
    let px = |col: usize, row: usize| {
        let i = (row * 128 + col) * 3;
        [out.rgb[i], out.rgb[i + 1], out.rgb[i + 2]]
    };
    let centre = px(64, 64);
    assert!(centre[2] > centre[0], "the dent is blue: {centre:?}");
    let side = px(64, 20);
    assert!(side[0] > side[2], "the convex side is warm: {side:?}");
    assert_eq!(out.range, Some(3.0));
    let matcap = mesh.render_shaded(&camera, 128, Shading::Matcap);
    let i = (40 * 128 + 50) * 3;
    assert!(matcap.rgb[i] > matcap.rgb[i + 2], "matcap clay is warm");
}

#[test]
fn render_view_takes_a_shading() {
    let mut docs = Documents::new();
    docs.open("s", sphere(0.5)).ok();
    let png = common::unique_temp_dir().join("c.png");
    let cmd = format!(r#"{{"command":"render_view","shading":"curvature","size":96,"png":"{}"}}"#, png.display());
    let reply = docs.execute("s", "agent", &parse(&cmd).unwrap_or(Value::Null), None).unwrap_or(Value::Null);
    let range = reply.get("reply").unwrap_or(&reply).get("curvature_range").and_then(Value::as_f64).unwrap_or(0.0);
    assert!((range - 2.0).abs() < 0.2, "auto range near 1/r: {range} {reply:?}");
    let bad = r#"{"command":"render_view","shading":"wax","png":"/tmp/x.png"}"#;
    assert!(docs.execute("s", "agent", &parse(bad).unwrap_or(Value::Null), None).is_err());
}

#[test]
fn compare_scores_overlap_and_landmarks() {
    let photo = disc_photo("disc");
    let r = region(&photo);
    let mesh = sphere(0.5);
    let marks = vec![("top".to_owned(), [0.0, 0.5, 0.0]), ("chin".to_owned(), [0.0, -0.5, 0.0])];
    let c = mesh.reference_compare(&r, 256, &marks);
    assert!(c.is_ok(), "{c:?}");
    let Ok(c) = c else { return };
    assert!(c.iou > 0.95, "iou {}", c.iou);
    assert_eq!(c.landmarks.len(), 1);
    let o = c.landmarks[0].offset();
    assert!(o[0].abs() < 0.02 && o[1].abs() < 0.02, "{o:?}");
    assert_eq!(c.unmatched, vec!["chin".to_owned()]);
    let mut moved = mesh.clone();
    for p in moved.model.vertices.values_mut() {
        p[0] += 0.2;
    }
    let Ok(shifted) = moved.reference_compare(&r, 256, &[]) else { return };
    assert!(shifted.iou < 0.8, "a shifted sphere overlaps less: {}", shifted.iou);
    assert!((shifted.mesh_only - shifted.photo_only).abs() < 0.03, "same size, so the misses match");
    let mut no_outline = r.clone();
    no_outline.outline = None;
    assert!(mesh.reference_compare(&no_outline, 128, &[]).is_err());
}

#[test]
fn overlay_blends_the_photo_over_the_render() {
    let photo = disc_photo("disc-overlay");
    let r = region(&photo);
    let mesh = sphere(0.3);
    let half = mesh
        .overlay_rgb(&r, 128, Shading::Studio, genos_meshkernel::views::Overlay::Blend(0.5), &[])
        .unwrap_or_default();
    let none = mesh
        .overlay_rgb(&r, 128, Shading::Studio, genos_meshkernel::views::Overlay::Blend(0.0), &[])
        .unwrap_or_default();
    // A pixel on the disc but off the smaller sphere: background brightened by the photo.
    let i = (64 * 128 + 64 + 26) * 3;
    assert!(half[i] > none[i] + 80, "{} vs {}", half[i], none[i]);
    let mut bare = r.clone();
    bare.outline = None;
    let edges = mesh
        .overlay_rgb(&bare, 128, Shading::Studio, genos_meshkernel::views::Overlay::Edges { keep: 0.9 }, &[])
        .unwrap_or_default();
    let orange = edges.chunks(3).filter(|c| c == &[255, 140, 0]).count();
    let cyan = edges.chunks(3).filter(|c| c == &[0, 230, 255]).count();
    assert!(orange > 50 && cyan > 50, "photo edges {orange}, mesh silhouette {cyan}");
}

/// Marks placed from the photo's landmarks sit on them, move with the
/// surface (so compare reports the drift), and survive a voxel remesh.
#[test]
fn landmark_marks_follow_the_surface_and_a_remesh() {
    let photo = disc_photo("disc-marks");
    let mut mesh = sphere(0.5);
    mesh.regions.insert("f".into(), region(&photo));
    let placed = mesh.landmark_marks("f", None, true);
    assert!(placed.as_ref().is_ok_and(|c| c.placed.len() == 1 && c.missed.is_empty() && c.snapped.is_empty()), "{placed:?}");
    let Ok(c) = mesh.reference_compare(&mesh.regions["f"], 256, &[]) else { return };
    let gap = c.landmarks[0].offset();
    assert!(gap[0].hypot(gap[1]) < 0.05, "placed on the landmark: {gap:?}");
    for p in mesh.model.vertices.values_mut() {
        p[1] += 0.1;
    }
    let Ok(c) = mesh.reference_compare(&mesh.regions["f"], 256, &[]) else { return };
    let gap = c.landmarks[0].offset();
    assert!((gap[1] - 0.1).abs() < 0.01 && gap[0].abs() < 0.01, "the mark moved with the surface: {gap:?}");
    let ask = genos_meshkernel::voxel_remesh::VoxelAsk { edge: 0.05, faces: std::collections::BTreeSet::new(), cap: true, relax: 3, part: None, union: false };
    assert!(mesh.voxel_remesh(&ask).is_ok());
    let v = mesh.regions["f"].marks["top"];
    let p = mesh.model.vertices.get(&v).copied().unwrap_or([0.0; 3]);
    assert!((p[1] - 0.6).abs() < 0.04, "the mark stays at the top: {p:?}");
}

/// A landmark just past the silhouette (its ray grazes by) snaps to the
/// outline vertex nearest it; one far off the mesh is reported missed.
#[test]
fn an_outline_landmark_snaps_to_the_silhouette() {
    let photo = disc_photo("disc-snap");
    let mut near = sphere(0.492);
    near.regions.insert("f".into(), region(&photo));
    let cast = near.landmark_marks("f", None, true);
    assert!(cast.as_ref().is_ok_and(|c| c.placed.len() == 1 && c.snapped.len() == 1), "{cast:?}");
    let mut far = sphere(0.3);
    far.regions.insert("f".into(), region(&photo));
    let cast = far.landmark_marks("f", None, true);
    assert!(cast.as_ref().is_ok_and(|c| c.placed.is_empty() && c.missed.len() == 1), "{cast:?}");
}

fn run(docs: &mut Documents, cmd: &str) -> Result<Value, String> {
    docs.execute("s", "agent", &parse(cmd).unwrap_or(Value::Null), None).map(|r| r.get("reply").cloned().unwrap_or(r))
}

/// Landmarks placed by name on the photo are stored on the region and each
/// reports where its ray meets the mesh.
#[test]
fn added_landmarks_are_stored_and_report_their_targets() {
    let photo = disc_photo("disc-add");
    let mut mesh = sphere(0.5);
    mesh.regions.insert("f".into(), region(&photo));
    let mut docs = Documents::new();
    docs.open("s", mesh).ok();
    let reply = run(&mut docs, r#"{"command":"add_landmarks","region":"f","landmarks":{"centre":[100,100],"right":[140,100],"off":[5,5]}}"#);
    assert!(reply.is_ok(), "{reply:?}");
    let Ok(reply) = reply else { return };
    assert_eq!(reply.get("count").and_then(Value::as_f64), Some(4.0), "{reply:?}");
    let added = reply.get("added").unwrap_or(&Value::Null);
    let at = |n: &str, k: usize| added.get(n).and_then(|a| a.get("target")).and_then(Value::as_array).and_then(|a| a.get(k)).and_then(Value::as_f64);
    assert!(at("centre", 2).is_some_and(|z| (z - 0.5).abs() < 0.01), "{added:?}");
    assert!(at("right", 0).is_some_and(|x| (x - 0.4).abs() < 0.02), "{added:?}");
    assert_eq!(added.get("off").and_then(|a| a.get("target")), Some(&Value::Null));
    let reply = run(&mut docs, r#"{"command":"add_landmarks","region":"f","landmarks":{"a":[100,100]},"replace":true}"#);
    assert!(reply.is_ok_and(|r| r.get("count").and_then(Value::as_f64) == Some(1.0)));
}

/// A scoped warp moves the mesh only inside its shape: a sphere smaller
/// than the photo's disc grows at the top and stays put at the bottom.
#[test]
fn a_scoped_conform_warp_leaves_the_mesh_outside_alone() {
    let photo = disc_photo("disc-scope");
    let mut mesh = sphere(0.4);
    mesh.regions.insert("f".into(), region(&photo));
    let before = mesh.model.vertices.clone();
    let mut docs = Documents::new();
    docs.open("s", mesh).ok();
    let reply = run(&mut docs, r#"{"command":"conform_warp","all":true,"views":[{"region":"f"}],"tolerance":0.001,"ripple_tolerance":10,"scope":{"sphere":[0,0.4,0,0.15],"falloff":0.1}}"#);
    assert!(reply.is_ok(), "{reply:?}");
    let Ok(mesh) = docs.value("s") else { return };
    let (mut top, mut bottom) = (0.0_f64, 0.0_f64);
    for (v, p) in &mesh.model.vertices {
        let b = before[v];
        let moved = ((p[0] - b[0]).powi(2) + (p[1] - b[1]).powi(2) + (p[2] - b[2]).powi(2)).sqrt();
        if b[1] > 0.38 { top = top.max(moved); }
        if b[1] < 0.0 { bottom = bottom.max(moved); }
    }
    assert!(top > 0.03, "the top grows toward the disc: {top}");
    assert!(bottom < 1e-12, "outside the scope nothing moves: {bottom}");
}

/// A sphere matching the photo's disc scores closer edges than a small one.
#[test]
fn feature_compare_scores_a_matching_form_closer() {
    let photo = disc_photo("disc-feature");
    let features = [genos_meshkernel::feature_compare::Feature { name: "top".into(), region: "f".into(), bbox: [40.0, 30.0, 160.0, 110.0] }];
    let score = |r: f64| {
        let mut mesh = sphere(r);
        mesh.regions.insert("f".into(), region(&photo));
        mesh.landmark_marks("f", None, true).ok();
        mesh.feature_compare(&features, 256).map(|s| (s[0].edge_gap, s[0].sheet.0, s[0].landmarks.len()))
    };
    let (good, bad) = (score(0.5), score(0.3));
    assert!(good.is_ok() && bad.is_ok(), "{good:?} {bad:?}");
    let (Ok(good), Ok(bad)) = (good, bad) else { return };
    assert!(good.0 < 0.02 && bad.0 > 2.0 * good.0, "matching {good:?} vs small {bad:?}");
    assert!(good.1 > 100 && good.2 == 1, "{good:?}");
}

/// A white disc photo with a dark bar across it at row `bar`.
fn barred_photo(name: &str, bar: u32) -> String {
    let mut rgb = vec![0_u8; 200 * 200 * 3];
    for row in 0..200_u32 {
        for col in 0..200_u32 {
            let (x, y) = (f64::from(col) + 0.5 - 100.0, f64::from(row) + 0.5 - 100.0);
            if x.hypot(y) <= 50.0 {
                let v = if row.abs_diff(bar) <= 1 && x.abs() < 25.0 { 40 } else { 230 };
                let i = usize::try_from((row * 200 + col) * 3).unwrap_or(0);
                rgb[i..i + 3].copy_from_slice(&[v, v, v]);
            }
        }
    }
    let path = common::unique_temp_dir().join(format!("{name}.png"));
    std::fs::write(&path, raster::png(&rgb, 200, 200)).ok();
    path.display().to_string()
}

/// The recess term sees a groove: one where the photo's dark bar is scores
/// better than one 0.15 lower, and both better than none.
#[test]
fn feature_compare_recess_follows_a_groove() {
    let photo = barred_photo("disc-bar", 100);
    let features = [genos_meshkernel::feature_compare::Feature { name: "bar".into(), region: "f".into(), bbox: [55.0, 70.0, 145.0, 135.0] }];
    let score = |at: Option<f64>| {
        let mut mesh = primitives::uv_sphere(0.5, 160, 120).unwrap_or_default();
        if let Some(y0) = at {
            for p in mesh.model.vertices.values_mut() {
                if (p[1] - y0).abs() < 0.008 && p[0].abs() < 0.25 && p[2] > 0.0 {
                    for c in p.iter_mut() {
                        *c *= 0.95;
                    }
                }
            }
        }
        mesh.regions.insert("f".into(), region(&photo));
        mesh.feature_compare(&features, 512).map(|s| s[0].recess.score())
    };
    let (right, low, none) = (score(Some(0.0)), score(Some(-0.15)), score(None));
    assert!(right.is_ok() && low.is_ok() && none.is_ok(), "{right:?} {low:?} {none:?}");
    let (Ok(right), Ok(low), Ok(none)) = (right, low, none) else { return };
    assert!(right * 2.0 < low && right * 2.0 < none, "groove at the bar {right}, low {low}, none {none}");
}

#[test]
fn a_key_light_and_a_wireframe_draw_over_a_render() {
    let mesh = sphere(0.5);
    let camera = genos_meshkernel::shade::Camera { yaw: 0.0, pitch: 0.0, center: [0.0; 3], extent: 0.6 };
    let rendered = mesh.render_shaded(&camera, 96, Shading::Studio);
    let mean = |rgb: &[u8]| rgb.iter().map(|b| f64::from(*b)).sum::<f64>() / f64::from(u32::try_from(rgb.len()).unwrap_or(1));
    let lit = Mesh::key_lit(&rendered.shaded, &camera, [0.0, 0.0, 1.0]);
    let behind = Mesh::key_lit(&rendered.shaded, &camera, [0.0, 0.0, -1.0]);
    assert!(mean(&lit) > mean(&behind) + 40.0, "a light toward the camera lights the front: {} vs {}", mean(&lit), mean(&behind));
    let mut wired = lit.clone();
    mesh.draw_wire(&camera, 96, &rendered.shaded, &mut wired);
    let dark = |rgb: &[u8]| rgb.chunks(3).filter(|p| p == &[20, 20, 24]).count();
    assert_eq!(dark(&lit), 0);
    assert!(dark(&wired) > 500, "edges drawn: {}", dark(&wired));
    // The far half's edges stay hidden: a camera from behind draws the same amount.
    let back = genos_meshkernel::shade::Camera { yaw: 180.0, ..camera };
    let from_back = mesh.render_shaded(&back, 96, Shading::Studio);
    let mut wired_back = Mesh::key_lit(&from_back.shaded, &back, [0.0, 0.0, -1.0]);
    mesh.draw_wire(&back, 96, &from_back.shaded, &mut wired_back);
    let (a, b) = (dark(&wired), dark(&wired_back));
    assert!(a.abs_diff(b) * 4 < a, "front {a} and back {b} wireframes match");
}

/// A flat 8 × 8 grid facing the view, its boundary loop laid onto a circle
/// drawn on the reference: every rim vertex lands on the circle, evenly
/// spread, and the inside stays where it was.
#[test]
fn a_boundary_loop_lays_onto_a_drawn_outline() {
    let photo = disc_photo("disc-loop");
    let mut mesh = primitives::grid(1.0, 1.0, 8, 8).unwrap_or_default();
    // Stand the grid up to face the front view (normal +z).
    for p in mesh.model.vertices.values_mut() {
        *p = [p[0], -p[2], p[1]];
    }
    mesh.regions.insert("f".into(), region(&photo));
    let before = mesh.model.vertices.clone();
    let mut docs = Documents::new();
    docs.open("s", mesh).ok();
    let circle: Vec<String> = (0..24)
        .map(|k| {
            let t = f64::from(k) / 24.0 * std::f64::consts::TAU;
            format!("[{},{}]", 100.0 + 40.0 * t.cos(), 100.0 + 40.0 * t.sin())
        })
        .collect();
    assert!(run(&mut docs, r#"[{"command":"select_mode","mode":"edge"},{"command":"select","by":"boundary"}]"#).is_ok());
    let reply = run(&mut docs, &format!(r#"{{"command":"loop_to_outline","region":"f","points":[{}]}}"#, circle.join(",")));
    assert!(reply.is_ok(), "{reply:?}");
    let Ok(mesh) = docs.value("s") else { return };
    let mut rim = Vec::new();
    for (v, p) in &mesh.model.vertices {
        let b = before[v];
        if b[0].abs() > 0.49 || b[1].abs() > 0.49 {
            rim.push(p[0].atan2(p[1]));
            let r = p[0].hypot(p[1]);
            assert!((r - 0.4).abs() < 0.01, "a rim vertex sits on the circle: {r}");
            assert!((p[2] - b[2]).abs() < 1e-12, "depth kept");
        } else {
            assert_eq!(*p, b, "the inside stays put");
        }
    }
    assert_eq!(rim.len(), 32);
    rim.sort_by(f64::total_cmp);
    let widest = rim.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);
    assert!(widest < 0.3, "evenly spread round the circle: widest gap {widest}");
}

/// `add_primitive` builds a primitive into the open mesh, turned and
/// placed, as a new part that is also the selection.
#[test]
fn a_primitive_is_added_into_the_open_mesh() {
    let mut docs = Documents::new();
    docs.open("s", sphere(0.5)).ok();
    let reply = run(&mut docs, r#"{"command":"add_primitive","primitive":{"kind":"grid","width":0.2,"depth":0.1,"cells_x":4,"cells_z":2},"part":"plate","rotate":[0,0,90],"at":[1,2,3]}"#);
    assert!(reply.is_ok(), "{reply:?}");
    let Ok(mesh) = docs.value("s") else { return };
    let plate = mesh.part_vertices("plate", false).unwrap_or_default();
    assert_eq!(plate.len(), 15);
    assert_eq!(mesh.selection.faces.len(), 8);
    for v in &plate {
        let p = mesh.model.vertices[v];
        // The grid lay in x-z; turned 90 degrees about z its width runs along y.
        assert!((p[0] - 1.0).abs() < 1e-9 && (p[1] - 2.0).abs() <= 0.1 + 1e-9 && (p[2] - 3.0).abs() <= 0.05 + 1e-9, "{p:?}");
    }
}

/// A concave outline (a disc with a deep notch) folds a fitted grid; with
/// `relax` the inside evens out and no face turns over.
#[test]
fn a_relaxed_loop_fit_leaves_no_folded_face() {
    let photo = disc_photo("disc-relax");
    let mut mesh = primitives::grid(1.0, 1.0, 8, 8).unwrap_or_default();
    for p in mesh.model.vertices.values_mut() {
        *p = [p[0], -p[2], p[1]];
    }
    mesh.regions.insert("f".into(), region(&photo));
    let mut docs = Documents::new();
    docs.open("s", mesh).ok();
    let notch: Vec<String> = (0..32)
        .map(|k| {
            let t = f64::from(k) / 32.0 * std::f64::consts::TAU;
            let r = if (8..=10).contains(&k) { 24.0 } else { 40.0 };
            format!("[{},{}]", 100.0 + r * t.cos(), 100.0 + r * t.sin())
        })
        .collect();
    assert!(run(&mut docs, r#"[{"command":"select_mode","mode":"edge"},{"command":"select","by":"boundary"}]"#).is_ok());
    let reply = run(&mut docs, &format!(r#"{{"command":"loop_to_outline","region":"f","points":[{}],"relax":200}}"#, notch.join(",")));
    assert!(reply.is_ok(), "{reply:?}");
    assert_eq!(reply.unwrap_or(Value::Null).get("relaxed").and_then(Value::as_u64), Some(49));
    let Ok(mesh) = docs.value("s") else { return };
    let areas: Vec<f64> = mesh
        .model
        .faces
        .values()
        .map(|corners| {
            let p: Vec<[f64; 3]> = corners.iter().map(|v| mesh.model.vertices[v]).collect();
            (0..p.len()).map(|i| { let (a, b) = (p[i], p[(i + 1) % p.len()]); a[0] * b[1] - b[0] * a[1] }).sum()
        })
        .collect();
    let flipped = areas.iter().filter(|a| **a > 0.0).count();
    assert!(flipped == 0 || flipped == areas.len(), "{flipped} of {} faces folded over", areas.len());
}

/// `select_solidify` turns an open sheet into a closed thin shell: a
/// reversed back copy behind the normals and a rim of quads on every open
/// edge, with the new vertices in the sheet's part.
#[test]
fn a_sheet_solidifies_into_a_closed_shell_behind_its_front() {
    let mut docs = Documents::new();
    docs.open("s", Mesh::new()).ok();
    let made = run(&mut docs, r#"{"command":"add_primitive","primitive":{"kind":"grid","width":1,"depth":1,"cells_x":4,"cells_z":4},"part":"flap"}"#);
    assert!(made.is_ok(), "{made:?}");
    let reply = run(&mut docs, r#"[{"command":"select_mode","mode":"face"},{"command":"select","by":"part","name":"flap"},{"command":"select_solidify","thickness":0.05},{"command":"select","by":"all"},{"command":"select","by":"non_manifold"}]"#);
    assert!(reply.is_ok(), "{reply:?}");
    let Ok(mesh) = docs.value("s") else { return };
    assert_eq!(mesh.model.faces.len(), 16 + 16 + 16, "front, back and a 16-edge rim");
    assert_eq!(mesh.model.vertices.len(), 50);
    assert_eq!(mesh.part_vertices("flap", false).unwrap_or_default().len(), 50);
    assert!(mesh.selection.vertices.is_empty(), "no open or non-manifold edge left");
    let ys: BTreeMap<String, usize> = mesh.model.vertices.values().fold(BTreeMap::new(), |mut m, p| {
        *m.entry(format!("{:.3}", p[1] + 0.0)).or_default() += 1;
        m
    });
    assert_eq!(ys, BTreeMap::from([("-0.050".to_owned(), 25), ("0.000".to_owned(), 25)]), "the back sits behind the up-facing front");
}
