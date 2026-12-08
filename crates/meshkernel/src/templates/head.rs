//! Clean 100%-quad anatomical adult male head template (~22 cm chin-to-crown,
//! facing `+Z`, centered on `X = 0`, 28-vertex circular neck ring at `Y = 0`).

use std::collections::BTreeSet;
use std::f64::consts::{PI, TAU};

use crate::templates::{
    ensure_outward_winding, orient_single_island_uv, sync_groups_from_parts,
    taubin_smooth_unlocked, QuadCage,
};
use crate::vec3::{add, length, scale, sub, unit, V3};
use crate::Mesh;

// c = 0 (front midline), 1 (inner), 2 (mid eye), 3 (lateral orbit), 4 (temple
// and cheek side), 5 (side: ear front), 6 (back side), 7 (back midline).
const COLS: usize = 8;
const ROWS: usize = 15; // r = 0 (neck base) ..= 14 (crown perimeter)

const NECK_CENTER_Z: f64 = -0.015;
const NECK_RADIUS: f64 = 0.052;

/// The cage's control points (metres, the `+X` half), written by the head
/// design script (`tools/character/head_template/design.py`) from the
/// reference photographs and the measurements in `assets/source/head/`.
const CAGE_JSON: &str = include_str!("head_cage.json");

/// The cage points read from [`CAGE_JSON`].
struct CageData {
    /// Row `r = 1`, between the neck ring and the jaw.
    neck: [V3; COLS],
    /// Rows `r = 2..=14` of the half-head grid, 8 columns each.
    grid: [[V3; COLS]; ROWS - 2],
    /// The eye's five rings from the orbit inward (crease, lid fold, lid
    /// front, lid margin, the tuck behind the lids) and the tuck's centre.
    eye: [[V3; 8]; 5],
    eye_cap: V3,
    /// The eyeball: centre and radius.
    ball: (V3, f64),
    mouth: [[V3; 7]; 4],
    mouth_m: [V3; 2],
    nose_rim: [V3; 4],
    nose_cav: [V3; 4],
    crown: [V3; 4],
    /// The ear: centre (y, z), scale, lean (degrees), stand-off (m), and the
    /// skull's side under it, `x = a + b (z - c)`.
    ear: [f64; 8],
}

fn point_list<const N: usize>(list: &[genos_json::Value], key: &str) -> Result<[V3; N], String> {
    if list.len() != N {
        return Err(format!("head cage: {key} has {} points, not {N}", list.len()));
    }
    let mut out = [[0.0; 3]; N];
    for (slot, p) in out.iter_mut().zip(list) {
        let n: Vec<f64> = p.as_array().map_or_default(|a| a.iter().filter_map(genos_json::Value::as_f64).collect());
        let [x, y, z] = n[..] else { return Err(format!("head cage: a point in {key} is not [x, y, z]")) };
        *slot = [x, y, z];
    }
    Ok(out)
}

fn read_points<const N: usize>(v: &genos_json::Value, key: &str) -> Result<[V3; N], String> {
    let list = v.get(key).and_then(genos_json::Value::as_array).ok_or_else(|| format!("head cage: no {key}"))?;
    point_list(list, key)
}

fn read_numbers<const N: usize>(v: &genos_json::Value, key: &str) -> Result<[f64; N], String> {
    let n: Vec<f64> = v.get(key).and_then(genos_json::Value::as_array).map_or_default(|a| a.iter().filter_map(genos_json::Value::as_f64).collect());
    n.try_into().map_err(|_| format!("head cage: {key} is not {N} numbers"))
}

fn cage_data() -> Result<CageData, String> {
    let v = genos_json::parse(CAGE_JSON)?;
    let rows = v.get("grid").and_then(genos_json::Value::as_array).ok_or("head cage: no grid")?;
    if rows.len() != ROWS - 2 {
        return Err(format!("head cage: grid has {} rows, not {}", rows.len(), ROWS - 2));
    }
    let mut grid = [[[0.0; 3]; COLS]; ROWS - 2];
    for (r, row) in rows.iter().enumerate() {
        grid[r] = point_list::<COLS>(row.as_array().ok_or("head cage: a grid row is not a list")?, "grid")?;
    }
    let ball = read_numbers::<4>(&v, "eyeball")?;
    Ok(CageData {
        neck: read_points(&v, "neck_r1")?,
        grid,
        eye: [read_points(&v, "eye_r1")?, read_points(&v, "eye_r2")?, read_points(&v, "eye_r3")?, read_points(&v, "eye_r4")?, read_points(&v, "eye_r5")?],
        eye_cap: read_points::<1>(&v, "eye_cap")?[0],
        ball: ([ball[0], ball[1], ball[2]], ball[3]),
        mouth: [read_points(&v, "mouth_r1")?, read_points(&v, "mouth_r2")?, read_points(&v, "mouth_r3")?, read_points(&v, "mouth_r4")?],
        mouth_m: read_points(&v, "mouth_m")?,
        nose_rim: read_points(&v, "nose_rim")?,
        nose_cav: read_points(&v, "nose_cav")?,
        crown: read_points(&v, "crown")?,
        ear: read_numbers(&v, "ear")?,
    })
}

