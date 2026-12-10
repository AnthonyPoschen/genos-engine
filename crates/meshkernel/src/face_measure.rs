//! Face measures: the landmarks, sizes, depths and angles of a human head, in
//! the head template's frame (metres; `+Y` up, `+Z` forward, `X = 0` the
//! midline, the character's left at `+X`), compared with published adult male
//! norms and the primary reference photographs (`assets/source/head/`).
//!
//! The probes read the surface, not the cage: the mesh is subdivided once
//! more, the midline profile is the chain of `X = 0` edges, and depths come
//! from rays cast from the front (`-Z`) and the side (`-X`). Every number is
//! in millimetres or degrees. A measure that cannot be found is missing from
//! the map, and its check then fails.

use std::collections::{BTreeMap, BTreeSet};

use crate::Mesh;

type V3 = [f64; 3];

/// Parts that are not skin: the eyeballs and the ears are judged on their own.
const NOT_SKIN: [&str; 4] = ["eyeball_l", "eyeball_r", "ear_l", "ear_r"];

/// One gate: a measure's name, its allowed range, and where the range comes from.
pub struct Norm {
    pub name: &'static str,
    pub min: f64,
    pub max: f64,
    pub source: &'static str,
}

const fn norm(name: &'static str, min: f64, max: f64, source: &'static str) -> Norm {
    Norm { name, min, max, source }
}

/// The adult male norms (mm and degrees). Sources are in
/// `assets/source/head/MEASUREMENTS.md`.
pub const NORMS: &[Norm] = &[
    // proportions (ANSUR II men 1.76 to 1.80 m; Farkas North American White men)
    norm("face_height_n_gn", 114.0, 130.0, "Farkas n-gn 121.3 +-6.8; ANSUR II menton-sellion 123.1"),
    norm("upper_face_n_sto", 69.0, 80.0, "Farkas n-sto 74.0 +-4.2"),
    norm("nose_length_n_sn", 48.0, 58.0, "Farkas n-sn 53.0 +-3.5"),
    norm("upper_lip_sn_sto", 18.5, 25.0, "Farkas sn-sto 21.8 +-2.0"),
    norm("chin_height_sto_gn", 44.0, 57.0, "Farkas sn-gn 71.9 less sn-sto 21.8"),
    norm("vertex_to_tragion", 125.0, 139.0, "ANSUR II tragion-top of head 131.9 +-6.2"),
    norm("head_length", 192.0, 208.0, "ANSUR II head length 200.4 +-7.0"),
    norm("head_breadth", 148.0, 161.0, "ANSUR II head breadth 154.5 +-5.5"),
    norm("bizygomatic", 136.0, 150.0, "ANSUR II bizygomatic breadth 142.9 +-6.2"),
    norm("interpupillary", 60.0, 68.5, "ANSUR II interpupillary breadth 64.3 +-3.4"),
    norm("intercanthal_en_en", 29.0, 37.0, "Farkas en-en 32.9 +-2.7"),
    norm("biocular_ex_ex", 84.0, 95.0, "Farkas ex-ex 89.4 +-3.6"),
    norm("fissure_height", 8.0, 12.5, "Farkas ps-pi about 10; photo"),
    norm("nose_width_al_al", 31.0, 39.0, "Farkas al-al 34.7 +-2.6"),
    norm("mouth_width_ch_ch", 48.0, 59.0, "Farkas ch-ch 53.3 +-3.3"),
    norm("upper_vermilion", 6.0, 11.5, "Farkas ls-sto 8.9 +-1.5"),
    norm("lower_vermilion", 7.0, 13.5, "Farkas sto-li 10.4 +-1.9"),
    norm("ear_length", 58.0, 70.0, "ANSUR II ear length 64.4 +-4.5"),
    norm("ear_breadth", 31.0, 41.0, "ANSUR II ear breadth 36.2 +-3.0"),
    norm("ear_protrusion", 17.0, 29.0, "ANSUR II ear protrusion 23.3 +-3.0"),
    // depths (soft-tissue profile norms and the primary photograph)
    norm("glabella_ahead_of_cornea", 13.0, 24.0, "photo 18; Hertel exophthalmometry 16 +-2 from the lateral rim"),
    norm("sellion_ahead_of_cornea", 8.0, 18.0, "photo 13"),
    norm("brow_ahead_of_cornea", 5.0, 15.0, "photo; the eye sits under the brow"),
    norm("cheek_vector", -3.0, 8.0, "Jelks positive vector: the malar soft tissue is not behind the cornea"),
    norm("nasal_tip_protrusion", 16.0, 24.0, "Farkas sn-prn about 20; photo 17"),
    norm("nasofrontal_angle", 115.0, 145.0, "Powell and Humphreys 115 to 130; primary photo 141"),
    norm("nasolabial_angle", 88.0, 120.0, "Farkas 98.9 +-8; primary photo about 115 (columella tangent 4 mm from sn)"),
    norm("upper_lip_to_e_line", 1.0, 8.0, "Ricketts upper lip 4 +-2 mm behind the E-line"),
    norm("lower_lip_to_e_line", -1.0, 6.0, "Ricketts lower lip 2 +-2 mm behind the E-line"),
    norm("mentolabial_depth", 2.0, 8.0, "Legan and Burstone 4 +-2"),
    norm("philtrum_depth", 0.4, 3.0, "a philtral groove between two columns"),
    norm("temple_hollow", 0.8, 6.0, "a hollow behind the lateral orbital rim, above the zygomatic arch (Asaro temple plane)"),
    norm("alar_groove_depth", 1.3, 5.0, "the ala meets the cheek in an alar-facial groove (2.5 mm second difference; the old nose with no ala gave 0.93)"),
    norm("nostril_facing_down", 0.55, 1.0, "the nostrils open down, not forward"),
    norm("upper_lid_sulcus", 0.8, 5.0, "an upper lid crease between the lid over the eyeball and the brow"),
    norm("upper_lid_cover", 3.0, 6.5, "the upper lid covers 1 to 2 mm of the iris (iris radius 5.9)"),
    norm("lower_lid_cover", 4.0, 7.5, "the lower lid sits at the bottom of the iris"),
    norm("eyeball_radius", 11.3, 12.7, "adult globe 24 mm across"),
    norm("side_outline_mean", 0.0, 2.0, "primary side photo, profile g to gn, aligned on n and gn"),
    norm("front_outline_mean", 0.0, 3.0, "primary front photo, cheek and jaw outline (heights by pupil to chin, widths by interpupillary)"),
    norm("front_outline_max", 0.0, 6.0, "primary front photo, cheek and jaw outline (heights by pupil to chin, widths by interpupillary)"),
    norm("ear_scapha_ridges", 0.5, 1.0, "share of back and top directions with helix and antihelix ridges"),
    norm("ear_fork_ridges", 1.0, 20.0, "top directions with three ridges: the antihelix's two crura and the helix"),
    norm("ear_concha_depth", 7.0, 20.0, "concha floor under the antihelix ridge"),
];

