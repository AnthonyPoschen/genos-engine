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

/// Upper head control rows (`r = 2..=14`) on the `+X` half-head in metres.
const UPPER_HEAD_GRID: [[V3; COLS]; ROWS - 2] = [
    // r = 2: upper neck / submental throat crease
    [
        [0.0000, 0.0320, 0.0440],
        [0.0220, 0.0330, 0.0380],
        [0.0400, 0.0360, 0.0200],
        [0.0480, 0.0420, -0.0060],
        [0.0508, 0.0440, -0.0207],  // temple column
        [0.0480, 0.0460, -0.0360],
        [0.0340, 0.0500, -0.0600],
        [0.0000, 0.0520, -0.0700],
    ],
    // r = 3: jawline bottom / chin bottom (menton) / skull base
    [
        [0.0000, 0.0270, 0.0800],
        [0.0190, 0.0310, 0.0720],
        [0.0380, 0.0420, 0.0520],
        [0.0540, 0.0580, 0.0220],
        [0.0610, 0.0630, 0.0024],  // temple column
        [0.0600, 0.0680, -0.0180],
        [0.0480, 0.0720, -0.0580],
        [0.0000, 0.0740, -0.0750],
    ],
    // r = 4: chin front / mandibular body & gonion / lower occiput
    [
        [0.0000, 0.0370, 0.0960],
        [0.0200, 0.0390, 0.0890],
        [0.0360, 0.0470, 0.0720],
        [0.0570, 0.0700, 0.0320],
        [0.0664, 0.0760, 0.0107],  // temple column
        [0.0670, 0.0820, -0.0120],
        [0.0560, 0.0890, -0.0620],
        [0.0000, 0.0920, -0.0840],
    ],
    // r = 5: mentolabial crease (bottom of mouth window) / hollow cheek / nape
    [
        [0.0000, 0.0520, 0.0920],
        [0.0200, 0.0540, 0.0870],
        [0.0370, 0.0640, 0.0680],
        [0.0590, 0.0830, 0.0360],
        [0.0702, 0.0885, 0.0141],  // temple column
        [0.0700, 0.0940, -0.0100],
        [0.0620, 0.1050, -0.0640],
        [0.0000, 0.1110, -0.0920],
    ],
    // r = 6: mouth line / mid cheek / lower ear / occiput
    [
        [0.0000, 0.0720, 0.0970],
        [0.0200, 0.0720, 0.0910],
        [0.0410, 0.0770, 0.0760],
        [0.0600, 0.0950, 0.0410],
        [0.0719, 0.0975, 0.0198],  // temple column
        [0.0730, 0.1000, -0.0040],
        [0.0680, 0.1180, -0.0580],
        [0.0000, 0.1320, -0.0990],
    ],
    // r = 7: subnasale (top of mouth window, nose base) / malar / mid ear / occiput peak
    [
        [0.0000, 0.0930, 0.0990],
        [0.0180, 0.0970, 0.0960],
        [0.0410, 0.0940, 0.0810],
        [0.0600, 0.1060, 0.0500],
        [0.0743, 0.1120, 0.0249],  // temple column
        [0.0750, 0.1180, -0.0030],
        [0.0710, 0.1360, -0.0580],
        [0.0000, 0.1530, -0.1000],
    ],
    // r = 8: nose tip & alar wing / cheekbone prominence / upper ear / upper occiput
    [
        [0.0000, 0.1060, 0.1210],
        [0.0160, 0.1050, 0.1020],
        [0.0400, 0.1100, 0.0860],
        [0.0600, 0.1170, 0.0600],
        [0.0759, 0.1280, 0.0317],  // temple column
        [0.0760, 0.1390, 0.0010],
        [0.0720, 0.1580, -0.0580],
        [0.0000, 0.1740, -0.0980],
    ],
    // r = 9: mid nose bridge / infraorbital rim (bottom of eye window) / zygomatic temple
    [
        [0.0000, 0.1200, 0.1100],
        [0.0120, 0.1180, 0.0980],
        [0.0320, 0.1180, 0.0910],
        [0.0570, 0.1250, 0.0670],
        [0.0744, 0.1380, 0.0390],  // temple column
        [0.0760, 0.1510, 0.0080],
        [0.0720, 0.1780, -0.0550],
        [0.0000, 0.1930, -0.0930],
    ],
    // r = 10: nasion / eye equator / lateral orbit / temple / parietal
    [
        [0.0000, 0.1350, 0.0990],
        [0.0120, 0.1310, 0.0940],
        [0.0320, 0.1320, 0.0900],
        [0.0560, 0.1340, 0.0730],
        [0.0743, 0.1490, 0.0453],  // temple column
        [0.0770, 0.1640, 0.0140],
        [0.0710, 0.1960, -0.0500],
        [0.0000, 0.2110, -0.0840],
    ],
    // r = 11: glabella / supraorbital brow ridge (top of eye window) / lateral brow
    [
        [0.0000, 0.1510, 0.1060],
        [0.0150, 0.1520, 0.1040],
        [0.0330, 0.1540, 0.1010],
        [0.0550, 0.1520, 0.0810],
        [0.0741, 0.1660, 0.0523],  // temple column
        [0.0770, 0.1800, 0.0200],
        [0.0680, 0.2120, -0.0440],
        [0.0000, 0.2250, -0.0730],
    ],
    // r = 12: mid forehead / frontal boss / upper parietal
    [
        [0.0000, 0.1770, 0.1000],
        [0.0220, 0.1770, 0.0980],
        [0.0460, 0.1780, 0.0880],
        [0.0670, 0.1820, 0.0620],
        [0.0766, 0.1905, 0.0387],  // temple column
        [0.0750, 0.1990, 0.0140],
        [0.0620, 0.2240, -0.0390],
        [0.0000, 0.2350, -0.0600],
    ],
    // r = 13: upper forehead / hairline / full parietal dome
    [
        [0.0000, 0.2030, 0.0860],
        [0.0240, 0.2030, 0.0830],
        [0.0480, 0.2050, 0.0700],
        [0.0650, 0.2100, 0.0440],
        [0.0700, 0.2145, 0.0237],  // temple column
        [0.0680, 0.2190, 0.0040],
        [0.0520, 0.2320, -0.0340],
        [0.0000, 0.2410, -0.0480],
    ],
    // r = 14: crown perimeter ring (smooth dome peaking at Y=0.246)
    [
        [0.0000, 0.2260, 0.0600],
        [0.0240, 0.2260, 0.0560],
        [0.0430, 0.2290, 0.0400],
        [0.0530, 0.2350, 0.0140],
        [0.0542, 0.2370, -0.0017],  // temple column
        [0.0500, 0.2390, -0.0160],
        [0.0340, 0.2410, -0.0340],
        [0.0000, 0.2430, -0.0340],
    ],
];