/// Coarse half-head (`+X`) control grid coordinates `[x, y, z]` in metres.
fn base_grid_positions(data: &CageData) -> [[V3; COLS]; ROWS] {
    let neck_pt = |c: usize, y: f64, radius: f64, cz: f64| -> V3 {
        let theta = PI * crate::reference::count(c) / crate::reference::count(COLS - 1);
        let x = if c == 0 || c == COLS - 1 {
            0.0
        } else {
            radius * theta.sin()
        };
        [x, y, cz + radius * theta.cos()]
    };
    let mut grid = [[[0.0; 3]; COLS]; ROWS];
    for (c, slot) in grid[0].iter_mut().enumerate() {
        *slot = neck_pt(c, 0.000, NECK_RADIUS, NECK_CENTER_Z);
    }
    grid[1] = data.neck;
    grid[2..].copy_from_slice(&data.grid);
    grid
}

/// Build the clean quad head template.
pub(super) fn build(closed: bool) -> Result<Mesh, String> {
    let data = cage_data()?;
    let mut cage = QuadCage::new();
    let pos = base_grid_positions(&data);

    // Create base half-head grid vertices (skip interior centers of eye & mouth windows).
    let mut g = [[0u64; COLS]; ROWS];
    for r in 0..ROWS {
        for c in 0..COLS {
            if (r == 10 && c == 2) || (r == 6 && (c == 0 || c == 1)) {
                continue;
            }
            let id = cage.vert(pos[r][c]);
            g[r][c] = id;
            if r == 0 {
                cage.tag("neck_ring", id);
            }
            if r >= 12 || (r >= 9 && c >= 5) || (r >= 6 && c >= 6) {
                cage.tag("scalp", id);
            }
            if (r == 3 || r == 4) && c <= 4 {
                cage.tag("jaw", id);
            }
            if (7..=10).contains(&r) && c <= 1 {
                cage.tag("nose", id);
            }
        }
    }

    // Add base grid quads, skipping the 4 anatomical inset windows.
    for r in 0..ROWS - 1 {
        for c in 0..COLS - 1 {
            let in_eye = (1..3).contains(&c) && (9..11).contains(&r);
            let in_mouth = c < 2 && (5..7).contains(&r);
            let in_nostril = c == 0 && r == 7;
            let in_ear = c == 5 && (6..8).contains(&r);
            if in_eye || in_mouth || in_nostril || in_ear {
                continue;
            }
            cage.quad(g[r][c], g[r][c + 1], g[r + 1][c + 1], g[r + 1][c]);
        }
    }

    // 1. Concentric eye socket & eyelid loops (+X is character's LEFT eye -> eye_l_rim).
    add_eye_inset(&mut cage, &g, &data);

    // 2. Concentric mouth & lip loops (philtrum, Cupid's bow, parting line, mentolabial).
    add_mouth_inset(&mut cage, &g, &data);

    // 3. Nostril wing & underside cavity inset.
    add_nostril_inset(&mut cage, &g, &data);

    // 4. The ear: helix, antihelix, tragus, concha, standing off the skull.
    add_ear(&mut cage, &g, &data.ear);

    // 5. Pure-quad crown cap (1x4 on +X -> 2x4 symmetric dome, smooth profile!).
    let [t2, t3, t4, t5] = data.crown.map(|p| cage.vert(p));
    cage.tag_many("scalp", &[t2, t3, t4, t5]);
    cage.quad(g[14][0], g[14][1], g[14][2], t2);
    cage.quad(t2, g[14][2], g[14][3], t3);
    cage.quad(t3, g[14][3], g[14][4], t4);
    cage.quad(t4, g[14][4], g[14][5], t5);
    cage.quad(t5, g[14][5], g[14][6], g[14][7]);

    // 6. Optional pure-quad neck cap (closed = true), gently domed so dihedral < 85 deg.
    if closed {
        let b2 = cage.vert([0.0, -0.010, NECK_CENTER_Z + 0.026]);
        let b3 = cage.vert([0.0, -0.012, NECK_CENTER_Z + 0.009]);
        let b4 = cage.vert([0.0, -0.012, NECK_CENTER_Z - 0.009]);
        let b5 = cage.vert([0.0, -0.010, NECK_CENTER_Z - 0.026]);
        cage.quad(b2, g[0][2], g[0][1], g[0][0]);
        cage.quad(b3, g[0][3], g[0][2], b2);
        cage.quad(b4, g[0][4], g[0][3], b3);
        cage.quad(b5, g[0][5], g[0][4], b4);
        cage.quad(g[0][7], g[0][6], g[0][5], b5);
    }

    // Subtle anatomical semi-sharp creases along the nose bridge.
    cage.crease(g[8][0], g[9][0], 0.22);
    cage.crease(g[9][0], g[10][0], 0.18);
    // No jawline crease: a semi-sharp crease on the row under the jaw left a
    // smear along the jaw side of every head built on the template.

    let crown_v = t3;
    let chin_v = g[3][0];
    let left_cheek_v = g[8][3];

    // Mirror +X half -> full symmetric head (`eye_l_rim` mirrors to `eye_r_rim`).
    cage.mirror_x_symmetric(&[("eye_l_rim", "eye_r_rim"), ("eye_l_margin", "eye_r_margin"), ("eye_l_tuck", "eye_r_tuck"), ("nostril_l", "nostril_r"), ("ear_l", "ear_r"), ("ear_root_l", "ear_root_r"), ("ear_rim_l", "ear_rim_r"), ("ear_slit_l", "ear_slit_r")]);

    let mut mesh = cage.finalize_subdiv("head")?;
    ensure_outward_winding(&mut mesh);

    refine_head_geometry(&mut mesh, closed, data.ball);
    sync_groups_from_parts(&mut mesh);

    // Single-island LSCM UV unwrap with seam ONLY down the back of the scalp (never on face!).
    unwrap_head_single_island(&mut mesh, closed, crown_v, chin_v, left_cheek_v)?;

    add_eyeballs(&mut mesh, data.ball)?;

    Ok(mesh)
}

