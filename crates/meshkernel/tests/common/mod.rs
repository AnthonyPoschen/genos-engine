//! Synthetic corpus entries: primitives and deliberate faults made through
//! the kernel's own editing calls, each labelled with what it is known to
//! have and to be clean of. Shared by the grading tests.
#![allow(dead_code)]

use genos_meshkernel::deform_ops::Brush;
use genos_meshkernel::grade::corpus::Entry;
use genos_meshkernel::grade::Region;
use genos_meshkernel::reference::{extract_with_luma, Extract, Reference, View};
use genos_meshkernel::{primitives, Mesh};

pub const SURFACE: &[&str] = &["stroke_marks", "banding", "lumps"];

pub fn smooth_ball() -> Mesh {
    let mut mesh = primitives::uv_sphere(1.0, 32, 24).unwrap_or_default();
    let _ = mesh.subdivide(1, &[]);
    mesh
}

/// Move every vertex by `f(position)`.
pub fn displace(mesh: &mut Mesh, f: impl Fn([f64; 3]) -> [f64; 3]) {
    let moves: Vec<(u64, [f64; 3])> = mesh
        .model
        .vertices
        .iter()
        .map(|(id, p)| (*id, f(*p)))
        .collect();
    for (id, d) in moves {
        let _ = mesh.translate_vertices(&[id], d);
    }
}

/// Small pointed dabs in a row and a few stray ones.
pub fn stroked_ball() -> Mesh {
    let mut mesh = smooth_ball();
    for k in 0..9 {
        let x = -0.4 + 0.1 * f64::from(k);
        let z = (1.0 - x * x).sqrt();
        let _ = mesh.brush(Brush::Draw, [x, 0.0, z], 0.08, 0.02, [0.0; 3]);
    }
    for at in [[0.0, 0.6, 0.8], [0.6, -0.5, 0.62]] {
        let _ = mesh.brush(Brush::Inflate, at, 0.07, 0.02, [0.0; 3]);
    }
    mesh
}

/// Slow horizontal ripples across the whole ball, a few edges apart: the
/// banding parallel strokes leave.
pub fn banded_ball() -> Mesh {
    let mut mesh = smooth_ball();
    displace(&mut mesh, |p| {
        let a = 0.012 * (p[1] * 22.0).sin();
        [p[0] * a, p[1] * a, p[2] * a]
    });
    mesh
}

/// A box with every edge chamfered, subdivided into a rounded block.
pub fn rounded_block() -> Mesh {
    let mut mesh = primitives::cuboid([1.0, 0.6, 0.8]).unwrap_or_default();
    let edges: Vec<[u64; 2]> = mesh.all_edges().into_iter().collect();
    let _ = mesh.bevel_edges(&edges, 0.08);
    let _ = mesh.subdivide(4, &[]);
    mesh.selection = genos_meshkernel::select::Selection::default();
    mesh
}

/// The rounded block with dents pressed into its top.
pub fn dented_block() -> Mesh {
    let mut mesh = rounded_block();
    let top = mesh
        .model
        .vertices
        .values()
        .fold(f64::MIN, |m, p| m.max(p[1]));
    for at in [[-0.2, top, 0.0], [0.15, top, 0.2], [0.25, top, -0.2]] {
        let _ = mesh.brush(Brush::Draw, at, 0.1, -0.02, [0.0; 3]);
    }
    mesh
}

/// The rounded block with ripples milled across its front.
pub fn banded_block() -> Mesh {
    let mut mesh = rounded_block();
    displace(&mut mesh, |p| {
        if p[2] > 0.3 {
            [0.0, 0.0, 0.006 * (p[1] * 60.0).sin()]
        } else {
            [0.0; 3]
        }
    });
    mesh
}

/// A reference silhouette cut from the mesh's own render in `view`.
pub fn self_reference(mesh: &Mesh, view: View) -> Reference {
    let yaw = if view == View::Front { 0.0 } else { 90.0 };
    let camera = mesh.frame(&std::collections::BTreeSet::new(), yaw, 0.0);
    let png = mesh.shade(&camera, 384, false).png(false);
    let (width, height, cells, luma) =
        extract_with_luma(&png, Extract::default()).unwrap_or_default();
    Reference {
        view,
        path: String::new(),
        source: "generated: the control's own render".into(),
        licence: "own".into(),
        width,
        height,
        cells,
        luma,
    }
}

