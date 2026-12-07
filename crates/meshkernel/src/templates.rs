//! Clean 100%-quad anatomical base templates (`base_head` and `base_hand`).
//!
//! Each template is built from a structured quad control cage with real
//! anatomical edge loops (concentric eyelid rims, concentric lip/muzzle loops,
//! nostril wings, knuckle loops, and clean circular/oval seam rings ready for
//! `loop_bridge`), subdivided once with semi-sharp feature creases, refined on
//! anatomical landmarks, and unwrapped with low-stretch LSCM UVs (Vulkan
//! `v = 0` top).

use std::collections::{BTreeMap, BTreeSet};

use crate::vec3::{add, cross, dot, length, scale, sub, unit, V3};
use crate::{Change, Mesh};

mod hand;
mod head;

/// Which anatomical template to build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    Head,
    Hand,
}

impl Template {
    /// # Errors
    /// A kind other than `head` or `hand`.
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "head" => Ok(Self::Head),
            "hand" => Ok(Self::Hand),
            other => Err(format!("template kind is head or hand, not {other}")),
        }
    }

    #[must_use]
    pub fn default_part(self) -> &'static str {
        match self {
            Self::Head => "head",
            Self::Hand => "hand",
        }
    }
}

/// Which anatomical side to build (used by `hand`; ignored by symmetric `head`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    /// # Errors
    /// A side other than `left` or `right`.
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "left" => Ok(Self::Left),
            "right" => Ok(Self::Right),
            other => Err(format!("side is left or right, not {other}")),
        }
    }
}

/// Parameters for building a template mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub kind: Template,
    pub side: Side,
    pub closed: bool,
    pub scale: f64,
    pub at: V3,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            kind: Template::Head,
            side: Side::Right,
            closed: false,
            scale: 1.0,
            at: [0.0; 3],
        }
    }
}

/// Build a standalone clean quad head template (~22 cm chin-to-crown, facing +Z,
/// neck ring at `Y = 0`).
///
/// # Errors
/// Internal subdivision or unwrap refusal.
pub fn base_head(closed: bool) -> Result<Mesh, String> {
    head::build(closed)
}

/// Build a standalone clean quad hand template (~19 cm long, wrist ring at `Z = 0`,
/// fingers along `+Z`, dorsum `+Y`).
///
/// # Errors
/// Internal subdivision or unwrap refusal.
pub fn base_hand(side: Side, closed: bool) -> Result<Mesh, String> {
    hand::build(side, closed)
}

/// Build any template from [`Options`], scaled and positioned in world space.
///
/// # Errors
/// Non-positive scale or internal builder failure.
pub fn build(options: &Options) -> Result<Mesh, String> {
    if !(options.scale.is_finite() && options.scale > 0.0) {
        return Err("template scale must be above zero".into());
    }
    let mut built = match options.kind {
        Template::Head => base_head(options.closed)?,
        Template::Hand => base_hand(options.side, options.closed)?,
    };
    if (options.scale - 1.0).abs() > 1e-12 || length(options.at) > 1e-12 {
        for p in built.model.vertices.values_mut() {
            *p = add(scale(*p, options.scale), options.at);
        }
    }
    Ok(built)
}