/// The eye: five 8-vertex rings inside the eye window, from the orbit in: the
/// upper lid crease (and the lower lid's cheek edge), the lid fold over the
/// eyeball, the lid's front edge, the lid margin (the opening), and a tuck
/// that turns back into the socket behind the eyeball, closed by four quads
/// round a centre point. The eyeball is a separate sphere (`eyeball`).
fn add_eye_inset(cage: &mut QuadCage, g: &[[u64; COLS]; ROWS], data: &CageData) {
    let outer: [u64; 8] = [
        g[9][1],  // 0: bottom-inner (tear trough)
        g[9][2],  // 1: bottom-mid (lower orbit)
        g[9][3],  // 2: bottom-outer (malar rim)
        g[10][3], // 3: outer-mid (lateral orbit)
        g[11][3], // 4: top-outer (outer brow)
        g[11][2], // 5: top-mid (brow apex)
        g[11][1], // 6: top-inner (inner brow)
        g[10][1], // 7: inner-mid (medial wall)
    ];
    let rings: Vec<[u64; 8]> = data.eye.iter().map(|ring| ring.map(|p| cage.vert(p))).collect();
    let cap = cage.vert(data.eye_cap);
    for ring in &rings {
        cage.tag_many("eye_l_rim", ring);
    }
    // the lid margin: the opening the eyeball shows through
    cage.tag_many("eye_l_margin", &rings[3]);
    // the lids, the tuck behind the eyeball and its cap: a UV island of its
    // own, cut along the crease ring (the upper lid crease); in the head's
    // island the socket stretched its faces up to 130 times
    cage.tag_many("eye_l_tuck", &rings[0]);
    cage.tag("eye_l_rim", cap);
    // the upper lid crease, the lid's front edge and the margin
    for k in [4usize, 5, 6] {
        cage.crease(rings[0][k], rings[0][(k + 1) % 8], 0.35);
    }
    cage.crease_loop(&rings[2], true, 0.35);
    cage.crease_loop(&rings[3], true, 0.6);
    let bridge = |cage: &mut QuadCage, a: &[u64; 8], b: &[u64; 8]| {
        for i in 0..8 {
            let j = (i + 1) % 8;
            cage.quad(a[i], a[j], b[j], b[i]);
        }
    };
    bridge(cage, &outer, &rings[0]);
    for pair in rings.windows(2) {
        bridge(cage, &pair[0], &pair[1]);
    }
    let last = rings[4];
    for i in 0..4 {
        cage.quad(last[2 * i], last[2 * i + 1], last[(2 * i + 2) % 8], cap);
    }
}

/// The eyeballs: spheres in the sockets, behind the lids, each its own part and UV island.
fn add_eyeballs(mesh: &mut Mesh, ball: (V3, f64)) -> Result<(), String> {
    for (part, sign) in [("eyeball_l", 1.0), ("eyeball_r", -1.0)] {
        let (c, r) = ball;
        let sphere = eyeball([sign * c[0], c[1], c[2]], r, 8);
        let added = mesh.append(&sphere);
        mesh.add_part(part, Some("head"), &added.added_vertices, &[])?;
    }
    sync_groups_from_parts(mesh);
    Ok(())
}