/// An egg with its own front and side as references, and the same
/// references on a stretched egg.
pub fn silhouette_pair() -> (Mesh, Mesh) {
    let mut egg = smooth_ball();
    displace(&mut egg, |p| [0.0, p[1] * 0.3, -p[2] * 0.2]);
    for (name, view) in [("front", View::Front), ("side", View::Side)] {
        let r = self_reference(&egg, view);
        egg.references.insert(name.into(), r);
    }
    let mut wide = egg.clone();
    displace(&mut wide, |p| [p[0] * 0.45, 0.0, p[2] * 0.3]);
    (egg, wide)
}

/// The generic synthetic set: organic and hard-surface surfaces, good and
/// faulted, and a silhouette control and miss.
pub fn generic() -> Vec<Entry> {
    let (egg, wide) = silhouette_pair();
    vec![
        Entry::synthetic(
            "ball-smooth",
            "primitive",
            "subdivided UV sphere",
            smooth_ball(),
        )
        .label("whole", &[], SURFACE),
        Entry::synthetic(
            "ball-stroked",
            "primitive",
            "sphere with a row of small draw dabs",
            stroked_ball(),
        )
        .label("whole", &["stroke_marks", "lumps"], &[]),
        Entry::synthetic(
            "ball-banded",
            "primitive",
            "sphere with horizontal ripples",
            banded_ball(),
        )
        .label("whole", &["banding"], &["stroke_marks"]),
        Entry::synthetic(
            "block-rounded",
            "hard_surface",
            "bevelled, subdivided box",
            rounded_block(),
        )
        .label("whole", &[], SURFACE)
        .region("panel", Region::ball([0.0, 0.3, 0.0], 0.34))
        .label("panel", &[], &["hard_surface_flaws"]),
        Entry::synthetic(
            "block-dented",
            "hard_surface",
            "rounded box with dents in the top",
            dented_block(),
        )
        .label("whole", &["lumps"], &["banding"])
        .region("panel", Region::ball([0.0, 0.3, 0.0], 0.34))
        .label("panel", &["hard_surface_flaws"], &[]),
        Entry::synthetic(
            "block-banded",
            "hard_surface",
            "rounded box with ripples across the front",
            banded_block(),
        )
        .region("front", Region::ball([0.0, 0.0, 0.4], 0.35))
        .label("whole", &["banding"], &[])
        .region("panel", Region::ball([0.0, 0.0, 0.4], 0.22))
        .label("panel", &["hard_surface_flaws"], &[])
        .label("front", &["banding"], &[]),
        Entry::synthetic(
            "egg-matched",
            "primitive",
            "egg scored against its own outline",
            egg,
        )
        .label("whole", &[], &["silhouette"]),
        Entry::synthetic(
            "egg-wide",
            "primitive",
            "egg stretched 45% wider than its reference",
            wide,
        )
        .label("whole", &["silhouette"], &[]),
    ]
}

fn select_faces_near(mesh: &mut Mesh, centre: [f64; 3], radius: f64) -> Vec<u64> {
    let near: Vec<u64> = mesh
        .model
        .faces
        .iter()
        .filter(|(_, c)| {
            let n = f64::from(u32::try_from(c.len()).unwrap_or(1));
            let m = c
                .iter()
                .filter_map(|v| mesh.model.vertices.get(v))
                .fold([0.0; 3], |a, p| {
                    [a[0] + p[0] / n, a[1] + p[1] / n, a[2] + p[2] / n]
                });
            ((m[0] - centre[0]).powi(2) + (m[1] - centre[1]).powi(2) + (m[2] - centre[2]).powi(2))
                .sqrt()
                < radius
        })
        .map(|(f, _)| *f)
        .collect();
    mesh.selection.mode = genos_meshkernel::select::Mode::Face;
    mesh.apply_selection(
        genos_meshkernel::select::SetOp::Set,
        std::collections::BTreeSet::default(),
        std::collections::BTreeSet::default(),
        near.iter().copied().collect(),
    );
    near
}