impl Mesh {
    /// Insert an anatomical quad template into this document, preserving its
    /// UVs, seams, named parts, and vertex groups, and selecting the new faces.
    ///
    /// # Errors
    /// Bad options or a colliding part name.
    pub fn add_template(
        &mut self,
        options: &Options,
        part_name: Option<&str>,
    ) -> Result<Change, String> {
        let built = build(options)?;
        let default_root = options.kind.default_part();
        let root = part_name.unwrap_or(default_root).trim();
        if root.is_empty() {
            return Err("a part needs a name".into());
        }
        if self.parts.contains_key(root) {
            return Err(format!("{root} is already a part"));
        }
        let custom_prefix = part_name.is_some() && root != default_root;
        let existing_parts: BTreeSet<String> = self.parts.keys().cloned().collect();
        let child_name = |sub_name: &str| -> String {
            if custom_prefix || existing_parts.contains(sub_name) {
                format!("{root}_{sub_name}")
            } else {
                sub_name.to_owned()
            }
        };

        let mut change = Change::default();
        let mut vmap: BTreeMap<u64, u64> = BTreeMap::new();
        for (&id, &pos) in &built.model.vertices {
            let new_id = self.add_vertex(pos);
            vmap.insert(id, new_id);
            change.added_vertices.push(new_id);
        }
        for (&id, corners) in &built.model.faces {
            let mapped: Vec<u64> = corners.iter().filter_map(|c| vmap.get(c).copied()).collect();
            let new_f = self.push_face(mapped);
            if let Some(uvs) = built.model.uvs.get(&id) {
                let moved = uvs
                    .iter()
                    .filter_map(|(v, uv)| vmap.get(v).map(|n| (*n, *uv)))
                    .collect();
                self.model.uvs.insert(new_f, moved);
            }
            change.added_faces.push(new_f);
        }
        for [a, b] in built.seams() {
            if let (Some(&na), Some(&nb)) = (vmap.get(&a), vmap.get(&b)) {
                self.seams.insert([na.min(nb), na.max(nb)]);
            }
        }
        // Root part first, then children.
        self.add_part(root, None, &change.added_vertices, &change.added_faces)?;
        for (name, part) in &built.parts {
            if name == default_root {
                continue;
            }
            let mapped_verts: Vec<u64> = part
                .vertices
                .iter()
                .filter_map(|v| vmap.get(v).copied())
                .collect();
            let target = child_name(name);
            if !self.parts.contains_key(&target) {
                self.add_part(&target, Some(root), &mapped_verts, &[])?;
            }
        }
        for (gname, weights) in &built.groups {
            let target = if gname == default_root {
                root.to_owned()
            } else if custom_prefix || self.groups.contains_key(gname) {
                format!("{root}_{gname}")
            } else {
                gname.clone()
            };
            let entry = self.groups.entry(target).or_default();
            for (&v, &w) in weights {
                if let Some(&nv) = vmap.get(&v) {
                    entry.insert(nv, w);
                }
            }
        }
        self.selection.vertices = change.added_vertices.iter().copied().collect();
        self.selection.edges.clear();
        self.selection.faces = change.added_faces.iter().copied().collect();
        Ok(change)
    }
}

/// Helper for assembling 100%-quad meshes with semantic tags and crease edges.
pub(super) struct QuadCage {
    pub(super) mesh: Mesh,
    pub(super) tags: BTreeMap<String, BTreeSet<u64>>,
    pub(super) creases: BTreeMap<[u64; 2], f64>,
}

impl QuadCage {
    pub(super) fn new() -> Self {
        Self {
            mesh: Mesh::new(),
            tags: BTreeMap::new(),
            creases: BTreeMap::new(),
        }
    }

    pub(super) fn vert(&mut self, pos: V3) -> u64 {
        self.mesh.add_vertex(pos)
    }

    pub(super) fn quad(&mut self, a: u64, b: u64, c: u64, d: u64) -> u64 {
        self.mesh.push_face(vec![a, b, c, d])
    }

    pub(super) fn tag(&mut self, name: &str, v: u64) {
        self.tags.entry(name.to_owned()).or_default().insert(v);
    }

    pub(super) fn tag_many(&mut self, name: &str, vs: &[u64]) {
        let set = self.tags.entry(name.to_owned()).or_default();
        for &v in vs {
            set.insert(v);
        }
    }

    pub(super) fn crease(&mut self, a: u64, b: u64, sharpness: f64) {
        let key = [a.min(b), a.max(b)];
        self.creases
            .entry(key)
            .and_modify(|s| *s = s.max(sharpness))
            .or_insert(sharpness);
    }

    pub(super) fn crease_loop(&mut self, ring: &[u64], closed: bool, sharpness: f64) {
        let n = ring.len();
        if n < 2 {
            return;
        }
        let end = if closed { n } else { n - 1 };
        for i in 0..end {
            self.crease(ring[i], ring[(i + 1) % n], sharpness);
        }
    }