/// A quad sphere (a cube's six faces, `n` by `n` quads each, pushed onto the
/// sphere), with each cube face its own square in the UV atlas.
fn eyeball(centre: V3, radius: f64, cells: u32) -> Mesh {
    let mut mesh = Mesh::new();
    // (normal, u, v) with u x v = normal, so every face winds outward
    let faces: [(V3, V3, V3); 6] = [
        ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ];
    let steps = f64::from(cells);
    let mut ids: Vec<([i32; 3], u64)> = Vec::new();
    let mut vert = |mesh: &mut Mesh, p: V3| -> u64 {
        // a cube-edge point shared by two faces is one vertex
        let key = p.map(|c| crate::retopo::geom::iround(c * 1.0e5));
        if let Some((_, id)) = ids.iter().find(|(k, _)| *k == key) {
            return *id;
        }
        let dir = unit(p).unwrap_or([0.0, 0.0, 1.0]);
        // the cornea: a clear dome over the iris, about 1 mm proud of the
        // sphere at its centre and meeting it at the limbus (35 degrees off the axis)
        let rim = 35.0_f64.to_radians().cos();
        let dome = ((dir[2] - rim) / (1.0 - rim)).max(0.0);
        let id = mesh.add_vertex(add(centre, scale(dir, radius + 0.001 * dome.sqrt() * dome)));
        ids.push((key, id));
        id
    };
    for (f, (nrm, axis_u, axis_v)) in faces.iter().enumerate() {
        let tile = crate::reference::count(f);
        let (col, row) = (tile % 3.0, (tile / 3.0).floor());
        for i in 0..cells {
            for j in 0..cells {
                let mut vs = Vec::new();
                let mut uvs = std::collections::BTreeMap::new();
                for (ci, cj) in [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)] {
                    let (fs, ft) = (f64::from(ci) / steps, f64::from(cj) / steps);
                    // equal angles across each cube face, so the quads are near square on the sphere
                    let (ta, tb) = (((2.0 * fs - 1.0) * std::f64::consts::FRAC_PI_4).tan(), ((2.0 * ft - 1.0) * std::f64::consts::FRAC_PI_4).tan());
                    let id = vert(&mut mesh, add(*nrm, add(scale(*axis_u, ta), scale(*axis_v, tb))));
                    vs.push(id);
                    uvs.insert(id, [(col + 0.95 - 0.9 * fs) / 3.0, (row + 0.05 + 0.9 * ft) / 3.0]);
                }
                let face = mesh.push_face(vs);
                mesh.model.uvs.insert(face, uvs);
            }
        }
    }
    mesh
}

/// 4 concentric U-chains (+X half -> closed 12-vert rings on mirror) + smooth 4-quad mouth slit.
fn add_mouth_inset(cage: &mut QuadCage, g: &[[u64; COLS]; ROWS], data: &CageData) {
    let outer: [u64; 7] = [
        g[5][0], // 0: mentolabial center (X=0)
        g[5][1], // 1: lower lip side
        g[5][2], // 2: lower corner / labiomandibular
        g[6][2], // 3: lateral cheek / nasolabial mid
        g[7][2], // 4: nasolabial top
        g[7][1], // 5: upper lip wing
        g[7][0], // 6: subnasale / philtrum top (X=0)
    ];
    let [r1_pos, r2_pos, r3_pos, r4_pos] = data.mouth;

    let mk = |cage: &mut QuadCage, pts: &[V3; 7]| -> [u64; 7] {
        let mut out = [0u64; 7];
        for i in 0..7 {
            out[i] = cage.vert(pts[i]);
        }
        out
    };
    let r1 = mk(cage, &r1_pos);
    let r2 = mk(cage, &r2_pos);
    let r3 = mk(cage, &r3_pos);
    let r4 = mk(cage, &r4_pos);
    // Gentle recessed mouth parting center (clean shadow line without folding >100 deg).
    let [m0, m1] = data.mouth_m.map(|p| cage.vert(p));

    cage.tag_many("lips", &r2);
    cage.tag_many("lips", &r3);
    cage.tag_many("lips", &r4);
    cage.tag_many("lips", &[m0, m1]);

    cage.crease_loop(&r4, false, 0.40);
    cage.crease_loop(&r2, false, 0.25);
    // the philtral column: a soft ridge from the cupid's bow peak up to the nose
    cage.crease(r1[5], r2[5], 0.6);
    // and the philtral groove between the columns, down the midline
    cage.crease(outer[6], r1[6], 0.5);
    cage.crease(r1[6], r2[6], 0.5);

    let bridge = |cage: &mut QuadCage, a: &[u64; 7], b: &[u64; 7]| {
        for i in 0..6 {
            cage.quad(a[i], a[i + 1], b[i + 1], b[i]);
        }
    };
    bridge(cage, &outer, &r1);
    bridge(cage, &r1, &r2);
    bridge(cage, &r2, &r3);
    bridge(cage, &r3, &r4);

    cage.quad(r4[0], r4[1], m1, m0);
    cage.quad(r4[1], r4[2], r4[3], m1);
    cage.quad(m1, r4[3], r4[4], r4[5]);
    cage.quad(m0, m1, r4[5], r4[6]);
}