/// A quad sphere seen from the front: with `rings`, turned so a pole faces
/// the viewer and its latitude loops ring the front as a modelled eye's
/// loops ring the opening; without, the front is a plain grid.
pub fn socket_ball(rings: bool) -> Mesh {
    let mut mesh = primitives::uv_sphere(1.0, 32, 24).unwrap_or_default();
    if rings {
        // (x, y, z) -> (x, -z, y): the +y pole onto +z.
        displace(&mut mesh, |p| [0.0, -p[2] - p[1], p[1] - p[2]]);
    }
    mesh
}

/// An eyeball starter, with the lid-shell starter over it or bare.
pub fn eye(lidded: bool) -> Mesh {
    use genos_meshkernel::features::Feature;
    let mut mesh = Mesh::new();
    let _ = mesh.add_feature(Feature::Eyeball, "eye_l", [0.0; 3], 0.2, 0.0);
    if lidded {
        let _ = mesh.add_feature(Feature::LidShell, "lid_l", [0.0; 3], 0.2, 0.0);
    }
    mesh.selection = genos_meshkernel::select::Selection::default();
    mesh
}

/// A ball with a lip: extruded out of its surface, or a separate cylinder
/// laid on it.
pub fn lipped(attached: bool) -> Mesh {
    let mut mesh = primitives::uv_sphere(1.0, 32, 24).unwrap_or_default();
    if attached {
        let faces = select_faces_near(&mut mesh, [0.0, -0.4, 0.92], 0.15);
        if let Ok(change) = mesh.extrude_faces(&faces, 0.06) {
            let _ = mesh.add_part("lip_upper", None, &change.added_vertices, &[]);
        }
    } else {
        let mut lip = primitives::cylinder(0.05, 0.3, 12).unwrap_or_default();
        displace(&mut lip, |p| [-p[0] + p[1], -p[1] + p[0] * 0.0, 0.0]);
        displace(&mut lip, |p| [0.0, -0.4, 0.95 + p[2] * 0.0]);
        let change = mesh.append(&lip);
        let _ = mesh.add_part("lip_upper", None, &change.added_vertices, &[]);
    }
    mesh.selection = genos_meshkernel::select::Selection::default();
    mesh
}

/// The rounded block with a knob: extruded from its top, or a loose cylinder
/// floating just above it.
pub fn knobbed(attached: bool) -> Mesh {
    let mut mesh = rounded_block();
    let top = mesh
        .model
        .vertices
        .values()
        .fold(f64::MIN, |m, p| m.max(p[1]));
    if attached {
        let faces = select_faces_near(&mut mesh, [0.0, top, 0.0], 0.08);
        if let Ok(change) = mesh.extrude_faces(&faces, 0.1) {
            let _ = mesh.add_part("knob", None, &change.added_vertices, &[]);
        }
    } else {
        let mut knob = primitives::cylinder(0.06, 0.1, 16).unwrap_or_default();
        displace(&mut knob, |_| [0.0, top + 0.07, 0.0]);
        let change = mesh.append(&knob);
        let _ = mesh.add_part("knob", None, &change.added_vertices, &[]);
    }
    mesh.selection = genos_meshkernel::select::Selection::default();
    mesh
}

/// Structure controls and faults: rings, lids, lips, and a hard-surface knob.
pub fn structural() -> Vec<Entry> {
    let socket = Region::ball([0.0, 0.0, 1.0], 0.32);
    vec![
        Entry::synthetic(
            "socket-ringed",
            "primitive",
            "UV sphere with a pole facing front: rings round it",
            socket_ball(true),
        )
        .region("eye_socket_l", socket.clone())
        .label("eye_socket_l", &[], &["no_edge_loops"]),
        Entry::synthetic(
            "socket-plain",
            "primitive",
            "UV sphere front, no rings",
            socket_ball(false),
        )
        .region("eye_socket_l", socket)
        .label("eye_socket_l", &["no_edge_loops"], &[]),
        Entry::synthetic(
            "eye-lidded",
            "primitive",
            "eyeball starter under the lid-shell starter",
            eye(true),
        )
        .region("eye_l", Region::part("eye_l"))
        .label("eye_l", &[], &["lid_missing"]),
        Entry::synthetic("eye-bare", "primitive", "eyeball starter alone", eye(false))
            .region("eye_l", Region::part("eye_l"))
            .label("eye_l", &["lid_missing"], &[]),
        Entry::synthetic(
            "lip-extruded",
            "primitive",
            "lip extruded from the ball",
            lipped(true),
        )
        .region("lip_upper", Region::part("lip_upper"))
        .label("lip_upper", &[], &["detached"]),
        Entry::synthetic(
            "lip-laid-on",
            "primitive",
            "separate cylinder on the ball",
            lipped(false),
        )
        .region("lip_upper", Region::part("lip_upper"))
        .label("lip_upper", &["detached"], &[]),
        Entry::synthetic(
            "knob-extruded",
            "hard_surface",
            "knob extruded from the block",
            knobbed(true),
        )
        .region("lip_upper", Region::part("knob"))
        .label("lip_upper", &[], &["detached"]),
        Entry::synthetic(
            "knob-floating",
            "hard_surface",
            "knob floating above the block",
            knobbed(false),
        )
        .region("lip_upper", Region::part("knob"))
        .label("lip_upper", &["detached"], &[]),
    ]
}