    /// Mirror a `+X` half-mesh across `X = 0` (`x <= 1e-9` vertices stay shared),
    /// flipping mirrored face winding so outward normals stay consistent.
    pub(super) fn mirror_x_symmetric(&mut self, swap_lr: &[(&str, &str)]) {
        let orig_verts: Vec<(u64, V3)> = self
            .mesh
            .model
            .vertices
            .iter()
            .map(|(&id, &p)| (id, p))
            .collect();
        let orig_faces: Vec<Vec<u64>> = self.mesh.model.faces.values().cloned().collect();
        let mut mirror_of: BTreeMap<u64, u64> = BTreeMap::new();
        for (id, p) in orig_verts {
            if p[0].abs() <= 1e-9 {
                if let Some(v) = self.mesh.model.vertices.get_mut(&id) {
                    v[0] = 0.0;
                }
                mirror_of.insert(id, id);
            } else {
                let mid = self.mesh.add_vertex([-p[0], p[1], p[2]]);
                mirror_of.insert(id, mid);
            }
        }
        for corners in orig_faces {
            let mut mirrored: Vec<u64> = corners.iter().map(|c| mirror_of[c]).collect();
            mirrored.reverse();
            self.mesh.push_face(mirrored);
        }
        let orig_creases: Vec<([u64; 2], f64)> =
            self.creases.iter().map(|(&e, &s)| (e, s)).collect();
        for ([a, b], s) in orig_creases {
            self.crease(mirror_of[&a], mirror_of[&b], s);
        }
        let orig_tags = self.tags.clone();
        for (name, verts) in orig_tags {
            let target = swap_lr
                .iter()
                .find_map(|(r, l)| {
                    if *r == name {
                        Some((*l).to_owned())
                    } else if *l == name {
                        Some((*r).to_owned())
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| name.clone());
            let entry = self.tags.entry(target).or_default();
            for v in verts {
                entry.insert(mirror_of[&v]);
            }
        }
    }

    /// Register parts (`root` + tagged children), subdivide once with creases,
    /// and mirror every part into `mesh.groups` with weight `1.0`.
    pub(super) fn finalize_subdiv(mut self, root: &str) -> Result<Mesh, String> {
        let all_verts: Vec<u64> = self.mesh.model.vertices.keys().copied().collect();
        self.mesh.add_part(root, None, &all_verts, &[])?;
        for (name, verts) in &self.tags {
            if name == root || verts.is_empty() {
                continue;
            }
            let list: Vec<u64> = verts.iter().copied().collect();
            self.mesh.add_part(name, Some(root), &list, &[])?;
        }
        let creases: Vec<([u64; 2], f64)> = self.creases.into_iter().collect();
        self.mesh.subdivide(1, &creases)?;
        sync_groups_from_parts(&mut self.mesh);
        Ok(self.mesh)
    }
}

/// Mirror all named parts into `mesh.groups` (weight 1.0) so both part-based
/// and group-based tools find every anatomical landmark.
pub(super) fn sync_groups_from_parts(mesh: &mut Mesh) {
    mesh.groups.clear();
    for (name, part) in &mesh.parts {
        let map: BTreeMap<u64, f64> = part.vertices.iter().map(|&v| (v, 1.0)).collect();
        mesh.groups.insert(name.clone(), map);
    }
}

/// Gentle Taubin smoothing on unlocked vertices only, preserving crisp feature
/// rims and boundary loops without shrinking overall volume.
pub(super) fn taubin_smooth_unlocked(
    mesh: &mut Mesh,
    locked: &BTreeSet<u64>,
    iterations: usize,
    lambda: f64,
    mu: f64,
) {
    let mut nbrs: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    for corners in mesh.model.faces.values() {
        for i in 0..corners.len() {
            let a = corners[i];
            let b = corners[(i + 1) % corners.len()];
            nbrs.entry(a).or_default().insert(b);
            nbrs.entry(b).or_default().insert(a);
        }
    }
    let step = |verts: &BTreeMap<u64, V3>, factor: f64| -> BTreeMap<u64, V3> {
        let mut next = verts.clone();
        for (&v, &p) in verts {
            if locked.contains(&v) {
                continue;
            }
            let Some(adj) = nbrs.get(&v) else {
                continue;
            };
            if adj.is_empty() {
                continue;
            }
            let mut sum = [0.0; 3];
            for &n in adj {
                if let Some(&q) = verts.get(&n) {
                    sum = add(sum, q);
                }
            }
            let avg = scale(sum, 1.0 / crate::reference::count(adj.len()));
            next.insert(v, add(p, scale(sub(avg, p), factor)));
        }
        next
    };
    for _ in 0..iterations {
        mesh.model.vertices = step(&mesh.model.vertices, lambda);
        mesh.model.vertices = step(&mesh.model.vertices, mu);
    }
}

/// Ensure all faces wind consistently outward (using signed volume around
/// centroid for closed/nearly-closed shells).
pub(super) fn ensure_outward_winding(mesh: &mut Mesh) {
    let n = crate::reference::count(mesh.model.vertices.len().max(1));
    let center = scale(
        mesh.model
            .vertices
            .values()
            .fold([0.0; 3], |acc, &p| add(acc, p)),
        1.0 / n,
    );
    let mut signed = 0.0;
    for corners in mesh.model.faces.values() {
        let pts: Vec<V3> = corners
            .iter()
            .filter_map(|v| mesh.model.vertices.get(v).copied())
            .collect();
        if pts.len() < 3 {
            continue;
        }
        let a = sub(pts[0], center);
        for k in 1..pts.len() - 1 {
            let b = sub(pts[k], center);
            let c = sub(pts[k + 1], center);
            signed += dot(a, cross(b, c));
        }
    }
    if signed < 0.0 {
        for corners in mesh.model.faces.values_mut() {
            corners.reverse();
        }
    }
}

/// Transform a single unwrapped UV island so its up-axis aligns with `-v`
/// (Vulkan `v = 0` top), its right-axis aligns with `+u`, and it fills
/// `[margin, 1 - margin]^2` with positive UV winding.
pub(super) fn orient_single_island_uv(
    mesh: &mut Mesh,
    top_vert: u64,
    bottom_vert: u64,
    right_vert: u64,
    left_vert: u64,
    margin: f64,
) {
    let uv_of = |mesh: &Mesh, v: u64| -> Option<[f64; 2]> {
        let mut sum = [0.0; 2];
        let mut cnt = 0usize;
        for map in mesh.model.uvs.values() {
            if let Some(&q) = map.get(&v) {
                sum[0] += q[0];
                sum[1] += q[1];
                cnt += 1;
            }
        }
        (cnt > 0).then(|| {
            let c = crate::reference::count(cnt);
            [sum[0] / c, sum[1] / c]
        })
    };
    let (Some(top), Some(bot)) = (uv_of(mesh, top_vert), uv_of(mesh, bottom_vert)) else {
        return;
    };
    // Target: vector from top -> bottom points along +v (0, +1) (Vulkan v=0 at top!).
    let dy_vec = [bot[0] - top[0], bot[1] - top[1]];
    let len = (dy_vec[0] * dy_vec[0] + dy_vec[1] * dy_vec[1]).sqrt();
    if len < 1e-12 {
        return;
    }
    let cur_angle = dy_vec[1].atan2(dy_vec[0]);
    let rot = std::f64::consts::FRAC_PI_2 - cur_angle;
    let (s, c) = rot.sin_cos();
    let rotate_pt = |q: [f64; 2]| [q[0] * c - q[1] * s, q[0] * s + q[1] * c];

    for map in mesh.model.uvs.values_mut() {
        for uv in map.values_mut() {
            *uv = rotate_pt(*uv);
        }
    }
    // Ensure right_vert has larger u than left_vert (flip u if mirrored).
    if let (Some(r), Some(l)) = (uv_of(mesh, right_vert), uv_of(mesh, left_vert)) {
        if r[0] < l[0] {
            for map in mesh.model.uvs.values_mut() {
                for uv in map.values_mut() {
                    uv[0] = -uv[0];
                }
            }
        }
    }
    // Normalize uniformly into [margin, 1 - margin]^2 centered cleanly.
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for map in mesh.model.uvs.values() {
        for &q in map.values() {
            lo[0] = lo[0].min(q[0]);
            lo[1] = lo[1].min(q[1]);
            hi[0] = hi[0].max(q[0]);
            hi[1] = hi[1].max(q[1]);
        }
    }
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-12);
    let usable = 1.0 - 2.0 * margin;
    let s_norm = usable / span;
    let off_u = 0.5 - 0.5 * (hi[0] - lo[0]) * s_norm;
    let off_v = 0.5 - 0.5 * (hi[1] - lo[1]) * s_norm;
    for map in mesh.model.uvs.values_mut() {
        for uv in map.values_mut() {
            uv[0] = (uv[0] - lo[0]) * s_norm + off_u;
            uv[1] = (uv[1] - lo[1]) * s_norm + off_v;
        }
    }
}

/// Project `p` along an arbitrary direction onto a plane or clamp helper.
pub(super) fn orthonormal_basis(dir: V3, up_hint: V3) -> (V3, V3, V3) {
    let fwd = unit(dir).unwrap_or([0.0, 0.0, 1.0]);
    let right = unit(cross(up_hint, fwd))
        .or_else(|| unit(cross([0.0, 1.0, 0.0], fwd)))
        .or_else(|| unit(cross([1.0, 0.0, 0.0], fwd)))
        .unwrap_or([1.0, 0.0, 0.0]);
    let up = unit(cross(fwd, right)).unwrap_or([0.0, 1.0, 0.0]);
    (right, up, fwd)
}