/// Coarse half-head (`+X`) control grid coordinates `[x, y, z]` in metres.
fn base_grid_positions() -> [[V3; COLS]; ROWS] {
    let neck_pt = |c: usize, y: f64, radius: f64, cz: f64| -> V3 {
        let theta = PI * crate::reference::count(c) / crate::reference::count(COLS - 1);
        let x = if c == 0 || c == COLS - 1 {
            0.0
        } else {
            radius * theta.sin()
        };
        [x, y, cz + radius * theta.cos()]
    };
    let mid_neck: [(f64, f64, f64); COLS] = [
        (0.018, 0.050, -0.014),
        (0.018, 0.050, -0.014),
        (0.018, 0.050, -0.014),
        (0.019, 0.050, -0.014),
        (0.0195, 0.0505, -0.0145),
        (0.020, 0.051, -0.015),
        (0.022, 0.052, -0.016),
        (0.024, 0.053, -0.017),
    ];
    let mut grid = [[[0.0; 3]; COLS]; ROWS];
    for c in 0..COLS {
        grid[0][c] = neck_pt(c, 0.000, NECK_RADIUS, NECK_CENTER_Z);
        let (y, rad, cz) = mid_neck[c];
        grid[1][c] = neck_pt(c, y, rad, cz);
    }
    grid[2..].copy_from_slice(&UPPER_HEAD_GRID);
    grid
}

