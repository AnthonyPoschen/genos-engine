//! Clean 100%-quad anatomical adult male hand template (~19 cm long, 5 full
//! proportional fingers with 3 knuckle loops each, 24-vertex oval wrist ring
//! ready for `loop_bridge`).

use std::collections::BTreeSet;

use crate::templates::{
    ensure_outward_winding, orthonormal_basis, sync_groups_from_parts, taubin_smooth_unlocked,
    QuadCage, Side,
};
use crate::vec3::{add, scale, sub, unit, V3};
use crate::Mesh;

const PALM_COLS: usize = 8; // 7 quads across: 4 fingers + 3 interdigital webs
const PALM_ROWS: usize = 5; // r = 1..=5 on main palm (r = 0 is 5-col wrist ring)
const WRIST_COLS: usize = 6; // 5 quads across top + 5 across bottom + 2 walls = 12 edges -> 24 verts

/// Finger geometry specification along `+Z` (right hand: `+X` radial/thumb, `-X` ulnar/pinky).
struct FingerSpec {
    name: &'static str,
    col: usize,
    length: f64,
    width: f64,
    thick: f64,
    splay_x: f64,
    curl_deg: [f64; 3], // natural relaxed flexion at MCP, PIP, DIP
}

const FINGERS: [FingerSpec; 4] = [
    FingerSpec {
        name: "index",
        col: 0,
        length: 0.080,
        width: 0.0175,
        thick: 0.0155,
        splay_x: 0.004,
        curl_deg: [6.0, 12.0, 10.0],
    },
    FingerSpec {
        name: "middle",
        col: 2,
        length: 0.091,
        width: 0.0185,
        thick: 0.0165,
        splay_x: 0.000,
        curl_deg: [6.0, 13.0, 11.0],
    },
    FingerSpec {
        name: "ring",
        col: 4,
        length: 0.081,
        width: 0.0170,
        thick: 0.0155,
        splay_x: -0.003,
        curl_deg: [7.0, 14.0, 11.0],
    },
    FingerSpec {
        name: "pinky",
        col: 6,
        length: 0.064,
        width: 0.0145,
        thick: 0.0135,
        splay_x: -0.007,
        curl_deg: [8.0, 15.0, 12.0],
    },
];

/// Build the clean quad hand template (`Side::Right` native, `Side::Left` X-mirrored).
pub(super) fn build(side: Side, closed: bool) -> Result<Mesh, String> {
    let mut cage = QuadCage::new();
    build_palm_and_digits(&mut cage, closed);

    // Mirror X and flip winding for Left hand before subdivision.
    if side == Side::Left {
        for p in cage.mesh.model.vertices.values_mut() {
            p[0] = -p[0];
        }
        for corners in cage.mesh.model.faces.values_mut() {
            corners.reverse();
        }
    }

    let mut mesh = cage.finalize_subdiv("hand")?;
    ensure_outward_winding(&mut mesh);

    // Light Taubin smoothing on palm interior while preserving crisp knuckle creases & wrist ring.
    let mut locked = BTreeSet::new();
    for part_name in ["wrist_ring", "thumb", "index", "middle", "ring", "pinky"] {
        if let Some(part) = mesh.parts.get(part_name) {
            locked.extend(part.vertices.iter().copied());
        }
    }
    if closed {
        for (&id, &p) in &mesh.model.vertices {
            if p[2].abs() < 1e-4 {
                locked.insert(id);
            }
        }
    }
    taubin_smooth_unlocked(&mut mesh, &locked, 2, 0.25, -0.26);

    // Snap wrist_ring onto an exact planar oval at Z = 0.0 for clean `loop_bridge`.
    if let Some(wrist) = mesh.parts.get("wrist_ring").cloned() {
        for v in wrist.vertices {
            if let Some(p) = mesh.model.vertices.get_mut(&v) {
                p[2] = 0.0;
            }
        }
    }
    sync_groups_from_parts(&mut mesh);

    // Glove-style dorsal/palmar silhouette seam for clean low-stretch LSCM UVs!
    unwrap_hand_glove(&mut mesh)?;

    Ok(mesh)
}