/// Triangles of the mesh seen along one axis, binned on the other two.
struct Caster {
    tris: Vec<([V3; 3], u8)>,
    bins: BTreeMap<(i64, i64), Vec<usize>>,
    /// (a, b, depth) axes: front is (x, y, z), side is (z, y, x).
    axes: [usize; 3],
}

const BIN: f64 = 0.004;

fn bin_of(v: f64) -> i64 {
    i64::from(crate::retopo::geom::ifloor(v / BIN))
}

impl Caster {
    /// `kind`: 0 skin, 1 eyeball, 2 ear.
    fn new(mesh: &Mesh, axes: [usize; 3], keep: &dyn Fn(u8) -> bool) -> Self {
        let mut kind_of: BTreeMap<u64, u8> = BTreeMap::new();
        for (name, k) in [("eyeball_l", 1u8), ("eyeball_r", 1), ("ear_l", 2), ("ear_r", 2)] {
            if let Some(p) = mesh.parts.get(name) {
                for v in &p.vertices {
                    kind_of.insert(*v, k);
                }
            }
        }
        let mut tris = Vec::new();
        let mut bins: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
        for corners in mesh.model.faces.values() {
            let kind = corners.iter().map(|v| kind_of.get(v).copied().unwrap_or(0)).min().unwrap_or(0);
            if !keep(kind) || corners.len() < 3 {
                continue;
            }
            let p: Vec<V3> = corners.iter().filter_map(|v| mesh.model.vertices.get(v).copied()).collect();
            for i in 1..p.len().saturating_sub(1) {
                let t = [p[0], p[i], p[i + 1]];
                let (a0, a1) = (t.iter().map(|q| q[axes[0]]).fold(f64::MAX, f64::min), t.iter().map(|q| q[axes[0]]).fold(f64::MIN, f64::max));
                let (b0, b1) = (t.iter().map(|q| q[axes[1]]).fold(f64::MAX, f64::min), t.iter().map(|q| q[axes[1]]).fold(f64::MIN, f64::max));
                let id = tris.len();
                tris.push((t, kind));
                for ia in bin_of(a0)..=bin_of(a1) {
                    for ib in bin_of(b0)..=bin_of(b1) {
                        bins.entry((ia, ib)).or_default().push(id);
                    }
                }
            }
        }
        Self { tris, bins, axes }
    }

    /// The largest depth where the line at `(a, b)` meets the surface, and the kind it hit.
    fn cast(&self, a: f64, b: f64) -> Option<(f64, u8)> {
        let list = self.bins.get(&(bin_of(a), bin_of(b)))?;
        let [ia, ib, id] = self.axes;
        let mut best: Option<(f64, u8)> = None;
        for &t in list {
            let (tri, kind) = &self.tris[t];
            let (p0, p1, p2) = ([tri[0][ia], tri[0][ib]], [tri[1][ia], tri[1][ib]], [tri[2][ia], tri[2][ib]]);
            let det = (p1[0] - p0[0]) * (p2[1] - p0[1]) - (p2[0] - p0[0]) * (p1[1] - p0[1]);
            if det.abs() < 1e-14 {
                continue;
            }
            let bu = ((a - p0[0]) * (p2[1] - p0[1]) - (p2[0] - p0[0]) * (b - p0[1])) / det;
            let bv = ((p1[0] - p0[0]) * (b - p0[1]) - (a - p0[0]) * (p1[1] - p0[1])) / det;
            if bu < -1e-9 || bv < -1e-9 || bu + bv > 1.0 + 1e-9 {
                continue;
            }
            let d = tri[0][id] + bu * (tri[1][id] - tri[0][id]) + bv * (tri[2][id] - tri[0][id]);
            if best.is_none_or(|(bd, _)| d > bd) {
                best = Some((d, *kind));
            }
        }
        best
    }
}

fn mm(v: f64) -> f64 {
    v * 1000.0
}

fn steps(from: f64, to: f64, step: f64) -> Vec<f64> {
    let mut out = Vec::new();
    let mut v = from;
    while v <= to + 1e-12 {
        out.push(v);
        v += step;
    }
    out
}