/// Ear centre in the template frame (y, z) (the outline is `ear_outline`),
/// the backward lean, and how far the back of the helix stands
/// off the skull more than the attached front edge (about 25 degrees).
const EAR_CENTRE: [f64; 2] = [0.122, -0.029];
/// The cage outline shrinks under the subdivision: this scale keeps the ear about 6.3 cm tall.
const EAR_SCALE: f64 = 1.12;
const EAR_TILT_DEG: f64 = 11.0;
const EAR_STANDOFF: f64 = 0.021;

/// Build the clean quad head template.
pub(super) fn build(closed: bool) -> Result<Mesh, String> {
    let mut cage = QuadCage::new();
    let pos = base_grid_positions();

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
    add_eye_inset(&mut cage, &g);

    // 2. Concentric mouth & lip loops (philtrum, Cupid's bow, parting line, mentolabial).
    add_mouth_inset(&mut cage, &g);

    // 3. Nostril wing & underside cavity inset.
    add_nostril_inset(&mut cage, &g);

    // 4. The ear: helix, antihelix, tragus, concha, standing off the skull.
    add_ear(&mut cage, &g);

    // 5. Pure-quad crown cap (1x4 on +X -> 2x4 symmetric dome, smooth profile!).
    let t2 = cage.vert([0.0, 0.238, 0.036]);
    let t3 = cage.vert([0.0, 0.245, 0.014]);
    let t4 = cage.vert([0.0, 0.247, -0.006]);
    let t5 = cage.vert([0.0, 0.246, -0.022]);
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
    cage.mirror_x_symmetric(&[("eye_l_rim", "eye_r_rim"), ("ear_l", "ear_r"), ("ear_root_l", "ear_root_r"), ("ear_rim_l", "ear_rim_r"), ("ear_slit_l", "ear_slit_r")]);

    let mut mesh = cage.finalize_subdiv("head")?;
    ensure_outward_winding(&mut mesh);

    refine_head_geometry(&mut mesh, closed);
    sync_groups_from_parts(&mut mesh);

    // Single-island LSCM UV unwrap with seam ONLY down the back of the scalp (never on face!).
    unwrap_head_single_island(&mut mesh, closed, crown_v, chin_v, left_cheek_v)?;

    Ok(mesh)
}