/// Assemble the wrist ring, 3-to-1 quad palm transition, palm surfaces, interdigital
/// webs, 4 main fingers, and opposable thumb into `cage`.
fn build_palm_and_digits(cage: &mut QuadCage, closed: bool) {
    let wrist_x: [f64; WRIST_COLS] = [0.031, 0.020, 0.007, -0.007, -0.020, -0.031];
    let wrist_y_top: [f64; WRIST_COLS] = [0.010, 0.017, 0.019, 0.019, 0.017, 0.010];
    let wrist_y_bot: [f64; WRIST_COLS] = [-0.010, -0.017, -0.019, -0.019, -0.017, -0.010];

    let mut w_top = [0u64; WRIST_COLS];
    let mut w_bot = [0u64; WRIST_COLS];
    for c in 0..WRIST_COLS {
        w_top[c] = cage.vert([wrist_x[c], wrist_y_top[c], 0.0]);
        w_bot[c] = cage.vert([wrist_x[c], wrist_y_bot[c], 0.0]);
        cage.tag_many("wrist_ring", &[w_top[c], w_bot[c]]);
        cage.tag_many("palm", &[w_top[c], w_bot[c]]);
    }

    let (p_top, p_bot) = build_palm_grid(cage);
    connect_wrist_to_palm(cage, &w_top, &w_bot, &p_top[0], &p_bot[0]);

    for r in 0..PALM_ROWS - 1 {
        for c in 0..PALM_COLS - 1 {
            cage.quad(p_top[r][c], p_top[r][c + 1], p_top[r + 1][c + 1], p_top[r + 1][c]);
            cage.quad(p_bot[r + 1][c], p_bot[r + 1][c + 1], p_bot[r][c + 1], p_bot[r][c]);
        }
        cage.quad(p_bot[r + 1][7], p_top[r + 1][7], p_top[r][7], p_bot[r][7]);
        if r != 0 {
            cage.quad(p_bot[r][0], p_top[r][0], p_top[r + 1][0], p_bot[r + 1][0]);
        }
    }

    let last_r = PALM_ROWS - 1;
    for web_c in [1usize, 3, 5] {
        cage.quad(
            p_bot[last_r][web_c],
            p_top[last_r][web_c],
            p_top[last_r][web_c + 1],
            p_bot[last_r][web_c + 1],
        );
    }

    for spec in &FINGERS {
        let root = [
            p_bot[last_r][spec.col],
            p_top[last_r][spec.col],
            p_top[last_r][spec.col + 1],
            p_bot[last_r][spec.col + 1],
        ];
        extrude_finger(cage, root, spec);
    }

    extrude_thumb(cage, [p_bot[0][0], p_top[0][0], p_top[1][0], p_bot[1][0]]);

    if closed {
        for c in 0..WRIST_COLS - 1 {
            cage.quad(w_top[c], w_bot[c], w_bot[c + 1], w_top[c + 1]);
        }
    }
}

fn build_palm_grid(cage: &mut QuadCage) -> ([[u64; PALM_COLS]; PALM_ROWS], [[u64; PALM_COLS]; PALM_ROWS]) {
    let col_x_knuckle: [f64; PALM_COLS] = [
        0.041, 0.023, 0.019, 0.000, -0.004, -0.021, -0.025, -0.040,
    ];
    let col_x_carpal: [f64; PALM_COLS] = [
        0.036, 0.024, 0.016, 0.004, -0.004, -0.016, -0.024, -0.034,
    ];
    let knuckle_z: [f64; PALM_COLS] = [0.094, 0.096, 0.098, 0.098, 0.094, 0.092, 0.087, 0.085];
    let row_t: [f64; PALM_ROWS] = [0.22, 0.56, 0.76, 0.90, 1.00];

    let mut p_top = [[0u64; PALM_COLS]; PALM_ROWS];
    let mut p_bot = [[0u64; PALM_COLS]; PALM_ROWS];
    for r in 0..PALM_ROWS {
        let t = row_t[r];
        for c in 0..PALM_COLS {
            let x = col_x_carpal[c] + (col_x_knuckle[c] - col_x_carpal[c]) * t;
            let z = knuckle_z[c] * t;
            let norm_x = (x / 0.042).clamp(-1.0, 1.0);
            // A transverse arch over the metacarpals (higher in the middle,
            // rounding down to both edges, most of all on the thumb side)
            // instead of a flat box top with hard side edges.
            let radial = if x > 0.0 { 1.35 } else { 1.0 };
            let arch = (1.0 - norm_x * norm_x * 0.9 * radial).max(0.0) * 0.007;
            let thick_t = 1.0 - 0.25 * t;
            // Knuckles: one smooth bump over each metacarpal head on the
            // knuckle rows, so the row reads as four rounded heads.
            let knuckle = [0.032, 0.0095, -0.0125, -0.0325]
                .iter()
                .map(|cx: &f64| (-((x - cx) / 0.0075).powi(2)).exp())
                .fold(0.0, f64::max)
                * ((t - 0.75) / 0.25).clamp(0.0, 1.0)
                * 0.0035;
            let y_top = 0.0125 * thick_t + arch + knuckle;
            let thenar = ((-((x - 0.022) / 0.018).powi(2) - ((t - 0.38) / 0.26).powi(2)).exp()) * 0.011;
            let hypothenar = ((-((x + 0.026) / 0.015).powi(2) - ((t - 0.42) / 0.30).powi(2)).exp()) * 0.006;
            let palm_hollow = ((-((x + 0.002) / 0.018).powi(2) - ((t - 0.65) / 0.22).powi(2)).exp()) * 0.003;
            let y_bot = -0.0125 * thick_t - thenar - hypothenar + palm_hollow;

            p_top[r][c] = cage.vert([x, y_top, z]);
            p_bot[r][c] = cage.vert([x, y_bot, z]);
            cage.tag_many("palm", &[p_top[r][c], p_bot[r][c]]);
        }
    }
    (p_top, p_bot)
}