/// The `X = 0` profile from the top of the head down the face (`front`) and
/// down the back (`back`), as `(y, z)` points.
fn midline(mesh: &Mesh, skin: &BTreeSet<u64>) -> (Vec<[f64; 2]>, Vec<[f64; 2]>) {
    let on = |v: &u64| skin.contains(v) && mesh.model.vertices.get(v).is_some_and(|p| p[0].abs() < 1e-5);
    let mut adj: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    for c in mesh.model.faces.values() {
        for i in 0..c.len() {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            if on(&a) && on(&b) {
                adj.entry(a).or_default().insert(b);
                adj.entry(b).or_default().insert(a);
            }
        }
    }
    let pos = |v: u64| mesh.model.vertices.get(&v).copied().unwrap_or([0.0; 3]);
    let Some(top) = adj.keys().copied().max_by(|a, b| pos(*a)[1].total_cmp(&pos(*b)[1])) else {
        return (Vec::new(), Vec::new());
    };
    let walk = |first: u64| -> Vec<[f64; 2]> {
        let mut out = vec![[pos(top)[1], pos(top)[2]]];
        let (mut prev, mut at) = (top, first);
        let mut seen = BTreeSet::from([top]);
        while seen.insert(at) && pos(at)[1] > -0.02 {
            out.push([pos(at)[1], pos(at)[2]]);
            let Some(next) = adj.get(&at).and_then(|n| n.iter().copied().find(|x| *x != prev && !seen.contains(x))) else { break };
            prev = at;
            at = next;
        }
        out
    };
    let starts: Vec<u64> = adj.get(&top).map_or_default(|n| n.iter().copied().collect());
    let mut chains: Vec<Vec<[f64; 2]>> = starts.into_iter().map(walk).collect();
    chains.sort_by(|a, b| {
        let za = a.get(3).map_or(0.0, |p| p[1]);
        let zb = b.get(3).map_or(0.0, |p| p[1]);
        zb.total_cmp(&za)
    });
    let front = chains.first().cloned().unwrap_or_default();
    let back = chains.get(1).cloned().unwrap_or_default();
    (front, back)
}

/// Index of the next extreme of `z` after `from` (a maximum when `want_max`),
/// once the profile turns back from it by more than `h`.
fn next_extreme(p: &[[f64; 2]], from: usize, want_max: bool, h: f64) -> Option<usize> {
    let sign = if want_max { 1.0 } else { -1.0 };
    let mut best = from;
    for i in from..p.len() {
        if sign * (p[i][1] - p[best][1]) > 0.0 {
            best = i;
        } else if sign * (p[best][1] - p[i][1]) > h {
            return Some(best);
        }
    }
    None
}

fn angle_at(a: [f64; 2], at: [f64; 2], b: [f64; 2]) -> f64 {
    let (u, w) = ([a[0] - at[0], a[1] - at[1]], [b[0] - at[0], b[1] - at[1]]);
    let cosine = (u[0] * w[0] + u[1] * w[1]) / ((u[0].hypot(u[1])) * (w[0].hypot(w[1]))).max(1e-15);
    cosine.clamp(-1.0, 1.0).acos().to_degrees()
}

/// Signed distance of `p` behind the line from `a` to `b` in the profile
/// (`(y, z)` points): positive when `p` is behind (smaller `z` side).
fn behind_line(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    let (dy, dz) = (b[0] - a[0], b[1] - a[1]);
    let len = dy.hypot(dz).max(1e-15);
    // normal pointing forward (+z) for a line running down the face
    let (ny, nz) = (dz / len, -dy / len);
    let (ny, nz) = if nz < 0.0 { (-ny, -nz) } else { (ny, nz) };
    -((p[0] - a[0]) * ny + (p[1] - a[1]) * nz)
}

/// Named landmarks of the front profile, as indices into it.
pub struct Profile {
    pub points: Vec<[f64; 2]>,
    pub marks: BTreeMap<&'static str, usize>,
}

/// Find the profile landmarks on a front profile given top-down as `(y, z)`.
#[must_use]
pub fn profile_landmarks(front: &[[f64; 2]]) -> Profile {
    Profile { points: front.to_vec(), marks: profile_landmarks_from(front, 0.03) }
}

fn profile_landmarks_from(front: &[[f64; 2]], min_y: f64) -> BTreeMap<&'static str, usize> {
    let mut marks = BTreeMap::new();
    let top = front.first().map_or(0.0, |p| p[0]);
    let h = 0.0003;
    let prn = (0..front.len()).filter(|&i| front[i][0] > min_y && front[i][0] < top - 0.05).max_by(|a, b| front[*a][1].total_cmp(&front[*b][1]));
    if let Some(prn) = prn {
        marks.insert("prn", prn);
        let g = (0..prn).filter(|&i| front[i][0] <= front[prn][0] + 0.08 && front[i][0] >= front[prn][0] + 0.025).max_by(|a, b| front[*a][1].total_cmp(&front[*b][1]));
        if let Some(g) = g {
            marks.insert("g", g);
            if let Some(n) = (g..=prn).min_by(|a, b| front[*a][1].total_cmp(&front[*b][1])) {
                marks.insert("n", n);
            }
        }
        let mut at = prn;
        for (name, want_max) in [("sn", false), ("ls", true), ("sto", false), ("li", true), ("sm", false), ("pg", true)] {
            match next_extreme(front, at, want_max, h) {
                Some(i) => {
                    marks.insert(name, i);
                    at = i;
                }
                None => break,
            }
        }
        if let Some(&pg) = marks.get("pg") {
            let gn = (pg..front.len()).take_while(|&i| front[i][0] > front[pg][0] - 0.05).max_by(|a, b| (front[*a][1] - front[*a][0]).total_cmp(&(front[*b][1] - front[*b][0])));
            if let Some(gn) = gn {
                marks.insert("gn", gn);
                // the neck point 3.5 cm under the chin, then the deepest point
                // of the outline between the chin and it (the cervical point)
                if let Some(neck) = (gn..front.len()).find(|&i| front[i][0] < front[gn][0] - 0.035) {
                    marks.insert("neck", neck);
                    let c = (gn..=neck).max_by(|a, b| behind_line(front[gn], front[neck], front[*a]).total_cmp(&behind_line(front[gn], front[neck], front[*b])));
                    if let Some(c) = c {
                        marks.insert("c", c);
                    }
                }
            }
        }
    }
    marks
}