/// Nostril ala wing and gently recessed underside nostril dimple (0 folds!).
fn add_nostril_inset(cage: &mut QuadCage, g: &[[u64; COLS]; ROWS], data: &CageData) {
    let outer = [g[7][0], g[7][1], g[8][1], g[8][0]];
    let rim = data.nose_rim.map(|p| cage.vert(p));
    let cav = data.nose_cav.map(|p| cage.vert(p));
    cage.tag_many("nostril_l", &cav);
    cage.tag_many("nose", &rim);
    cage.tag_many("nose", &cav);
    cage.crease_loop(&rim, true, 0.30);
    for i in 0..4 {
        let j = (i + 1) % 4;
        cage.quad(outer[i], outer[j], rim[j], rim[i]);
        cage.quad(rim[i], rim[j], cav[j], cav[i]);
    }
    cage.quad(cav[0], cav[1], cav[2], cav[3]);
}

/// The ear: a pinna that stands off the side of the head, built on the head
/// grid's 6-vertex ear hole (character's left, +X; the mirror makes the right).
///
/// Rings round the ear, 12 vertices each, from the hole outward: the root
/// collar (A), the outer helix (B, the ear's outline: 6 cm tall, top at the
/// brow line, bottom at the nose base, leaning back 15 degrees, its back edge
/// 2 cm off the skull), the helix crest (C), the scapha groove, the antihelix
/// ridge (D, with the tragus
/// and antitragus bumps), the concha wall (E) and a concha floor below the
/// skin. The hole's 6 edges join the 12-vertex collar with pentagons; the
/// subdivision makes them quads.
fn add_ear(cage: &mut QuadCage, grid: &[[u64; COLS]; ROWS], ear: &[f64; 8]) {
    let root: [u64; 6] = [
        grid[6][5], // 0: lobe front
        grid[6][6], // 1: lobe back
        grid[7][6], // 2: mid back
        grid[8][6], // 3: upper back
        grid[8][5], // 4: upper front
        grid[7][5], // 5: tragus front
    ];
    let (ear_y, ear_z) = (ear[0], ear[1]);
    let (ear_scale, tilt, standoff) = (ear[2], ear[3].to_radians(), ear[4]);
    let skull = [ear[5], ear[6], ear[7]];
    // The 12 ring directions: even 30 degree steps round the ear centre (u
    // forward, v up), in the hole's own direction round, from its first vertex.
    let root_angle: Vec<f64> = root
        .iter()
        .map(|v| {
            let p = cage.mesh.model.vertices[v];
            (p[1] - ear_y).atan2(p[2] - ear_z)
        })
        .collect();
    let turn = (root_angle[1] - root_angle[0] + PI).rem_euclid(TAU) - PI;
    let step = if turn < 0.0 { -TAU / 12.0 } else { TAU / 12.0 };
    let mut angles = [0.0f64; 12];
    let mut next_angle = root_angle[0];
    for angle in &mut angles {
        *angle = next_angle;
        next_angle += step;
    }
    let head_x = |z: f64| skull[0] + skull[1] * (z - skull[2]);
    // Lean back: the top goes behind the root.
    let place = |u: f64, v: f64, lift: f64| -> V3 {
        let (u, v) = (u * tilt.cos() - v * tilt.sin(), u * tilt.sin() + v * tilt.cos());
        let z = ear_z + u;
        [head_x(z) + lift, ear_y + v, z]
    };
    // Helix rim strength round the ear: it rolls over the top and down the
    // back (from the crus at the front top to above the lobe) and is not there
    // at the attached front or on the lobe.
    let rim = |phi: f64| {
        let deg = phi.to_degrees().rem_euclid(360.0);
        let rise = ((deg - 55.0) / 30.0).clamp(0.0, 1.0);
        let fall = ((235.0 - deg) / 25.0).clamp(0.0, 1.0);
        rise.min(fall)
    };
    // Stand-off of the outline: 2 mm on the attached front, 1.8 cm at the back,
    // 6 mm on the lobe.
    let stand = |phi: f64| {
        let back = (1.0 - phi.cos()) * 0.5;
        let lobe = (-phi.sin()).max(0.0) * (1.0 - back);
        0.002 + standoff * back.powf(1.6) + 0.004 * lobe
    };
    let bump = |phi: f64, centre_deg: f64, width_deg: f64| {
        let off = (phi.to_degrees() - centre_deg + 180.0).rem_euclid(360.0) - 180.0;
        (-(off / width_deg).powi(2)).exp()
    };
    let ring = |cage: &mut QuadCage, at: &dyn Fn(f64) -> V3| -> [u64; 12] {
        let mut out = [0u64; 12];
        for k in 0..12 {
            out[k] = cage.vert(at(angles[k]));
        }
        out
    };
    // The attachment: a thin strip along the front edge, the full height of
    // the ear, so the front is joined to the head and the back flap stands off.
    let attach = ring(cage, &|phi| {
        // on the front the attachment is the ear's edge (nothing hangs over
        // it); toward the back it moves in, under the standing flap
        let (u, v) = ear_outline(phi, ear_scale);
        let back = (1.0 - phi.cos()) * 0.5;
        place(u * (1.0 - back) + 0.004 * back, 0.72 * v, 0.002 + 0.002 * back)
    });
    let (mid, fillet) = ear_skin_rings(cage, &root, &attach, &head_x);
    let outline_at = |phi: f64, scale: f64, lift: f64| {
        let (u, v) = ear_outline(phi, ear_scale);
        place(scale * u, scale * v, lift)
    };
    let helix = ring(cage, &|phi| outline_at(phi, 0.97 * rim(phi) + 0.95 * (1.0 - rim(phi)), stand(phi) - 0.002 * rim(phi) + 0.0005 * (1.0 - rim(phi))));
    // the helix lip, rounded over three rows (one row turned the rim past 100 degrees)
    let lip = ring(cage, &|phi| outline_at(phi, 1.0 - 0.08 * (1.0 - rim(phi)), stand(phi) + 0.002 * rim(phi) + 0.0008 * (1.0 - rim(phi))));
    let crest = ring(cage, &|phi| outline_at(phi, 0.90 - 0.06 * (1.0 - rim(phi)), stand(phi) + 0.004 * rim(phi) + 0.0015 * (1.0 - rim(phi))));
    // the scapha: a groove inside the helix where the rim rolls, flat on the lobe
    let scapha_lift = |phi: f64| stand(phi) * (0.8 + 0.2 * (1.0 - rim(phi))) + 0.001 + 0.0015 * (1.0 - rim(phi));
    let scapha = ring(cage, &|phi| outline_at(phi, 0.82 - 0.06 * (1.0 - rim(phi)), scapha_lift(phi)));
    // the antihelix: a ridge up the back and over the top (`ridge`), which
    // forks at the top front (`fork`) into the superior crus (outer) and the
    // inferior crus (inner) round the fossa triangularis; then the helix crus
    // (front top), the tragus (front, over the canal) and the antitragus
    // (back, over the lobe) on its inner ring
    let ridge = |phi: f64| (((phi.to_degrees().rem_euclid(360.0) - 55.0) / 20.0).clamp(0.0, 1.0)).min(((285.0 - phi.to_degrees().rem_euclid(360.0)) / 30.0).clamp(0.0, 1.0));
    let fork = |phi: f64| bump(phi, 88.0, 22.0);
    let base = |phi: f64| 0.8 * stand(phi) + 0.001;
    let superior = ring(cage, &|phi| outline_at(phi, 0.72 - 0.06 * (1.0 - rim(phi)), (base(phi) + 0.005 * ridge(phi)).max(scapha_lift(phi) + 0.0005)));
    let fossa = ring(cage, &|phi| outline_at(phi, 0.61 - 0.05 * (1.0 - rim(phi)), base(phi) + 0.005 * ridge(phi) * (1.0 - fork(phi)) - 0.002 * fork(phi)));
    let antihelix = ring(cage, &|phi| {
        let crus = 0.003 * bump(phi, 45.0, 18.0);
        let tragus = 0.004 * bump(phi, -15.0, 22.0);
        let antitragus = 0.003 * bump(phi, 250.0, 22.0);
        let lift = (base(phi) + 0.005 * ridge(phi) + crus + tragus + antitragus).max(scapha_lift(phi) + 0.0005);
        outline_at(phi, 0.50 - 0.05 * (1.0 - rim(phi)), lift)
    });
    // the concha: a deep bowl low and forward, behind the tragus
    let concha = ring(cage, &|phi| {
        let (s, c) = phi.sin_cos();
        place(0.001 + 0.0050 * c, -0.006 + 0.0095 * s, 0.2 * stand(phi) + 0.0015 * bump(phi, -15.0, 30.0))
    });
    let floor = cage.vert(place(0.001, -0.006, -0.002));
    let free_rim: Vec<u64> = (0..12).filter(|&k| rim(angles[k]) > 0.5).map(|k| lip[k]).collect(); // a UV cut along the free helix rim opens the ear like a book
    cage.tag_many("ear_rim_l", &free_rim);
    // and a slit from the rim at the back down into the concha floor, so the
    // cup flattens (the rim cut alone left the ear stretched 2 times)
    let back_k = (0..12)
        .min_by(|&i, &j| {
            let off = |k: usize| ((angles[k].to_degrees() - 200.0 + 180.0).rem_euclid(360.0) - 180.0).abs();
            off(i).total_cmp(&off(j))
        })
        .unwrap_or(0);
    cage.tag_many("ear_slit_l", &[lip[back_k], crest[back_k], scapha[back_k], superior[back_k], fossa[back_k], antihelix[back_k], concha[back_k], floor]);
    let all: Vec<u64> = attach.iter().chain(&helix).chain(&lip).chain(&crest).chain(&scapha).chain(&superior).chain(&fossa).chain(&antihelix).chain(&concha).copied().chain([floor]).collect();
    cage.tag_many("ear_l", &all);
    ear_faces(cage, &root, &[&mid, &fillet, &attach, &helix, &lip, &crest, &scapha, &superior, &fossa, &antihelix, &concha], floor);
}