fn connect_wrist_to_palm(
    cage: &mut QuadCage,
    w_top: &[u64; WRIST_COLS],
    w_bot: &[u64; WRIST_COLS],
    p_top0: &[u64; PALM_COLS],
    p_bot0: &[u64; PALM_COLS],
) {
    let m1_top = cage.vert([0.009, 0.018, 0.011]);
    let m2_top = cage.vert([-0.009, 0.018, 0.011]);
    let m1_bot = cage.vert([0.009, -0.017, 0.011]);
    let m2_bot = cage.vert([-0.009, -0.017, 0.011]);
    cage.tag_many("palm", &[m1_top, m2_top, m1_bot, m2_bot]);

    cage.quad(w_top[0], w_top[1], p_top0[1], p_top0[0]);
    cage.quad(w_top[1], w_top[2], p_top0[2], p_top0[1]);
    cage.quad(w_top[2], m1_top, p_top0[3], p_top0[2]);
    cage.quad(m1_top, m2_top, p_top0[4], p_top0[3]);
    cage.quad(m2_top, w_top[3], p_top0[5], p_top0[4]);
    cage.quad(w_top[2], w_top[3], m2_top, m1_top);
    cage.quad(w_top[3], w_top[4], p_top0[6], p_top0[5]);
    cage.quad(w_top[4], w_top[5], p_top0[7], p_top0[6]);

    cage.quad(p_bot0[0], p_bot0[1], w_bot[1], w_bot[0]);
    cage.quad(p_bot0[1], p_bot0[2], w_bot[2], w_bot[1]);
    cage.quad(p_bot0[2], p_bot0[3], m1_bot, w_bot[2]);
    cage.quad(p_bot0[3], p_bot0[4], m2_bot, m1_bot);
    cage.quad(p_bot0[4], p_bot0[5], w_bot[3], m2_bot);
    cage.quad(m1_bot, m2_bot, w_bot[3], w_bot[2]);
    cage.quad(p_bot0[5], p_bot0[6], w_bot[4], w_bot[3]);
    cage.quad(p_bot0[6], p_bot0[7], w_bot[5], w_bot[4]);

    cage.quad(w_bot[0], w_top[0], p_top0[0], p_bot0[0]);
    cage.quad(p_bot0[7], p_top0[7], w_top[5], w_bot[5]);
}