/// Profile measures (mm, degrees) from the landmarks of one front profile.
#[must_use]
pub fn profile_measures(p: &Profile) -> BTreeMap<&'static str, f64> {
    let mut out = BTreeMap::new();
    let at = |n: &str| p.marks.get(n).map(|i| p.points[*i]);
    let dist = |a: [f64; 2], b: [f64; 2]| mm((a[0] - b[0]).hypot(a[1] - b[1]));
    if let (Some(n), Some(gn)) = (at("n"), at("gn")) {
        out.insert("face_height_n_gn", dist(n, gn));
    }
    if let (Some(n), Some(sto)) = (at("n"), at("sto")) {
        out.insert("upper_face_n_sto", dist(n, sto));
    }
    if let (Some(n), Some(sn)) = (at("n"), at("sn")) {
        out.insert("nose_length_n_sn", dist(n, sn));
    }
    if let (Some(sn), Some(sto)) = (at("sn"), at("sto")) {
        out.insert("upper_lip_sn_sto", mm(sn[0] - sto[0]));
    }
    if let (Some(sto), Some(gn)) = (at("sto"), at("gn")) {
        out.insert("chin_height_sto_gn", dist(sto, gn));
    }
    if let (Some(ls), Some(sto), Some(li)) = (at("ls"), at("sto"), at("li")) {
        out.insert("upper_vermilion", mm(ls[0] - sto[0]));
        out.insert("lower_vermilion", mm(sto[0] - li[0]));
    }
    if let (Some(prn), Some(sn)) = (at("prn"), at("sn")) {
        out.insert("nasal_tip_protrusion", mm(prn[1] - sn[1]));
    }
    if let (Some(g), Some(n), Some(prn)) = (at("g"), at("n"), at("prn")) {
        // the dorsum tangent: the point a third of the way from n to prn
        let (ni, pi) = (p.marks["n"], p.marks["prn"]);
        let k = ni + (pi - ni) / 3;
        out.insert("nasofrontal_angle", angle_at(g, n, p.points[k.max(ni + 1).min(pi)]));
        let _ = prn;
    }
    if let (Some(&prn), Some(&sn), Some(ls)) = (p.marks.get("prn"), p.marks.get("sn"), at("ls")) {
        // the columella tangent: from sn toward the tip, 4 mm along
        let s = p.points[sn];
        let col = (prn..sn).rev().find(|&i| dist(p.points[i], s) >= 4.0).map_or(p.points[prn], |i| p.points[i]);
        out.insert("nasolabial_angle", angle_at(col, s, ls));
    }
    if let (Some(prn), Some(pg), Some(ls), Some(li)) = (at("prn"), at("pg"), at("ls"), at("li")) {
        out.insert("upper_lip_to_e_line", mm(behind_line(prn, pg, ls)));
        out.insert("lower_lip_to_e_line", mm(behind_line(prn, pg, li)));
    }
    if let (Some(li), Some(sm), Some(pg)) = (at("li"), at("sm"), at("pg")) {
        out.insert("mentolabial_depth", mm(behind_line(li, pg, sm)));
    }
    if let (Some(gn), Some(c), Some(neck)) = (at("gn"), at("c"), at("neck")) {
        out.insert("cervicomental_angle", angle_at(gn, c, neck));
    }
    out
}

/// Everything measured on one head (template frame).
pub struct Measured {
    /// Per-row detail of the outline scores, for a person to read.
    pub notes: Vec<String>,
    pub values: BTreeMap<&'static str, f64>,
    pub profile: Profile,
    /// Points in the template frame (m) of the landmarks used.
    pub points: BTreeMap<&'static str, V3>,
}

/// Measure a head in the template frame. `mesh` is subdivided once first.
///
/// # Errors
/// The subdivision fails (the mesh has no faces).
pub fn measure(head: &Mesh) -> Result<Measured, String> {
    measure_with(head, None)
}

/// The primary photographs' outlines: the side profile as photo pixels
/// `(row, col)` with the face looking toward `+col`, and the front outline of
/// the lower face as `(v, u)`: `v` a fraction of the pupil-to-chin height,
/// `u` (the half-width) a fraction of the interpupillary breadth.
pub struct Photos {
    pub side: Vec<[f64; 2]>,
    pub front: Vec<[f64; 2]>,
}

impl Photos {
    /// Read the two CSV files (`row,col` and `v,u`; `#` lines and the header are skipped).
    ///
    /// # Errors
    /// A file has too few points to score against.
    pub fn parse(side_csv: &str, front_csv: &str) -> Result<Self, String> {
        let rows = |t: &str| -> Vec<[f64; 2]> {
            t.lines()
                .filter(|l| !l.starts_with('#'))
                .filter_map(|l| {
                    let mut it = l.split(',').map(|v| v.trim().parse::<f64>());
                    match (it.next(), it.next()) {
                        (Some(Ok(a)), Some(Ok(b))) => Some([a, b]),
                        _ => None,
                    }
                })
                .collect()
        };
        let (side, front) = (rows(side_csv), rows(front_csv));
        if side.len() < 50 || front.len() < 4 {
            return Err("photo outlines: too few points".into());
        }
        Ok(Self { side, front })
    }
}

/// Mean and largest distance (mm) from the photo's profile, between its
/// glabella and gnathion, to the head's profile, after the photo is moved,
/// turned and scaled so its sellion and gnathion land on the head's.
fn side_overlay(head: &Profile, photo_px: &[[f64; 2]], notes: &mut Vec<(f64, f64)>) -> Option<(f64, f64)> {
    // photo pixels to (y up, z forward), top down
    let photo: Vec<[f64; 2]> = photo_px.iter().map(|p| [-p[0], p[1]]).collect();
    // the photo profile's own landmarks, found the same way; its pixels are
    // large numbers, so the search runs on a copy scaled to about metres
    let k = 1.0 / 4350.0;
    let small: Vec<[f64; 2]> = photo.iter().map(|p| [p[0] * k + 0.25, p[1] * k]).collect();
    let marks = profile_landmarks_from(&small, 0.0);
    let (pn, pg, pgn) = (marks.get("n")?, marks.get("g")?, marks.get("gn")?);
    let (hn, hgn) = (head.points[*head.marks.get("n")?], head.points[*head.marks.get("gn")?]);
    let (a0, a1) = (photo[*pn], photo[*pgn]);
    // similarity a0 -> hn, a1 -> hgn, as complex numbers (y + i z)
    let (dy, dz) = (a1[0] - a0[0], a1[1] - a0[1]);
    let (ey, ez) = (hgn[0] - hn[0], hgn[1] - hn[1]);
    let den = dy * dy + dz * dz;
    if den < 1e-12 {
        return None;
    }
    let (sr, si) = ((ey * dy + ez * dz) / den, (ez * dy - ey * dz) / den);
    let map = |p: [f64; 2]| {
        let (y, z) = (p[0] - a0[0], p[1] - a0[1]);
        [hn[0] + sr * y - si * z, hn[1] + si * y + sr * z]
    };
    let seg = |p: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        let (vy, vz) = (b[0] - a[0], b[1] - a[1]);
        let t = (((p[0] - a[0]) * vy + (p[1] - a[1]) * vz) / (vy * vy + vz * vz).max(1e-18)).clamp(0.0, 1.0);
        (p[0] - a[0] - t * vy).hypot(p[1] - a[1] - t * vz)
    };
    let mut ds = Vec::new();
    for p in &photo[*pg..=*pgn] {
        let q = map(*p);
        let d = head.points.windows(2).map(|w| seg(q, w[0], w[1])).fold(f64::MAX, f64::min);
        ds.push(mm(d));
        // signed: the photo point in front of (+) or behind (-) the head's profile at its height
        if let Some(w) = head.points.windows(2).find(|w| (w[0][0] - q[0]) * (w[1][0] - q[0]) <= 0.0) {
            let span = w[1][0] - w[0][0];
            let t = if span.abs() < 1e-12 { 0.0 } else { (q[0] - w[0][0]) / span };
            notes.push((q[0], mm(q[1] - (w[0][1] + t * (w[1][1] - w[0][1])))));
        }
    }
    let n = crate::reference::count(ds.len().max(1));
    Some((ds.iter().sum::<f64>() / n, ds.iter().copied().fold(0.0, f64::max)))
}