/// The ear's faces: pentagons from the 6-vertex hole to the first 12-ring
/// (the subdivision makes them quads), quads ring to ring, and a fan of quads
/// from the last ring to the floor vertex.
fn ear_faces(cage: &mut QuadCage, root: &[u64; 6], rings: &[&[u64; 12]], floor: u64) {
    let first = rings[0];
    for i in 0..6 {
        let j = (i + 1) % 6;
        cage.mesh.push_face(vec![root[i], root[j], first[(2 * j) % 12], first[2 * i + 1], first[2 * i]]);
    }
    for pair in rings.windows(2) {
        let (prev, next) = (pair[0], pair[1]);
        for k in 0..12 {
            let l = (k + 1) % 12;
            cage.quad(prev[k], prev[l], next[l], next[k]);
        }
    }
    let last = rings[rings.len() - 1];
    for i in 0..6 {
        cage.quad(last[2 * i], last[2 * i + 1], last[(2 * i + 2) % 12], floor);
    }
}

/// The helix outline in the side view, (u forward, v up) in metres from the
/// ear centre, for the direction `phi` (0 forward, 90 degrees up): broad and
/// round at the top, widest above the middle, narrowing to the lobe, the front
/// edge nearly straight where it joins the head. A question mark, not an oval.
fn ear_outline(phi: f64, ear_scale: f64) -> (f64, f64) {
    const TABLE: [(f64, f64, f64); 13] = [
        (0.0, 0.013, 0.000),
        (30.0, 0.013, 0.014),
        (60.0, 0.008, 0.029),
        (90.0, -0.003, 0.035),
        (120.0, -0.017, 0.031),
        (150.0, -0.024, 0.020),
        (180.0, -0.022, 0.005),
        (210.0, -0.013, -0.012),
        (240.0, -0.008, -0.020),
        (270.0, -0.0015, -0.026),
        (300.0, 0.0055, -0.022),
        (330.0, 0.012, -0.012),
        (360.0, 0.013, 0.000),
    ];
    let deg = phi.to_degrees().rem_euclid(360.0);
    let k = TABLE.iter().position(|t| t.0 > deg).unwrap_or(12).max(1);
    let (a, b) = (TABLE[k - 1], TABLE[k]);
    let t = (deg - a.0) / (b.0 - a.0);
    (ear_scale * (a.1 + (b.1 - a.1) * t), ear_scale * (a.2 + (b.2 - a.2) * t))
}