/// Brush dabs every `step` along the straight path from `a` to `b`.
pub fn dab_line(mesh: &mut Mesh, a: [f64; 3], b: [f64; 3], radius: f64, strength: f64, step: f64) {
    let length = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt();
    let mut t = 0.0;
    while t <= length {
        let k = if length > 0.0 { t / length } else { 0.0 };
        let at = [
            a[0] + (b[0] - a[0]) * k,
            a[1] + (b[1] - a[1]) * k,
            a[2] + (b[2] - a[2]) * k,
        ];
        let _ = mesh.brush(Brush::Draw, at, radius, strength, [0.0; 3]);
        t += step;
    }
}

/// A hard-surface panel 1 unit square: two seams cut across it, a row of
/// six rivets, and a bracket bolted on its edge, chamfered in three rows
/// or left with sharp edges.
pub fn panel(seams: bool, rivets: bool, bevelled: bool) -> Mesh {
    let mut mesh = primitives::grid(1.0, 1.0, 120, 120).unwrap_or_default();
    if seams {
        for z in [-0.3, -0.1] {
            dab_line(
                &mut mesh,
                [-0.4, 0.0, z],
                [0.4, 0.0, z],
                0.012,
                -0.0015,
                0.004,
            );
        }
    }
    if rivets {
        for k in 0..6 {
            let x = -0.3 + 0.12 * f64::from(k);
            let _ = mesh.brush(Brush::Draw, [x, 0.0, 0.3], 0.015, 0.004, [0.0; 3]);
        }
    }
    let mut bracket = primitives::cuboid([0.2, 0.1, 0.2]).unwrap_or_default();
    if bevelled {
        let edges: Vec<[u64; 2]> = bracket.all_edges().into_iter().collect();
        let _ = bracket.bevel_rounded(&edges, 0.02, 3, 0.5);
    }
    displace(&mut bracket, |_| [0.7, 0.05, 0.0]);
    let change = mesh.append(&bracket);
    let _ = mesh.add_part("bracket", None, &change.added_vertices, &[]);
    mesh.selection = genos_meshkernel::select::Selection::default();
    mesh
}

/// A dense ball with a face's worth of organic detail on its front: a brow
/// ridge, a lid crease under it, and two nostril pits.
pub fn detailed_ball(brow: bool, crease: bool, pits: bool) -> Mesh {
    let mut mesh = primitives::uv_sphere(1.0, 96, 72).unwrap_or_default();
    let _ = mesh.subdivide(1, &[]);
    let on = |x: f64, y: f64| [x, y, (1.0 - x * x - y * y).max(0.0).sqrt()];
    let arc = |mesh: &mut Mesh, y: f64, radius: f64, strength: f64| {
        let mut x: f64 = -0.3;
        while x <= 0.3 {
            let lift = 0.15 * (1.0 - (x / 0.3).powi(2));
            let _ = mesh.brush(Brush::Draw, on(x, y + lift), radius, strength, [0.0; 3]);
            x += 0.01;
        }
    };
    if brow {
        arc(&mut mesh, 0.3, 0.05, 0.004);
    }
    if crease {
        arc(&mut mesh, 0.12, 0.025, -0.003);
    }
    if pits {
        for x in [-0.08, 0.08] {
            let _ = mesh.brush(Brush::Draw, on(x, -0.35), 0.05, -0.012, [0.0; 3]);
        }
    }
    mesh.selection = genos_meshkernel::select::Selection::default();
    mesh
}