/// Measure a head, and with `photos`, score its outlines against them.
///
/// # Errors
/// The subdivision fails (the mesh has no faces).
pub fn measure_with(head: &Mesh, photos: Option<&Photos>) -> Result<Measured, String> {
    let mut mesh = head.clone();
    mesh.subdivide(1, &[])?;
    let not_skin: BTreeSet<u64> = NOT_SKIN.iter().filter_map(|n| mesh.parts.get(*n)).flat_map(|p| p.vertices.iter().copied()).collect();
    let skin: BTreeSet<u64> = mesh.model.vertices.keys().copied().filter(|v| !not_skin.contains(v)).collect();
    let (front, back) = midline(&mesh, &skin);
    let profile = profile_landmarks(&front);
    let mut values = profile_measures(&profile);
    let mut points: BTreeMap<&'static str, V3> = BTreeMap::new();
    for (name, i) in &profile.marks {
        let q = profile.points[*i];
        points.insert(name, [0.0, q[0], q[1]]);
    }
    let front_all = Caster::new(&mesh, [0, 1, 2], &|_| true);
    let front_skin = Caster::new(&mesh, [0, 1, 2], &|k| k == 0);
    let side_skin = Caster::new(&mesh, [2, 1, 0], &|k| k == 0);
    let side_ear = Caster::new(&mesh, [2, 1, 0], &|k| k == 2);

    // head length and the vertex
    let top = front.first().copied().unwrap_or([0.0; 2]);
    if let (Some(g), Some(op)) = (points.get("g"), back.iter().filter(|q| q[0] > 0.08).map(|q| q[1]).reduce(f64::min)) {
        values.insert("head_length", mm(g[2] - op));
    }
    // half-width of the skin at height y, between z0 and z1 (slices of the side cast)
    let half_width = |y: f64, z0: f64, z1: f64| -> Option<f64> {
        steps(z0, z1, 0.001).into_iter().filter_map(|z| side_skin.cast(z, y).map(|h| h.0)).reduce(f64::max)
    };

    // the ear: length, breadth, lean, protrusion and tragion
    let ear: Vec<V3> = mesh.parts.get("ear_l").map_or_default(|p| p.vertices.iter().filter_map(|v| mesh.model.vertices.get(v).copied()).collect());
    let mut tragion: Option<V3> = None;
    if ear.len() > 10 {
        let n = crate::reference::count(ear.len());
        let (cy, cz) = (ear.iter().map(|p| p[1]).sum::<f64>() / n, ear.iter().map(|p| p[2]).sum::<f64>() / n);
        let (syy, szz, syz) = ear.iter().fold((0.0, 0.0, 0.0), |(a, b, c), p| (a + (p[1] - cy).powi(2), b + (p[2] - cz).powi(2), c + (p[1] - cy) * (p[2] - cz)));
        let th = 0.5 * (2.0 * syz).atan2(syy - szz);
        let (ay, az) = (th.cos(), th.sin());
        let along: Vec<f64> = ear.iter().map(|p| (p[1] - cy) * ay + (p[2] - cz) * az).collect();
        let across: Vec<f64> = ear.iter().map(|p| -(p[1] - cy) * az + (p[2] - cz) * ay).collect();
        let span = |v: &[f64]| v.iter().copied().fold(f64::MIN, f64::max) - v.iter().copied().fold(f64::MAX, f64::min);
        values.insert("ear_length", mm(span(&along)));
        values.insert("ear_breadth", mm(span(&across)));
        values.insert("ear_lean", -th.to_degrees());
        let (y0, y1) = (ear.iter().map(|p| p[1]).fold(f64::MAX, f64::min), ear.iter().map(|p| p[1]).fold(f64::MIN, f64::max));
        let ty = y0 + 0.45 * (y1 - y0);
        let tz = ear.iter().filter(|p| (p[1] - ty).abs() < 0.006).map(|p| p[2]).fold(f64::MIN, f64::max);
        tragion = Some([0.0, ty, tz]);
        values.insert("vertex_to_tragion", mm(top[0] - ty));
        // protrusion: the ear's furthest point off the head behind it
        let mut prot: f64 = 0.0;
        for p in &ear {
            if let Some((hx, _)) = side_skin.cast(p[2], p[1]) {
                prot = prot.max(p[0] - hx);
            }
        }
        values.insert("ear_protrusion", mm(prot));
        ear_ridges(&side_ear, &ear, &mut values);
    }
    // head breadth: the widest skin above the ears (ANSUR II measures it there)
    let above = ear.iter().map(|p| p[1]).reduce(f64::max).unwrap_or(0.06);
    let breadth = steps(above, top[0] - 0.01, 0.002).into_iter().filter_map(|y| half_width(y, -0.12, 0.12)).reduce(f64::max);
    if let Some(b) = breadth {
        values.insert("head_breadth", mm(2.0 * b));
    }
    if let Some(t) = tragion {
        points.insert("tragion", t);
        // zygion: widest skin over the zygomatic arch, 18 to 50 mm in front of
        // the tragion, between the nose base and the eye
        if let (Some(&sn), Some(&n)) = (points.get("sn"), points.get("n")) {
            let band: Vec<(f64, f64)> = steps(sn[1], n[1], 0.002).into_iter().filter_map(|y| half_width(y, t[2] + 0.018, t[2] + 0.05).map(|w| (y, w))).collect();
            if let Some(&(zy_y, zy)) = band.iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
                values.insert("bizygomatic", mm(2.0 * zy));
                points.insert("zy", [zy, zy_y, 0.0]);
                // the temple hollow: at heights from the eye to the brow, the
                // side of the head seen from above, from the ear forward to
                // the lateral orbital rim; the hollow is its deepest point
                // under the chord between those two ends
                let mut hollow: f64 = 0.0;
                for y in steps(zy_y + 0.012, n[1] + 0.02, 0.002) {
                    let side: Vec<(f64, f64)> = steps(t[2], t[2] + 0.085, 0.001).into_iter().filter_map(|z| side_skin.cast(z, y).map(|h| (z, h.0))).collect();
                    // the front end: the last point before the side turns onto the face (x falls under 0.045)
                    let Some(end) = side.iter().rposition(|q| q.1 > 0.045) else { continue };
                    let (a, b) = (side[0], side[end]);
                    for q in &side[..=end] {
                        let s = (q.0 - a.0) / (b.0 - a.0).max(1e-9);
                        hollow = hollow.max(a.1 + s * (b.1 - a.1) - q.1);
                    }
                }
                values.insert("temple_hollow", mm(hollow));
            }
        }
    }

    eyes(&mesh, &front_all, &front_skin, &mut points, &mut values);
    nose_and_mouth(&mesh, &front_skin, &points, &mut values);
    let mut notes = Vec::new();
    if let (Some(ph), Some(t)) = (photos, tragion) {
        outline_scores(ph, &profile, &points, t, &side_skin, &mut values, &mut notes);
    }
    Ok(Measured { notes, values, profile, points })
}