/// The skin between the ear hole and the ear's attachment: a ring most of the
/// way to the attachment (so the hole's corners do not pull the skin into
/// creases), and a fillet ring in the groove behind the ear (the skin turns up
/// into the back of the ear over two rows, not one).
fn ear_skin_rings(cage: &mut QuadCage, root: &[u64; 6], attach: &[u64; 12], head_x: &dyn Fn(f64) -> f64) -> ([u64; 12], [u64; 12]) {
    let mut mid = [0u64; 12];
    for k in 0..12 {
        let i = k / 2;
        let pr = cage.mesh.model.vertices[&root[i]];
        let hole = if k % 2 == 0 {
            pr
        } else {
            let qr = cage.mesh.model.vertices[&root[(i + 1) % 6]];
            [f64::midpoint(pr[0], qr[0]), f64::midpoint(pr[1], qr[1]), f64::midpoint(pr[2], qr[2])]
        };
        let pa = cage.mesh.model.vertices[&attach[k]];
        // nearer the hole at the back: there the hole reaches far behind the
        // ear, and a ring pulled forward kinked the back of the head into a band
        let toward_hole = 0.35;
        let (y, z) = (toward_hole * hole[1] + (1.0 - toward_hole) * pa[1], toward_hole * hole[2] + (1.0 - toward_hole) * pa[2]);
        mid[k] = cage.vert([head_x(z) + 0.001, y, z]);
    }
    cage.tag_many("ear_root_l", &mid);
    let mut fillet = [0u64; 12];
    for k in 0..12 {
        let pm = cage.mesh.model.vertices[&mid[k]];
        let pa = cage.mesh.model.vertices[&attach[k]];
        let (y, z) = (0.4 * pm[1] + 0.6 * pa[1], 0.4 * pm[2] + 0.6 * pa[2]);
        fillet[k] = cage.vert([head_x(z) + 0.0030, y, z]);
    }
    (mid, fillet)
}