/// Extrude one 4-sided finger tube with 3 knuckle loops at MCP, PIP, DIP and a
/// rounded quad fingertip cap.
fn extrude_finger(cage: &mut QuadCage, root: [u64; 4], spec: &FingerSpec) {
    let p_root = [
        cage.mesh.model.vertices[&root[0]],
        cage.mesh.model.vertices[&root[1]],
        cage.mesh.model.vertices[&root[2]],
        cage.mesh.model.vertices[&root[3]],
    ];
    let mut center = scale(
        add(add(p_root[0], p_root[1]), add(p_root[2], p_root[3])),
        0.25,
    );
    // Ring layout along finger: (frac_step, width_scale, thick_scale, dorsal_bump, curl_add_deg)
    // Includes 3 loops at MCP (0,1,2), 3 at PIP (4,5,6), 3 at DIP (7,8,9), plus tip (10,11).
    let rings: [(f64, f64, f64, f64, f64); 12] = [
        (0.05, 1.00, 1.00, 0.0012, spec.curl_deg[0] * 0.4), // MCP prox
        (0.06, 1.02, 1.02, 0.0020, spec.curl_deg[0] * 0.6), // MCP center (knuckle ridge)
        (0.06, 0.96, 0.96, 0.0004, 0.0),                    // MCP dist
        (0.18, 0.91, 0.90, 0.0000, 0.0),                    // proximal phalanx mid
        (0.10, 0.92, 0.91, 0.0005, spec.curl_deg[1] * 0.3), // PIP prox
        (0.05, 0.95, 0.95, 0.0016, spec.curl_deg[1] * 0.4), // PIP center
        (0.05, 0.88, 0.87, 0.0003, spec.curl_deg[1] * 0.3), // PIP dist
        (0.14, 0.83, 0.82, 0.0000, 0.0),                    // middle phalanx mid
        (0.07, 0.84, 0.82, 0.0008, spec.curl_deg[2] * 0.5), // DIP prox/center
        (0.05, 0.80, 0.78, 0.0004, spec.curl_deg[2] * 0.5), // DIP dist
        (0.11, 0.72, 0.68, -0.0003, 0.0),                   // distal nail bed & pad
        (0.08, 0.48, 0.44, -0.0005, 0.0),                   // fingertip taper before cap
    ];

    let mut pitch = 0.0_f64; // downward curl angle in radians
    let yaw = (spec.splay_x / spec.length).atan();
    let mut prev = root;
    cage.tag_many(spec.name, &root);

    for (idx, &(df, ws, ts, bump, dcurl)) in rings.iter().enumerate() {
        pitch += dcurl.to_radians();
        let dir = unit([yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()])
            .unwrap_or([0.0, 0.0, 1.0]);
        let step_len = spec.length * df;
        center = add(center, scale(dir, step_len));
        // Local frame: orthonormal_basis(dir, +Y) returns (+radial (+X), +up (+Y), +fwd (+Z)).
        let (radial, up, _) = orthonormal_basis(dir, [0.0, 1.0, 0.0]);
        let hw = spec.width * 0.5 * ws;
        let ht = spec.thick * 0.5 * ts;
        // Order matches root: [bot_radial, top_radial, top_ulnar, bot_ulnar]
        let ulnar = scale(radial, -1.0);
        let pts = [
            add(add(center, scale(radial, hw)), scale(up, -ht)),
            add(add(center, scale(radial, hw)), scale(up, ht + bump)),
            add(add(center, scale(ulnar, hw)), scale(up, ht + bump)),
            add(add(center, scale(ulnar, hw)), scale(up, -ht)),
        ];
        let mut ring = [0u64; 4];
        for k in 0..4 {
            ring[k] = cage.vert(pts[k]);
        }
        cage.tag_many(spec.name, &ring);
        // Subtle crease on dorsal knuckle centers (MCP=1, PIP=5, DIP=8).
        if idx == 1 || idx == 5 || idx == 8 {
            cage.crease(ring[1], ring[2], 0.20);
        }
        for i in 0..4 {
            let j = (i + 1) % 4;
            cage.quad(prev[i], prev[j], ring[j], ring[i]);
        }
        prev = ring;
    }
    // Rounded 1-quad fingertip cap (becomes 4 smooth quads after 1 subdiv).
    cage.quad(prev[0], prev[1], prev[2], prev[3]);
}