/// 4 concentric 8-vertex rings + 4-quad spherical cornea dome inside the eye window.
fn add_eye_inset(cage: &mut QuadCage, g: &[[u64; COLS]; ROWS]) {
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
    // Ring 1: orbital hollow & upper lid crease (supratarsal fold)
    let r1_pos: [V3; 8] = [
        [0.017, 0.123, 0.091],
        [0.032, 0.122, 0.091],
        [0.047, 0.128, 0.078],
        [0.051, 0.132, 0.076],
        [0.047, 0.143, 0.084],
        [0.031, 0.144, 0.093],
        [0.017, 0.141, 0.092],
        [0.014, 0.131, 0.090],
    ];
    // Ring 2: crisp almond eyelid margin (`eye_l_rim`)
    let r2_pos: [V3; 8] = [
        [0.023, 0.127, 0.092],
        [0.032, 0.125, 0.094],
        [0.041, 0.127, 0.088],
        [0.047, 0.132, 0.082],
        [0.040, 0.137, 0.091],
        [0.031, 0.139, 0.096],
        [0.023, 0.137, 0.094],
        [0.017, 0.130, 0.090],
    ];
    // Ring 3: inner eyelid waterline (thickness step wrapping smoothly to eyeball)
    let r3_pos: [V3; 8] = [
        [0.024, 0.128, 0.091],
        [0.032, 0.127, 0.092],
        [0.040, 0.128, 0.088],
        [0.044, 0.132, 0.083],
        [0.039, 0.136, 0.090],
        [0.031, 0.137, 0.093],
        [0.024, 0.136, 0.091],
        [0.019, 0.130, 0.089],
    ];
    // Ring 4: eyeball sclera/iris perimeter seated neatly on eyeball sphere (R=0.012)
    let eye_c: V3 = [0.032, 0.132, 0.082];
    let eye_r = 0.012;
    let project_ball = |p: V3| -> V3 {
        let d = sub(p, eye_c);
        add(eye_c, scale(unit(d).unwrap_or([0.0, 0.0, 1.0]), eye_r))
    };
    let r4_pos: [V3; 8] = [
        project_ball([0.026, 0.129, 0.092]),
        project_ball([0.032, 0.128, 0.093]),
        project_ball([0.038, 0.129, 0.091]),
        project_ball([0.041, 0.132, 0.089]),
        project_ball([0.038, 0.135, 0.091]),
        project_ball([0.032, 0.136, 0.093]),
        project_ball([0.026, 0.135, 0.092]),
        project_ball([0.023, 0.131, 0.090]),
    ];

    let mk = |cage: &mut QuadCage, pts: &[V3; 8]| -> [u64; 8] {
        let mut out = [0u64; 8];
        for i in 0..8 {
            out[i] = cage.vert(pts[i]);
        }
        out
    };
    let r1 = mk(cage, &r1_pos);
    let r2 = mk(cage, &r2_pos);
    let r3 = mk(cage, &r3_pos);
    let r4 = mk(cage, &r4_pos);
    let pupil = cage.vert(project_ball([0.032, 0.132, 0.095]));

    cage.tag_many("eye_l_rim", &r1);
    cage.tag_many("eye_l_rim", &r2);
    cage.tag_many("eye_l_rim", &r3);

    cage.crease_loop(&r2, true, 0.50);
    cage.crease_loop(&r3, true, 0.30);
    cage.crease(r1[4], r1[5], 0.28);
    cage.crease(r1[5], r1[6], 0.28);

    let bridge = |cage: &mut QuadCage, a: &[u64; 8], b: &[u64; 8]| {
        for i in 0..8 {
            let j = (i + 1) % 8;
            cage.quad(a[i], a[j], b[j], b[i]);
        }
    };
    bridge(cage, &outer, &r1);
    bridge(cage, &r1, &r2);
    bridge(cage, &r2, &r3);
    bridge(cage, &r3, &r4);

    cage.quad(r4[0], r4[1], r4[2], pupil);
    cage.quad(r4[2], r4[3], r4[4], pupil);
    cage.quad(r4[4], r4[5], r4[6], pupil);
    cage.quad(r4[6], r4[7], r4[0], pupil);
}