/// The outline scores against the primary photographs: the side profile and
/// the front outline of the cheeks and the jaw.
fn outline_scores(ph: &Photos, profile: &Profile, points: &BTreeMap<&'static str, V3>, t: V3, side_skin: &Caster, values: &mut BTreeMap<&'static str, f64>, notes: &mut Vec<String>) {
    let mut side_rows = Vec::new();
    if let Some((mean, max)) = side_overlay(profile, &ph.side, &mut side_rows) {
        if let Some((y, a)) = side_rows.iter().max_by(|p, q| p.1.abs().total_cmp(&q.1.abs())) {
            notes.push(format!("side largest gap at y {y:.4}: photo {a:+.1} mm ahead of the head"));
        }
        for (y, a) in side_rows.iter().step_by(20) {
            notes.push(format!("side y {y:.3}: photo {a:+.1} mm ahead of the head"));
        }
        values.insert("side_outline_mean", mean);
        values.insert("side_outline_max", max);
    }
    // the front: the jaw and cheek outline in front of the ear, at the
    // photo's heights as fractions of the pupil-to-chin height
    let pupil = points.get("pupil").map(|p| p[1]);
    if let (Some(py), Some(gn)) = (pupil, points.get("gn")) {
        let (h, ipd) = (py - gn[1], 2.0 * points.get("pupil").map_or(0.032, |p| p[0]));
        let mut ds = Vec::new();
        let mut rows = Vec::new();
        for q in &ph.front {
            let y = py - q[0] * h;
            if let Some(w) = steps(t[2] + 0.01, 0.12, 0.001).into_iter().filter_map(|z| side_skin.cast(z, y).map(|h| h.0)).reduce(f64::max) {
                ds.push(mm((w - q[1] * ipd).abs()));
                rows.push(format!("v {:.2}: head {:.1} photo {:.1} mm", q[0], mm(w), mm(q[1] * ipd)));
            }
        }
        if ds.len() == ph.front.len() {
            let n = crate::reference::count(ds.len());
            values.insert("front_outline_mean", ds.iter().sum::<f64>() / n);
            values.insert("front_outline_max", ds.iter().copied().fold(0.0, f64::max));
        }
        notes.extend(rows);
    }
}