/// Extrude the opposable anatomical thumb from the radial palm side wall
/// `[bot_prox, top_prox, top_dist, bot_dist]` (CCW looking from `+X`!).
fn extrude_thumb(cage: &mut QuadCage, root: [u64; 4]) {
    let p_root = [
        cage.mesh.model.vertices[&root[0]],
        cage.mesh.model.vertices[&root[1]],
        cage.mesh.model.vertices[&root[2]],
        cage.mesh.model.vertices[&root[3]],
    ];
    let start = scale(
        add(add(p_root[0], p_root[1]), add(p_root[2], p_root[3])),
        0.25,
    );
    // Thumb trajectory waypoints (right hand: sweeps outward +X, forward +Z, down -Y in opposition).
    // 10 rings: thenar/CMC transition, 3 MCP loops, shaft, 3 IP loops, pad, tip taper.
    // Relaxed adult thumb (right hand, standard hand proportions): the
    // metacarpal (CMC to MCP, about 4.6 cm) stays inside the thenar mass, the
    // free thumb starts at the MCP about a third of the way down the palm, and
    // the tip (proximal phalanx 3.1 cm, distal 2.5 cm) rests beside the middle
    // of the index finger's proximal phalanx, a little to the palm side.
    let waypoints: [(V3, f64, f64, f64); 10] = [
        ([0.050, -0.008, 0.050], 0.024, 0.022, 0.10), // thenar mass over the metacarpal
        ([0.052, -0.014, 0.057], 0.022, 0.020, 0.20), // MCP prox
        ([0.054, -0.017, 0.062], 0.021, 0.019, 0.30), // MCP center
        ([0.056, -0.020, 0.067], 0.020, 0.018, 0.40), // MCP dist
        ([0.058, -0.023, 0.077], 0.019, 0.017, 0.50), // proximal phalanx mid
        ([0.059, -0.026, 0.084], 0.019, 0.017, 0.55), // IP prox
        ([0.060, -0.027, 0.089], 0.019, 0.017, 0.60), // IP center
        ([0.060, -0.028, 0.094], 0.018, 0.016, 0.62), // IP dist
        ([0.060, -0.030, 0.104], 0.017, 0.014, 0.66), // distal nail bed / pad
        ([0.059, -0.031, 0.111], 0.011, 0.009, 0.70), // thumb tip taper
    ];

    let mut prev = root;
    let mut prev_c = start;
    cage.tag_many("thumb", &root);

    for (idx, &(c, w_z, h_y, roll)) in waypoints.iter().enumerate() {
        let dir = unit(sub(c, prev_c)).unwrap_or([0.5, -0.2, 0.8]);
        // For dir ≈ (+X, -Y, +Z), cross(+Y, dir) points (+Z, 0, -X) -> proximal (-Z)!
        // Negating gives distal (+Z) matching root's [bot_prox, top_prox, top_dist, bot_dist].
        let (prox_dir, up_y, _) = orthonormal_basis(dir, [0.0, 1.0, 0.0]);
        let dist_dir = scale(prox_dir, -1.0);
        // Roll axially so the thumb pad turns smoothly into anatomical opposition.
        let (sr, cr) = roll.sin_cos();
        let u_up = add(scale(up_y, cr), scale(dist_dir, sr));
        let u_dist = sub(scale(dist_dir, cr), scale(up_y, sr));

        let hz = w_z * 0.5;
        let hy = h_y * 0.5;
        // Order matches root: [bot_prox (-u_up, -u_dist), top_prox (+u_up, -u_dist),
        //                      top_dist (+u_up, +u_dist), bot_dist (-u_up, +u_dist)]
        let pts = [
            add(add(c, scale(u_up, -hy)), scale(u_dist, -hz)),
            add(add(c, scale(u_up, hy)), scale(u_dist, -hz)),
            add(add(c, scale(u_up, hy)), scale(u_dist, hz)),
            add(add(c, scale(u_up, -hy)), scale(u_dist, hz)),
        ];
        let mut ring = [0u64; 4];
        for k in 0..4 {
            ring[k] = cage.vert(pts[k]);
        }
        cage.tag_many("thumb", &ring);
        if idx == 2 || idx == 6 {
            cage.crease(ring[1], ring[2], 0.20);
        }
        for i in 0..4 {
            let j = (i + 1) % 4;
            cage.quad(prev[i], prev[j], ring[j], ring[i]);
        }
        prev = ring;
        prev_c = c;
    }
    cage.quad(prev[0], prev[1], prev[2], prev[3]);
}

/// Glove-style seam along the dorsal/palmar silhouette edge (like a stitched leather
/// glove) -> 2 ultra-clean low-stretch LSCM islands (dorsal + palmar) packed neatly.
fn unwrap_hand_glove(mesh: &mut Mesh) -> Result<(), String> {
    // Classify every face as dorsal (+Y normal) or palmar (-Y normal).
    let mut face_dorsal = std::collections::BTreeMap::new();
    for (&fid, corners) in &mesh.model.faces {
        let pts: Vec<V3> = corners
            .iter()
            .filter_map(|v| mesh.model.vertices.get(v).copied())
            .collect();
        let n = crate::vec3::newell(&pts);
        face_dorsal.insert(fid, n[1] >= 0.0);
    }
    let mut edge_faces: std::collections::BTreeMap<[u64; 2], Vec<u64>> =
        std::collections::BTreeMap::new();
    for (&fid, corners) in &mesh.model.faces {
        for i in 0..corners.len() {
            let a = corners[i];
            let b = corners[(i + 1) % corners.len()];
            edge_faces.entry([a.min(b), a.max(b)]).or_default().push(fid);
        }
    }
    let mut seam_edges = Vec::new();
    for (e, fids) in edge_faces {
        if fids.len() == 2 && face_dorsal[&fids[0]] != face_dorsal[&fids[1]] {
            seam_edges.push(e);
        }
    }
    mesh.mark_seams(&seam_edges, true)?;
    let _ = mesh.unwrap_uvs_within(&[], crate::Limits { stretch: 1.8, density_ratio: 3.0 })?;
    mesh.pack_uvs(0.02)?;
    Ok(())
}