/// Post-subdivision cleanup: exact circular 24-vert neck ring at Y = 0, exact
/// bilateral X-symmetry, and gentle Taubin smoothing on broad skin areas only.
fn refine_head_geometry(mesh: &mut Mesh, closed: bool, ball: (V3, f64)) {
    let mut locked = BTreeSet::new();
    for part_name in ["eye_l_rim", "eye_r_rim", "lips", "nose", "nostril_l", "nostril_r", "neck_ring", "ear_l", "ear_r"] {
        if let Some(part) = mesh.parts.get(part_name) {
            locked.extend(part.vertices.iter().copied());
        }
    }
    for (&id, &p) in &mesh.model.vertices {
        // The ear is locked by its parts (above). A box lock round it also took
        // skin, and the smoothed skin next to the box left a ridge (the face
        // smear, then a line forward from the top of the new ear).
        if p[0].abs() < 1e-6 || p[1] < 0.015 || (closed && p[1].abs() < 1e-4) {
            locked.insert(id);
        }
        let (c, r) = ball;
        if (p[0].abs() - c[0]).abs() < r + 0.001 && (p[1] - c[1]).abs() < r && p[2] > c[2] {
            locked.insert(id);
        }
    }
    taubin_smooth_unlocked(mesh, &locked, 30, 0.25, -0.26);

    if let Some(neck) = mesh.parts.get("neck_ring").cloned() {
        for v in neck.vertices {
            if let Some(p) = mesh.model.vertices.get_mut(&v) {
                let dx = p[0];
                let dz = p[2] - NECK_CENTER_Z;
                let r = (dx * dx + dz * dz).sqrt();
                if r > 1e-9 {
                    let s = NECK_RADIUS / r;
                    p[0] = if dx.abs() < 1e-6 { 0.0 } else { dx * s };
                    p[1] = 0.0;
                    p[2] = NECK_CENTER_Z + dz * s;
                }
            }
        }
    }
}

/// Cut a single seam along the back of the scalp (X = 0, Z < 0, NEVER on face!),
/// run LSCM `unwrap_uvs`, and orient upright with Vulkan `v = 0` at crown top.
fn unwrap_head_single_island(
    mesh: &mut Mesh,
    closed: bool,
    crown_v: u64,
    chin_v: u64,
    left_cheek_v: u64,
) -> Result<(), String> {
    let mut seam_edges: Vec<[u64; 2]> = Vec::new();
    for corners in mesh.model.faces.values() {
        let n = corners.len();
        for i in 0..n {
            let a = corners[i];
            let b = corners[(i + 1) % n];
            let pa = mesh.model.vertices[&a];
            let pb = mesh.model.vertices[&b];
            let on_midline = pa[0].abs() < 1e-5 && pb[0].abs() < 1e-5;
            let on_back = pa[2] <= 0.005 && pb[2] <= 0.005;
            let above_neck = pa[1] > 1e-4 || pb[1] > 1e-4;
            let neck_cap_slit = closed
                && pa[1] <= 1e-4
                && pb[1] <= 1e-4
                && pa[2] <= NECK_CENTER_Z + 1e-4
                && pb[2] <= NECK_CENTER_Z + 1e-4;
            if on_midline && on_back && (above_neck || neck_cap_slit) {
                seam_edges.push([a.min(b), a.max(b)]);
            }
        }
    }
    // Each ear is its own UV island, cut round its root in the skin, and cut
    // along its free helix rim: in the head island the standing ear stretched
    // its faces up to 68 times.
    for root_part in ["ear_root_l", "ear_root_r", "ear_rim_l", "ear_rim_r", "ear_slit_l", "ear_slit_r", "eye_l_tuck", "eye_r_tuck"] {
        // the part holds the ring's vertices after the subdivision (the cage
        // ring and its edge points): its edges are the ring
        let Some(ring) = mesh.parts.get(root_part).map(|p| p.vertices.clone()) else { continue };
        for corners in mesh.model.faces.values() {
            for i in 0..corners.len() {
                let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
                if ring.contains(&a) && ring.contains(&b) {
                    seam_edges.push([a.min(b), a.max(b)]);
                }
            }
        }
    }
    seam_edges.sort_unstable();
    seam_edges.dedup();
    mesh.mark_seams(&seam_edges, true)?;
    mesh.unwrap_uvs(&[])?;

    let left_p = mesh.model.vertices[&left_cheek_v];
    let right_cheek_v = mesh
        .model
        .vertices
        .iter()
        .min_by(|(_, a), (_, b)| {
            let target = [-left_p[0], left_p[1], left_p[2]];
            length(sub(**a, target)).total_cmp(&length(sub(**b, target)))
        })
        .map_or(left_cheek_v, |(&id, _)| id);

    orient_single_island_uv(mesh, crown_v, chin_v, left_cheek_v, right_cheek_v, 0.03);
    Ok(())
}