/// Eye measures: the visible eyeball, the lids, and the depths round it.
fn eyes(mesh: &Mesh, front_all: &Caster, front_skin: &Caster, points: &mut BTreeMap<&'static str, V3>, values: &mut BTreeMap<&'static str, f64>) {
    let ball: Vec<V3> = mesh.parts.get("eyeball_l").map_or_default(|p| p.vertices.iter().filter_map(|v| mesh.model.vertices.get(v).copied()).collect());
    let rim: Vec<V3> = mesh.parts.get("eye_l_rim").map_or_default(|p| p.vertices.iter().filter_map(|v| mesh.model.vertices.get(v).copied()).collect());
    let (cornea, apex): (f64, [f64; 2]) = if ball.len() > 8 {
        let n = crate::reference::count(ball.len());
        let c = [ball.iter().map(|p| p[0]).sum::<f64>() / n, ball.iter().map(|p| p[1]).sum::<f64>() / n, ball.iter().map(|p| p[2]).sum::<f64>() / n];
        let r = ball.iter().map(|p| ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2)).sqrt()).sum::<f64>() / n;
        values.insert("eyeball_radius", mm(r));
        let a = ball.iter().copied().fold([0.0, 0.0, f64::MIN], |b, p| if p[2] > b[2] { p } else { b });
        (a[2], [a[0], a[1]])
    } else if rim.len() > 4 {
        // no eyeball: the front-most skin inside the eye rings
        let n = crate::reference::count(rim.len());
        let (cx, cy) = (rim.iter().map(|p| p[0]).sum::<f64>() / n, rim.iter().map(|p| p[1]).sum::<f64>() / n);
        let mut best = (f64::MIN, [cx, cy]);
        for x in steps(cx - 0.006, cx + 0.006, 0.0005) {
            for y in steps(cy - 0.005, cy + 0.005, 0.0005) {
                if let Some((z, _)) = front_skin.cast(x, y) {
                    if z > best.0 {
                        best = (z, [x, y]);
                    }
                }
            }
        }
        best
    } else {
        return;
    };
    let (px, py) = (apex[0], apex[1]);
    points.insert("pupil", [px, py, cornea]);
    values.insert("interpupillary", mm(2.0 * px));
    for (name, key) in [("g", "glabella_ahead_of_cornea"), ("n", "sellion_ahead_of_cornea")] {
        if let Some(p) = points.get(name) {
            values.insert(key, mm(p[2] - cornea));
        }
    }
    let window_max = |c: &Caster, x0: f64, x1: f64, y0: f64, y1: f64| -> Option<f64> {
        steps(x0, x1, 0.001).into_iter().flat_map(|x| steps(y0, y1, 0.001).into_iter().map(move |y| (x, y))).filter_map(|(x, y)| c.cast(x, y).map(|h| h.0)).reduce(f64::max)
    };
    if let Some(b) = window_max(front_skin, px - 0.004, px + 0.004, py + 0.008, py + 0.022) {
        values.insert("brow_ahead_of_cornea", mm(b - cornea));
    }
    if let Some(c) = window_max(front_skin, px, px + 0.018, py - 0.035, py - 0.012) {
        values.insert("cheek_vector", mm(c - cornea));
    }
    // the opening: the lid margin (part `eye_l_margin`), with the eyeball
    // seen through it at the pupil
    let margin: Vec<V3> = mesh.parts.get("eye_l_margin").map_or_default(|p| p.vertices.iter().filter_map(|v| mesh.model.vertices.get(v).copied()).collect());
    let ball_seen = front_all.cast(px, py).is_some_and(|h| h.1 == 1);
    if margin.len() > 6 && ball_seen {
        let x0 = margin.iter().map(|p| p[0]).fold(f64::MAX, f64::min);
        let x1 = margin.iter().map(|p| p[0]).fold(f64::MIN, f64::max);
        let column: Vec<f64> = margin.iter().filter(|p| (p[0] - px).abs() < 0.004).map(|p| p[1]).collect();
        let y1 = column.iter().copied().fold(f64::MIN, f64::max);
        let y0 = column.iter().copied().fold(f64::MAX, f64::min);
        values.insert("intercanthal_en_en", mm(2.0 * x0));
        values.insert("biocular_ex_ex", mm(2.0 * x1));
        values.insert("fissure_height", mm(y1 - y0));
        values.insert("upper_lid_cover", mm(y1 - py));
        values.insert("lower_lid_cover", mm(py - y0));
        // the upper lid sulcus: the deepest point under the chord from the lid
        // (2 mm above the opening) to the brow, along the pupil's column
        let col: Vec<(f64, f64)> = steps(y1 + 0.002, py + 0.022, 0.0005).into_iter().filter_map(|y| front_skin.cast(px, y).map(|h| (y, h.0))).collect();
        if let (Some(&lid), Some(&brow)) = (col.first(), col.iter().max_by(|a, b| a.1.total_cmp(&b.1))) {
            let depth = col
                .iter()
                .filter(|q| q.0 > lid.0 && q.0 < brow.0)
                .map(|q| {
                    let t = (q.0 - lid.0) / (brow.0 - lid.0).max(1e-9);
                    lid.1 + t * (brow.1 - lid.1) - q.1
                })
                .fold(0.0, f64::max);
            values.insert("upper_lid_sulcus", mm(depth));
        }
    }
}

/// Nose width at the alar groove, the nostrils' direction, the philtrum, and the mouth width.
fn nose_and_mouth(mesh: &Mesh, front_skin: &Caster, points: &BTreeMap<&'static str, V3>, values: &mut BTreeMap<&'static str, f64>) {
    let (Some(sn), Some(prn)) = (points.get("sn"), points.get("prn")) else { return };
    // the alar-facial groove: along rows from the nose base up 8 mm, the
    // largest concavity (second difference over 2.5 mm) of the surface seen
    // from the front, 15 to 26 mm out from the midline
    let mut best: Option<(f64, f64)> = None;
    for y in steps(sn[1] + 0.001, sn[1] + 0.009, 0.001) {
        for x in steps(0.015, 0.026, 0.0005) {
            if let (Some(a), Some(m), Some(b)) = (front_skin.cast(x - 0.0025, y), front_skin.cast(x, y), front_skin.cast(x + 0.0025, y)) {
                let c = f64::midpoint(a.0, b.0) - m.0;
                if best.is_none_or(|q| c > q.0) {
                    best = Some((c, x));
                }
            }
        }
    }
    if let Some((depth, x)) = best {
        values.insert("alar_groove_depth", mm(depth));
        values.insert("nose_width_al_al", mm(2.0 * x));
    }
    // the nostrils: area-weighted normal of the nostril part (or, without
    // one, of the nose's faces under the tip)
    let part = mesh.parts.get("nostril_l").or_else(|| mesh.parts.get("nose"));
    if let Some(part) = part {
        let named = mesh.parts.contains_key("nostril_l");
        let mut n = [0.0; 3];
        for c in mesh.model.faces.values() {
            if !c.iter().all(|v| part.vertices.contains(v)) {
                continue;
            }
            let p: Vec<V3> = c.iter().filter_map(|v| mesh.model.vertices.get(v).copied()).collect();
            let cen_y = p.iter().map(|q| q[1]).sum::<f64>() / crate::reference::count(p.len().max(1));
            let cen_x = p.iter().map(|q| q[0]).sum::<f64>() / crate::reference::count(p.len().max(1));
            if !named && (cen_y > prn[1] - 0.002 || cen_x < 0.002) {
                continue;
            }
            let fnorm = crate::vec3::newell(&p);
            for k in 0..3 {
                n[k] += fnorm[k];
            }
        }
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len > 1e-12 {
            values.insert("nostril_facing_down", -n[1] / len);
        }
    }
    // the philtrum: a groove at the midline between two columns, the deepest
    // along the upper lip's skin (from 1 mm under the nose to 1 mm over the vermilion)
    if let Some(ls) = points.get("ls") {
        let depth = steps(ls[1] + 0.001, sn[1] - 0.001, 0.0005)
            .into_iter()
            .filter_map(|y| {
                let mid = front_skin.cast(0.0005, y)?.0;
                let col = steps(0.003, 0.007, 0.0005).into_iter().filter_map(|x| front_skin.cast(x, y).map(|h| h.0)).reduce(f64::max)?;
                Some(col - mid)
            })
            .reduce(f64::max);
        if let Some(d) = depth {
            values.insert("philtrum_depth", mm(d));
        }
    }
    let lips: Vec<V3> = mesh.parts.get("lips").map_or_default(|p| p.vertices.iter().filter_map(|v| mesh.model.vertices.get(v).copied()).collect());
    if let Some(x) = lips.iter().map(|p| p[0]).reduce(f64::max) {
        values.insert("mouth_width_ch_ch", mm(2.0 * x));
    }
}