/// 4 concentric U-chains (+X half -> closed 12-vert rings on mirror) + smooth 4-quad mouth slit.
fn add_mouth_inset(cage: &mut QuadCage, g: &[[u64; COLS]; ROWS]) {
    let outer: [u64; 7] = [
        g[5][0], // 0: mentolabial center (X=0)
        g[5][1], // 1: lower lip side
        g[5][2], // 2: lower corner / labiomandibular
        g[6][2], // 3: lateral cheek / nasolabial mid
        g[7][2], // 4: nasolabial top
        g[7][1], // 5: upper lip wing
        g[7][0], // 6: subnasale / philtrum top (X=0)
    ];
    // Ring 1: perioral / philtrum & mentolabial contour
    let r1_pos: [V3; 7] = [
        [0.000, 0.056, 0.095],
        [0.015, 0.058, 0.092],
        [0.030, 0.064, 0.082],
        [0.034, 0.072, 0.080],
        [0.030, 0.082, 0.083],
        [0.014, 0.087, 0.096],
        [0.000, 0.088, 0.098],
    ];
    // Ring 2: vermilion border (Cupid's bow peak at idx 5, subtle tubercle dip at idx 6)
    let r2_pos: [V3; 7] = [
        [0.000, 0.061, 0.099],
        [0.012, 0.063, 0.096],
        [0.022, 0.068, 0.088],
        [0.027, 0.072, 0.084],
        [0.021, 0.077, 0.090],
        [0.009, 0.081, 0.101],
        [0.000, 0.079, 0.101],
    ];
    // Ring 3: fuller upper & lower lip roll
    let r3_pos: [V3; 7] = [
        [0.000, 0.065, 0.1025],
        [0.011, 0.066, 0.0995],
        [0.020, 0.070, 0.090],
        [0.026, 0.072, 0.084],
        [0.019, 0.076, 0.093],
        [0.009, 0.0785, 0.1045],
        [0.000, 0.0775, 0.1045],
    ];
    // Ring 4: crisp lip parting crease (smooth dihedral < 85 deg -> 0 folds!)
    let r4_pos: [V3; 7] = [
        [0.000, 0.070, 0.099],
        [0.010, 0.070, 0.096],
        [0.018, 0.071, 0.089],
        [0.024, 0.072, 0.084],
        [0.018, 0.073, 0.089],
        [0.010, 0.074, 0.097],
        [0.000, 0.074, 0.099],
    ];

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
    let m0 = cage.vert([0.000, 0.072, 0.097]);
    let m1 = cage.vert([0.012, 0.072, 0.094]);

    cage.tag_many("lips", &r2);
    cage.tag_many("lips", &r3);
    cage.tag_many("lips", &r4);
    cage.tag_many("lips", &[m0, m1]);

    cage.crease_loop(&r4, false, 0.40);
    cage.crease_loop(&r2, false, 0.25);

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
fn add_nostril_inset(cage: &mut QuadCage, g: &[[u64; COLS]; ROWS]) {
    let outer = [g[7][0], g[7][1], g[8][1], g[8][0]];
    // Ring 1: subtle sculpted alar wing & columella base
    let rim = [
        cage.vert([0.004, 0.095, 0.104]), // inner-bottom (columella)
        cage.vert([0.016, 0.097, 0.102]), // outer-bottom (alar base)
        cage.vert([0.015, 0.103, 0.108]), // outer-top (alar arch)
        cage.vert([0.004, 0.103, 0.115]), // inner-top (tip underside)
    ];
    // Gently recessed nostril underside (smooth slope -> crisp AO without >100 deg fold)
    let cav = [
        cage.vert([0.006, 0.097, 0.105]),
        cage.vert([0.012, 0.098, 0.103]),
        cage.vert([0.011, 0.101, 0.106]),
        cage.vert([0.006, 0.100, 0.110]),
    ];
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
fn add_ear(cage: &mut QuadCage, grid: &[[u64; COLS]; ROWS]) {
    let root: [u64; 6] = [
        grid[6][5], // 0: lobe front
        grid[6][6], // 1: lobe back
        grid[7][6], // 2: mid back
        grid[8][6], // 3: upper back
        grid[8][5], // 4: upper front
        grid[7][5], // 5: tragus front
    ];
    let (ear_y, ear_z) = (EAR_CENTRE[0], EAR_CENTRE[1]);
    let tilt = EAR_TILT_DEG.to_radians();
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
    let head_x = |z: f64| 0.0745 + 0.08 * (z + 0.03);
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
        0.002 + EAR_STANDOFF * back.powf(1.6) + 0.004 * lobe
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
        let (u, v) = ear_outline(phi);
        let back = (1.0 - phi.cos()) * 0.5;
        place(u * (1.0 - back) + 0.004 * back, 0.72 * v, 0.002 + 0.002 * back)
    });
    let (mid, fillet) = ear_skin_rings(cage, &root, &attach);
    let outline_at = |phi: f64, scale: f64, lift: f64| {
        let (u, v) = ear_outline(phi);
        place(scale * u, scale * v, lift)
    };
    let helix = ring(cage, &|phi| outline_at(phi, 0.97 * rim(phi) + 0.95 * (1.0 - rim(phi)), stand(phi) - 0.002 * rim(phi) + 0.0005 * (1.0 - rim(phi))));
    // the helix lip, rounded over three rows (one row turned the rim past 100 degrees)
    let lip = ring(cage, &|phi| outline_at(phi, 1.0 - 0.08 * (1.0 - rim(phi)), stand(phi) + 0.002 * rim(phi) + 0.0008 * (1.0 - rim(phi))));
    let crest = ring(cage, &|phi| outline_at(phi, 0.90 - 0.06 * (1.0 - rim(phi)), stand(phi) + 0.004 * rim(phi) + 0.0015 * (1.0 - rim(phi))));
    // the scapha: a groove inside the helix where the rim rolls, flat on the lobe
    let scapha_lift = |phi: f64| stand(phi) * (0.8 + 0.2 * (1.0 - rim(phi))) + 0.001 + 0.0015 * (1.0 - rim(phi));
    let scapha = ring(cage, &|phi| outline_at(phi, 0.74, scapha_lift(phi)));
    // the antihelix ridge, with the helix crus (front top), the tragus (front,
    // over the canal) and the antitragus (back, over the lobe)
    let antihelix = ring(cage, &|phi| {
        let crus = 0.003 * bump(phi, 45.0, 18.0);
        let tragus = 0.004 * bump(phi, -15.0, 22.0);
        let antitragus = 0.003 * bump(phi, 250.0, 22.0);
        // the ridge runs up the back and over the top only; in front of the
        // concha (between the tragus and the crus) there is no ridge
        let deg = phi.to_degrees().rem_euclid(360.0);
        let ridge = (((deg - 60.0) / 30.0).clamp(0.0, 1.0)).min(((280.0 - deg) / 30.0).clamp(0.0, 1.0));
        // never under the scapha: the surface rises from the rim to the ridge, then drops into the concha
        let lift = (0.8 * stand(phi) + 0.001 + 0.003 * ridge + crus + tragus + antitragus).max(scapha_lift(phi) + 0.0005);
        outline_at(phi, 0.56, lift)
    });
    // the concha: a deep bowl low and forward, behind the tragus
    let concha = ring(cage, &|phi| {
        let (s, c) = phi.sin_cos();
        place(0.001 + 0.0050 * c, -0.006 + 0.0095 * s, 0.2 * stand(phi) + 0.0015 * bump(phi, -15.0, 30.0))
    });
    let floor = cage.vert(place(0.001, -0.006, -0.002));
    // the free helix rim: a UV cut along it opens the ear like a book
    let free_rim: Vec<u64> = (0..12).filter(|&k| rim(angles[k]) > 0.5).map(|k| lip[k]).collect();
    cage.tag_many("ear_rim_l", &free_rim);
    // and a slit from the rim at the back down into the concha floor, so the
    // cup flattens (the rim cut alone left the ear stretched 2 times)
    let back_k = (0..12)
        .min_by(|&i, &j| {
            let off = |k: usize| ((angles[k].to_degrees() - 200.0 + 180.0).rem_euclid(360.0) - 180.0).abs();
            off(i).total_cmp(&off(j))
        })
        .unwrap_or(0);
    cage.tag_many("ear_slit_l", &[lip[back_k], crest[back_k], scapha[back_k], antihelix[back_k], concha[back_k], floor]);
    let all: Vec<u64> = attach.iter().chain(&helix).chain(&lip).chain(&crest).chain(&scapha).chain(&antihelix).chain(&concha).copied().chain([floor]).collect();
    cage.tag_many("ear_l", &all);
    ear_faces(cage, &root, &[&mid, &fillet, &attach, &helix, &lip, &crest, &scapha, &antihelix, &concha], floor);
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
fn ear_outline(phi: f64) -> (f64, f64) {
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
    (EAR_SCALE * (a.1 + (b.1 - a.1) * t), EAR_SCALE * (a.2 + (b.2 - a.2) * t))
}

/// The skin between the ear hole and the ear's attachment: a ring most of the
/// way to the attachment (so the hole's corners do not pull the skin into
/// creases), and a fillet ring in the groove behind the ear (the skin turns up
/// into the back of the ear over two rows, not one).
fn ear_skin_rings(cage: &mut QuadCage, root: &[u64; 6], attach: &[u64; 12]) -> ([u64; 12], [u64; 12]) {
    let head_x = |z: f64| 0.0745 + 0.08 * (z + 0.03);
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
fn refine_head_geometry(mesh: &mut Mesh, closed: bool) {
    let mut locked = BTreeSet::new();
    for part_name in ["eye_l_rim", "eye_r_rim", "lips", "nose", "neck_ring", "ear_l", "ear_r"] {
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
        if (p[0].abs() - 0.032).abs() < 0.013
            && (p[1] - 0.132).abs() < 0.011
            && p[2] > 0.078
        {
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
    for root_part in ["ear_root_l", "ear_root_r", "ear_rim_l", "ear_rim_r", "ear_slit_l", "ear_slit_r"] {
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