/// The ear seen from the side: along lines out from the concha floor, count
/// the ridges (helix, antihelix and its crura) and the concha's depth.
/// A side cast with a plane's height taken off.
struct PlaneCaster<'a> {
    inner: &'a Caster,
    plane: &'a dyn Fn(f64, f64) -> f64,
}

impl PlaneCaster<'_> {
    fn cast(&self, z: f64, y: f64) -> Option<(f64, u8)> {
        self.inner.cast(z, y).map(|(h, k)| (h - (self.plane)(y, z), k))
    }
}

fn ear_ridges(side_ear: &Caster, ear: &[V3], values: &mut BTreeMap<&'static str, f64>) {
    let n = crate::reference::count(ear.len());
    let (cy, cz) = (ear.iter().map(|p| p[1]).sum::<f64>() / n, ear.iter().map(|p| p[2]).sum::<f64>() / n);
    // heights over the ear's own plane (x = a + b (y - cy) + c (z - cz), least
    // squares), so the flap's stand-off from the head is not read as a slope
    let cx = ear.iter().map(|p| p[0]).sum::<f64>() / n;
    let (mut syy, mut szz, mut syz, mut sxy, mut sxz) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for p in ear {
        let (dy, dz, dx) = (p[1] - cy, p[2] - cz, p[0] - cx);
        syy += dy * dy;
        szz += dz * dz;
        syz += dy * dz;
        sxy += dx * dy;
        sxz += dx * dz;
    }
    let det = (syy * szz - syz * syz).max(1e-18);
    let (b, c) = ((sxy * szz - sxz * syz) / det, (sxz * syy - sxy * syz) / det);
    let plane = |y: f64, z: f64| cx + b * (y - cy) + c * (z - cz);
    let side_ear = &PlaneCaster { inner: side_ear, plane: &plane };
    // the concha floor: the lowest point of the ear's surface near its middle
    let mut floor = (f64::MAX, cy, cz);
    for y in steps(cy - 0.018, cy + 0.012, 0.0005) {
        for z in steps(cz - 0.012, cz + 0.014, 0.0005) {
            if let Some((h, _)) = side_ear.cast(z, y) {
                if h < floor.0 {
                    floor = (h, y, z);
                }
            }
        }
    }
    let mut back = (0usize, 0usize);
    let mut fork = 0.0;
    let mut deepest: f64 = 0.0;
    for deg in steps(0.0, 350.0, 10.0) {
        let (s, c) = deg.to_radians().sin_cos();
        let line: Vec<f64> = steps(0.0, 0.05, 0.0005).into_iter().map_while(|r| side_ear.cast(floor.2 + c * r, floor.1 + s * r).map(|h| h.0)).collect();
        // ridges: maxima that stand 0.8 mm above the lowest point on each side
        let mut ridges = 0;
        let mut low = f64::MAX;
        let mut peak: Option<f64> = None;
        for &h in &line {
            match peak {
                None => {
                    low = low.min(h);
                    if h > low + 0.0008 {
                        peak = Some(h);
                    }
                }
                Some(pk) => {
                    if h > pk {
                        peak = Some(h);
                    } else if h < pk - 0.0008 {
                        ridges += 1;
                        low = h;
                        peak = None;
                    }
                }
            }
        }
        if peak.is_some() {
            // the last ridge is the rim, cut off by the edge of the ear
            ridges += 1;
        }
        if let Some(top) = line.iter().copied().reduce(f64::max) {
            deepest = deepest.max(top - floor.0);
        }
        // back and top: from straight up (90) round the back to the lobe (250);
        // up is +y, forward +z, so the back is 90 to 250 degrees
        if (90.0..=250.0).contains(&deg) {
            back.1 += 1;
            if ridges >= 2 {
                back.0 += 1;
            }
        }
        if (50.0..=110.0).contains(&deg) && ridges >= 3 {
            fork += 1.0;
        }
    }
    if back.1 > 0 {
        values.insert("ear_scapha_ridges", crate::reference::count(back.0) / crate::reference::count(back.1));
    }
    values.insert("ear_fork_ridges", fork);
    values.insert("ear_concha_depth", mm(deepest));
}

/// The checks that fail: `(name, value, min, max, source)`; a missing measure fails with NaN.
#[must_use]
pub fn failures(values: &BTreeMap<&'static str, f64>) -> Vec<(&'static str, f64, f64, f64, &'static str)> {
    NORMS
        .iter()
        .filter_map(|n| {
            let v = values.get(n.name).copied().unwrap_or(f64::NAN);
            (!(n.min..=n.max).contains(&v)).then_some((n.name, v, n.min, n.max, n.source))
        })
        .collect()
}
