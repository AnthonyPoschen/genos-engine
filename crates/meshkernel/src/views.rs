//! Inspection views for sculpting: shading modes that show form (a matcap
//! and a mean-curvature colour view), the reference photo laid over a render
//! from a region's camera, and a compact comparison against that photo
//! (silhouette overlap and landmark offsets).
//!
//! Flat grey renders and fold counts passed meshes that still read as a
//! mannequin. Curvature shows the planes and creases a sculptor reads; the
//! overlay and the compare numbers say where the form is off the photo.

#![allow(clippy::many_single_char_names, reason = "geometry formulas read as written: p, a, b, u, w")]

use std::collections::{BTreeMap, BTreeSet};

use crate::reference::{cell, count};
use crate::regions::Region;
use crate::shade::{byte, Camera, Shaded};
use crate::vec3::{add, cross, dot, length, scale, sub, unit, V3};
use crate::Mesh;

/// How a render is coloured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shading {
    /// Grey clay under the studio lights.
    Studio,
    /// Grey clay under one light at the camera.
    Headlight,
    /// World-space normals as colour.
    Normals,
    /// Warm clay lit in view space with a darkened rim, like a sculpting
    /// app's red-clay matcap: forms read the same from every angle.
    Matcap,
    /// Mean curvature: convex warm, concave blue, flat grey, over a
    /// headlight. `range` (1/m) is full colour; `None` takes the 95th
    /// percentile of the mesh's own values.
    Curvature { range: Option<f64> },
}

impl Shading {
    /// # Errors
    /// An unknown name.
    pub fn parse(name: &str, range: Option<f64>) -> Result<Self, String> {
        match name {
            "studio" | "clay" => Ok(Self::Studio),
            "headlight" => Ok(Self::Headlight),
            "normals" => Ok(Self::Normals),
            "matcap" => Ok(Self::Matcap),
            "curvature" => Ok(Self::Curvature { range }),
            other => Err(format!("shading is clay, headlight, normals, matcap or curvature, not {other}")),
        }
    }
}

/// A render's pixels and what made them.
pub struct Rendered {
    pub rgb: Vec<u8>,
    pub shaded: Shaded,
    /// The curvature that took full colour (curvature shading only).
    pub range: Option<f64>,
}

/// What `reference_overlay` draws over the render.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Overlay {
    /// The photo blended over the render at this opacity (0 to 1).
    Blend(f64),
    /// The photo's strong edges (the top `1 − keep` of the gradient) in
    /// orange, and the mesh silhouette in cyan.
    Edges { keep: f64 },
}

/// One landmark compared: the photo's point and the mesh's, in the view.
#[derive(Clone, Debug, PartialEq)]
pub struct LandmarkGap {
    pub name: String,
    pub photo: [f64; 2],
    pub mesh: [f64; 2],
}

impl LandmarkGap {
    /// Mesh minus photo, in view units.
    #[must_use]
    pub fn offset(&self) -> [f64; 2] {
        [self.mesh[0] - self.photo[0], self.mesh[1] - self.photo[1]]
    }
}

/// A render compared with the region's photo from the same view.
#[derive(Clone, Debug, PartialEq)]
pub struct Compare {
    /// Pixels the mesh and the photo outline both cover, over either.
    pub iou: f64,
    /// Area the mesh covers outside the photo outline, and the photo inside
    /// it the mesh misses, in square view units.
    pub mesh_only: f64,
    pub photo_only: f64,
    /// One pixel's side in view units.
    pub pixel: f64,
    pub landmarks: Vec<LandmarkGap>,
    /// Mesh landmarks given with no photo landmark of that name.
    pub unmatched: Vec<String>,
    /// Per pixel: 0 neither, 1 photo only, 2 mesh only, 3 both (255 ignored).
    pub cells: Vec<u8>,
    pub size: usize,
}

/// The camera a region looks through.
#[must_use]
pub fn region_camera(region: &Region) -> Camera {
    Camera { yaw: region.yaw, pitch: region.pitch, center: region.center, extent: region.radius }
}

/// `p` in `camera`'s view as `[right, up]`.
#[must_use]
pub fn to_view(camera: &Camera, p: V3) -> [f64; 2] {
    let (right, up, _) = camera.axes();
    let d = sub(p, camera.center);
    [dot(d, right), dot(d, up)]
}

/// The view point at the centre of pixel `(col, row)` of a `size` square.
fn pixel_view(camera: &Camera, size: usize, col: usize, row: usize) -> [f64; 2] {
    let half = count(size) / 2.0;
    [((count(col) + 0.5) / half - 1.0) * camera.extent, (1.0 - (count(row) + 0.5) / half) * camera.extent]
}

/// The pixel holding view point `at`, if inside a `size` square.
fn view_pixel(camera: &Camera, size: usize, at: [f64; 2]) -> Option<(usize, usize)> {
    let half = count(size) / 2.0;
    let x = (at[0] / camera.extent + 1.0) * half;
    let y = (1.0 - at[1] / camera.extent) * half;
    Some((cell(x, size)?, cell(y, size)?))
}

/// Even-odd point in polygon.
fn inside(poly: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut odd = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if p[0] < x {
                odd = !odd;
            }
        }
    }
    odd
}

/// A decoded reference image.
struct Photo {
    image: genos_load::Image,
    dims: [f64; 2],
}

impl Photo {
    fn open(path: &str) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("could not read {path}: {e}"))?;
        let image = genos_load::decode_image(&bytes).map_err(|e| format!("{path}: {e:?}"))?;
        let dims = [f64::from(image.width), f64::from(image.height)];
        Ok(Self { image, dims })
    }

    /// The colour at image pixel `p`, if inside.
    fn at(&self, p: [f64; 2]) -> Option<[u8; 3]> {
        let x = u32::try_from(cell(p[0], usize::try_from(self.image.width).ok()?)?).ok()?;
        let y = u32::try_from(cell(p[1], usize::try_from(self.image.height).ok()?)?).ok()?;
        self.image.pixel(x, y).map(|[r, g, b, _]| [r, g, b])
    }
}

fn mix(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn put(rgb: &mut [u8], size: usize, col: usize, row: usize, colour: [u8; 3]) {
    if col < size && row < size {
        let i = (row * size + col) * 3;
        rgb[i..i + 3].copy_from_slice(&colour);
    }
}

/// A line from view point `a` to `b`.
fn line(rgb: &mut [u8], camera: &Camera, size: usize, a: [f64; 2], b: [f64; 2], colour: [u8; 3]) {
    let step = camera.extent * 2.0 / count(size) * 0.5;
    let d = (b[0] - a[0]).hypot(b[1] - a[1]);
    let mut t = 0.0;
    while t <= d {
        let f = if d > 0.0 { t / d } else { 0.0 };
        if let Some((c, r)) = view_pixel(camera, size, [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]) {
            put(rgb, size, c, r, colour);
        }
        t += step;
    }
}

/// A small cross at view point `at`.
fn cross_mark(rgb: &mut [u8], camera: &Camera, size: usize, at: [f64; 2], colour: [u8; 3]) {
    let arm = camera.extent * 2.0 / count(size) * 5.0;
    line(rgb, camera, size, [at[0] - arm, at[1]], [at[0] + arm, at[1]], colour);
    line(rgb, camera, size, [at[0], at[1] - arm], [at[0], at[1] + arm], colour);
}

impl Mesh {
    /// Each vertex's mean curvature (1/m; positive where the surface bulges
    /// toward its normal, as on a sphere's outside) from the cotangent
    /// Laplacian over barycentric areas. Boundary vertices read 0.
    #[must_use]
    pub fn mean_curvature(&self) -> BTreeMap<u64, f64> {
        let normals = self.smooth_normals();
        let mut lap: BTreeMap<u64, V3> = BTreeMap::new();
        let mut area: BTreeMap<u64, f64> = BTreeMap::new();
        let mut edge_faces: BTreeMap<[u64; 2], u32> = BTreeMap::new();
        for corners in self.model.faces.values() {
            for i in 0..corners.len() {
                let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
                *edge_faces.entry([a.min(b), a.max(b)]).or_insert(0) += 1;
            }
            let Some(pts) = corners.iter().map(|v| self.model.vertices.get(v).copied()).collect::<Option<Vec<V3>>>() else {
                continue;
            };
            for k in 1..corners.len().saturating_sub(1) {
                let ids = [corners[0], corners[k], corners[k + 1]];
                let p = [pts[0], pts[k], pts[k + 1]];
                let a = length(cross(sub(p[1], p[0]), sub(p[2], p[0]))) / 2.0;
                if a < 1e-18 {
                    continue;
                }
                for i in 0..3 {
                    let (j, l) = ((i + 1) % 3, (i + 2) % 3);
                    let (u, w) = (sub(p[j], p[i]), sub(p[l], p[i]));
                    let cot = dot(u, w) / length(cross(u, w)).max(1e-18);
                    let e = sub(p[l], p[j]);
                    let lj = lap.entry(ids[j]).or_insert([0.0; 3]);
                    *lj = add(*lj, scale(e, cot));
                    let ll = lap.entry(ids[l]).or_insert([0.0; 3]);
                    *ll = add(*ll, scale(e, -cot));
                    *area.entry(ids[i]).or_insert(0.0) += a / 3.0;
                }
            }
        }
        let boundary: BTreeSet<u64> = edge_faces.iter().filter(|(_, n)| **n == 1).flat_map(|(e, _)| *e).collect();
        self.model
            .vertices
            .keys()
            .map(|v| {
                let h = match (lap.get(v), area.get(v), normals.get(v)) {
                    (Some(l), Some(a), Some(n)) if *a > 0.0 && !boundary.contains(v) => -dot(*l, *n) / (4.0 * a),
                    _ => 0.0,
                };
                (*v, h)
            })
            .collect()
    }

    /// Per pixel, `values` interpolated over the faces seen from `camera`
    /// (`None` where nothing is drawn).
    #[must_use]
    pub fn scalar_pass(&self, camera: &Camera, size: usize, values: &BTreeMap<u64, f64>) -> Vec<Option<f64>> {
        let (right, up, toward) = camera.axes();
        let half = count(size) / 2.0;
        let n = size * size;
        let mut out = Shaded {
            width: size,
            height: size,
            covered: vec![false; n],
            shade: vec![0.0; n],
            normal: vec![[0.0; 3]; n],
            depth: vec![f64::NEG_INFINITY; n],
            backfacing: 0,
        };
        let mut facing = vec![true; n];
        // Each corner carries (value, 1, 0): interpolation and normalising
        // keep the ratio, so the value comes back per pixel.
        for corners in self.model.faces.values() {
            let s: Vec<([f64; 3], V3)> = corners
                .iter()
                .filter_map(|v| {
                    let d = sub(*self.model.vertices.get(v)?, camera.center);
                    Some(([half + dot(d, right) / camera.extent * half, half - dot(d, up) / camera.extent * half, dot(d, toward)], [values.get(v).copied().unwrap_or(0.0), 1.0, 0.0]))
                })
                .collect();
            for k in 1..s.len().saturating_sub(1) {
                crate::shade::raster(&mut out, &mut facing, [s[0], s[k], s[k + 1]]);
            }
        }
        (0..n).map(|i| (out.covered[i] && out.normal[i][1].abs() > 1e-12).then(|| out.normal[i][0] / out.normal[i][1])).collect()
    }

    /// Render a `size` square from `camera` with `shading`.
    #[must_use]
    pub fn render_shaded(&self, camera: &Camera, size: usize, shading: Shading) -> Rendered {
        let headlit = matches!(shading, Shading::Headlight | Shading::Curvature { .. });
        let shaded = self.shade(camera, size, headlit);
        let (right, up, toward) = camera.axes();
        let mut range = None;
        let rgb = match shading {
            Shading::Studio | Shading::Headlight => shaded.rgb(false),
            Shading::Normals => shaded.rgb(true),
            Shading::Matcap => {
                let light = unit([-0.4, 0.6, 0.7]).unwrap_or([0.0, 0.0, 1.0]);
                let half_vector = unit(add(light, [0.0, 0.0, 1.0])).unwrap_or(light);
                let base = [0.80, 0.52, 0.42];
                let mut rgb = Vec::with_capacity(size * size * 3);
                for i in 0..size * size {
                    if !shaded.covered[i] {
                        rgb.extend_from_slice(&[30, 32, 38]);
                        continue;
                    }
                    let n = shaded.normal[i];
                    let mut v = [dot(n, right), dot(n, up), dot(n, toward)];
                    if v[2] < 0.0 {
                        v = scale(v, -1.0);
                    }
                    let diffuse = dot(v, light).max(0.0);
                    let rim = (1.0 - v[2]).powi(2);
                    let spec = dot(v, half_vector).max(0.0).powi(30) * 0.25;
                    let c = base.map(|b| (b * (0.25 + 0.8 * diffuse) * (1.0 - 0.45 * rim) + spec) * 255.0);
                    rgb.extend_from_slice(&c.map(byte));
                }
                rgb
            }
            Shading::Curvature { range: given } => {
                let h = self.mean_curvature();
                let top = given.filter(|r| r.is_finite() && *r > 0.0).unwrap_or_else(|| {
                    let mut all: Vec<f64> = h.values().map(|x| x.abs()).filter(|x| x.is_finite()).collect();
                    all.sort_by(f64::total_cmp);
                    all.get(all.len() * 95 / 100).copied().unwrap_or(1.0).max(1e-9)
                });
                range = Some(top);
                let per = self.scalar_pass(camera, size, &h);
                let mut rgb = Vec::with_capacity(size * size * 3);
                for i in 0..size * size {
                    let (true, Some(value)) = (shaded.covered[i], per[i]) else {
                        rgb.extend_from_slice(&[30, 32, 38]);
                        continue;
                    };
                    let t = (value / top).clamp(-1.0, 1.0);
                    let grey = [0.62, 0.62, 0.62];
                    let c = if t >= 0.0 { mix(grey, [0.95, 0.42, 0.12], t) } else { mix(grey, [0.15, 0.45, 0.95], -t) };
                    let light = 0.35 + 0.65 * shaded.shade[i];
                    rgb.extend_from_slice(&c.map(|x| byte(x * light * 255.0)));
                }
                rgb
            }
        };
        Rendered { rgb, shaded, range }
    }

    /// Clay under one key light from world direction `light` (toward the
    /// light) plus a little ambient, so a render can match a photo's lighting.
    #[must_use]
    pub fn key_lit(shaded: &Shaded, camera: &Camera, light: V3) -> Vec<u8> {
        let (_, _, toward) = camera.axes();
        let key = unit(light).unwrap_or(toward);
        let mut rgb = Vec::with_capacity(shaded.covered.len() * 3);
        for (i, covered) in shaded.covered.iter().enumerate() {
            if !covered {
                rgb.extend_from_slice(&[30, 32, 38]);
                continue;
            }
            let mut n = shaded.normal[i];
            if dot(n, toward) < 0.0 {
                n = scale(n, -1.0);
            }
            let v = 0.14 + 0.86 * dot(n, key).max(0.0);
            rgb.extend_from_slice(&[0.86, 0.80, 0.72].map(|c| byte(c * v * 255.0)));
        }
        rgb
    }

    /// Draw every edge the camera can see over `rgb` (a `size` square from
    /// `camera`), hidden edges left out by the render's depth.
    pub fn draw_wire(&self, camera: &Camera, size: usize, shaded: &Shaded, rgb: &mut [u8]) {
        let (right, up, toward) = camera.axes();
        let half = count(size) / 2.0;
        let project = |p: V3| {
            let d = sub(p, camera.center);
            [half + dot(d, right) / camera.extent * half, half - dot(d, up) / camera.extent * half, dot(d, toward)]
        };
        // Depth slack: a few pixels' worth of world distance, so an edge on
        // the visible surface is not hidden by its own faces.
        let slack = 2.5 * camera.extent / half;
        let mut edges: BTreeSet<(u64, u64)> = BTreeSet::new();
        for corners in self.model.faces.values() {
            for (k, a) in corners.iter().enumerate() {
                let b = corners[(k + 1) % corners.len()];
                edges.insert(if *a < b { (*a, b) } else { (b, *a) });
            }
        }
        for (a, b) in edges {
            let (Some(pa), Some(pb)) = (self.model.vertices.get(&a), self.model.vertices.get(&b)) else { continue };
            let (sa, sb) = (project(*pa), project(*pb));
            let steps = (sb[0] - sa[0]).abs().max((sb[1] - sa[1]).abs()).ceil().clamp(1.0, 4096.0);
            let count_steps = cell(steps, 4097).unwrap_or(1);
            for t in 0..=count_steps {
                let f = count(t) / steps;
                let at = [sa[0] + (sb[0] - sa[0]) * f, sa[1] + (sb[1] - sa[1]) * f, sa[2] + (sb[2] - sa[2]) * f];
                let (Some(col), Some(row)) = (cell(at[0], size), cell(at[1], size)) else { continue };
                let i = row * size + col;
                if shaded.covered[i] && at[2] + slack < shaded.depth[i] {
                    continue;
                }
                rgb[i * 3..i * 3 + 3].copy_from_slice(&[20, 20, 24]);
            }
        }
    }

    /// Draw bones over `rgb` through the skin: each bone a line from its head
    /// to its tail, each head a dot. `_l` bones are blue, `_r` bones red, the
    /// rest yellow; a stretch behind the skin is drawn at half strength, so
    /// a joint's depth reads in one picture.
    pub fn draw_bones(camera: &Camera, size: usize, shaded: &Shaded, bones: &[(String, V3, Option<V3>)], rgb: &mut [u8]) {
        let (right, up, toward) = camera.axes();
        let half = count(size) / 2.0;
        let project = |p: V3| {
            let d = sub(p, camera.center);
            [half + dot(d, right) / camera.extent * half, half - dot(d, up) / camera.extent * half, dot(d, toward)]
        };
        let slack = 2.5 * camera.extent / half;
        let mut paint = |x: f64, y: f64, z: f64, colour: [u8; 3]| {
            let (Some(col), Some(row)) = (cell(x, size), cell(y, size)) else { return };
            let i = row * size + col;
            let hidden = shaded.covered[i] && z + slack < shaded.depth[i];
            for (k, c) in colour.iter().enumerate() {
                let old = f64::from(rgb[i * 3 + k]);
                let new = f64::from(*c);
                rgb[i * 3 + k] = if hidden { byte(0.5 * old + 0.5 * new) } else { *c };
            }
        };
        // Far bones first, so a near bone draws over the bone behind it.
        let mut order: Vec<&(String, V3, Option<V3>)> = bones.iter().collect();
        order.sort_by(|a, b| project(a.1)[2].total_cmp(&project(b.1)[2]));
        for (name, head, tail) in order {
            let colour = if name.ends_with("_l") {
                [40, 110, 255]
            } else if name.ends_with("_r") {
                [235, 40, 40]
            } else {
                [250, 210, 30]
            };
            let a = project(*head);
            if let Some(t) = tail {
                let b = project(*t);
                let steps = (b[0] - a[0]).abs().max((b[1] - a[1]).abs()).ceil().clamp(1.0, 4096.0);
                for s in 0..=cell(steps, 4097).unwrap_or(1) {
                    let f = count(s) / steps;
                    let at = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f];
                    for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)] {
                        paint(at[0] + dx, at[1] + dy, at[2], colour);
                    }
                }
            }
            for dy in -3_i32..=3 {
                for dx in -3_i32..=3 {
                    if dx * dx + dy * dy <= 9 {
                        let dark = colour.map(|c| c / 3);
                        paint(a[0] + f64::from(dx), a[1] + f64::from(dy), a[2], if dx * dx + dy * dy <= 3 { colour } else { dark });
                    }
                }
            }
        }
    }

    /// Draw joint-limit lines ([`crate::limit_draw`]) over `rgb`, two pixels
    /// wide, each in its part's colour; a stretch behind the skin at half
    /// strength, as [`Mesh::draw_bones`] does. Returns the pixels painted.
    pub fn draw_limits(camera: &Camera, size: usize, shaded: &Shaded, draws: &[crate::limit_draw::LimitDraw], rgb: &mut [u8]) -> usize {
        let (right, up, toward) = camera.axes();
        let half = count(size) / 2.0;
        let project = |p: genos_math::Vec3| {
            let d = sub([f64::from(p.x), f64::from(p.y), f64::from(p.z)], camera.center);
            [half + dot(d, right) / camera.extent * half, half - dot(d, up) / camera.extent * half, dot(d, toward)]
        };
        let slack = 2.5 * camera.extent / half;
        let mut painted = 0;
        for d in draws {
            for (from, to, part) in &d.lines {
                let colour = part.colour(d.past());
                let (a, b) = (project(*from), project(*to));
                let steps = (b[0] - a[0]).abs().max((b[1] - a[1]).abs()).ceil().clamp(1.0, 4096.0);
                for s in 0..=cell(steps, 4097).unwrap_or(1) {
                    let f = count(s) / steps;
                    let at = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f];
                    for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                        let (Some(col), Some(row)) = (cell(at[0] + dx, size), cell(at[1] + dy, size)) else { continue };
                        let i = row * size + col;
                        let hidden = shaded.covered[i] && at[2] + slack < shaded.depth[i];
                        for (k, c) in colour.iter().enumerate() {
                            let old = f64::from(rgb[i * 3 + k]);
                            rgb[i * 3 + k] = if hidden { byte(0.5 * old + 0.5 * f64::from(*c)) } else { *c };
                        }
                        painted += 1;
                    }
                }
            }
        }
        painted
    }

    /// Render from `region`'s camera with the region's reference photo over
    /// it, the photo's outline in yellow, its landmarks as green crosses and
    /// `marks` (mesh landmarks, world points) as magenta crosses joined to
    /// the photo landmark of the same name. Returns RGB8 pixels.
    ///
    /// # Errors
    /// The region has no reference or the image won't read.
    pub fn overlay_rgb(&self, region: &Region, size: usize, shading: Shading, overlay: Overlay, marks: &[(String, V3)]) -> Result<Vec<u8>, String> {
        let path = region.reference.as_deref().ok_or("the region has no reference image")?;
        let photo = Photo::open(path)?;
        let camera = region_camera(region);
        let rendered = self.render_shaded(&camera, size, shading);
        let mut rgb = rendered.rgb;
        let sample = |col: usize, row: usize| photo.at(crate::trace::view_to_pixel(region, photo.dims, pixel_view(&camera, size, col, row)));
        match overlay {
            Overlay::Blend(alpha) => {
                let a = alpha.clamp(0.0, 1.0);
                for row in 0..size {
                    for col in 0..size {
                        if let Some(p) = sample(col, row) {
                            let i = (row * size + col) * 3;
                            for k in 0..3 {
                                rgb[i + k] = byte(f64::from(rgb[i + k]) * (1.0 - a) + f64::from(p[k]) * a);
                            }
                        }
                    }
                }
            }
            Overlay::Edges { keep } => {
                let lum: Vec<Option<f64>> = (0..size * size)
                    .map(|i| sample(i % size, i / size).map(|[r, g, b]| 0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b)))
                    .collect();
                let at = |c: usize, r: usize| lum[r * size + c];
                let mut grad = vec![0.0; size * size];
                for row in 1..size.saturating_sub(1) {
                    for col in 1..size.saturating_sub(1) {
                        let g = |dc: usize, dr: usize| at(col + dc - 1, row + dr - 1);
                        let all: Option<Vec<f64>> = [(0, 0), (1, 0), (2, 0), (0, 1), (2, 1), (0, 2), (1, 2), (2, 2)].iter().map(|(c, r)| g(*c, *r)).collect();
                        if let Some(v) = all {
                            let gx = (v[2] + 2.0 * v[4] + v[7]) - (v[0] + 2.0 * v[3] + v[5]);
                            let gy = (v[5] + 2.0 * v[6] + v[7]) - (v[0] + 2.0 * v[1] + v[2]);
                            grad[row * size + col] = gx.hypot(gy);
                        }
                    }
                }
                let mut sorted: Vec<f64> = grad.iter().copied().filter(|g| *g > 0.0).collect();
                sorted.sort_by(f64::total_cmp);
                let index = (count(sorted.len()) * keep.clamp(0.0, 0.999)).floor();
                let threshold = cell(index, sorted.len()).and_then(|k| sorted.get(k)).copied().unwrap_or(f64::INFINITY);
                for (i, g) in grad.iter().enumerate() {
                    if *g >= threshold {
                        put(&mut rgb, size, i % size, i / size, [255, 140, 0]);
                    }
                }
                let covered = &rendered.shaded.covered;
                for row in 1..size.saturating_sub(1) {
                    for col in 1..size.saturating_sub(1) {
                        let i = row * size + col;
                        if covered[i] && (!covered[i - 1] || !covered[i + 1] || !covered[i - size] || !covered[i + size]) {
                            put(&mut rgb, size, col, row, [0, 230, 255]);
                        }
                    }
                }
            }
        }
        if let Some(outline) = &region.outline {
            let pts: Vec<[f64; 2]> = outline.points.iter().map(|p| crate::trace::pixel_to_view(region, photo.dims, *p)).collect();
            for k in 0..pts.len() {
                line(&mut rgb, &camera, size, pts[k], pts[(k + 1) % pts.len()], [250, 230, 40]);
            }
        }
        let photo_marks: BTreeMap<&String, [f64; 2]> = region.landmarks.iter().map(|(n, p)| (n, crate::trace::pixel_to_view(region, photo.dims, *p))).collect();
        for at in photo_marks.values() {
            cross_mark(&mut rgb, &camera, size, *at, [60, 230, 60]);
        }
        for (name, p) in marks {
            let at = to_view(&camera, *p);
            if let Some(target) = photo_marks.get(name) {
                line(&mut rgb, &camera, size, at, *target, [255, 255, 255]);
            }
            cross_mark(&mut rgb, &camera, size, at, [255, 40, 220]);
        }
        Ok(rgb)
    }

    /// Compare the mesh, seen from `region`'s camera at `size` pixels, with
    /// the region's stored photo outline (its ignore boxes left out), and
    /// `marks` with the photo landmarks of the same names.
    ///
    /// # Errors
    /// The region has no reference or no stored outline.
    pub fn reference_compare(&self, region: &Region, size: usize, marks: &[(String, V3)]) -> Result<Compare, String> {
        let path = region.reference.as_deref().ok_or("the region has no reference image")?;
        let outline = region.outline.as_ref().ok_or("the region has no stored outline (outline_extract with store)")?;
        // With no marks given, the region's own (`landmark_marks`).
        let stored: Vec<(String, V3)> = region.marks.iter().filter_map(|(n, v)| Some((n.clone(), *self.model.vertices.get(v)?))).collect();
        let marks = if marks.is_empty() { &stored[..] } else { marks };
        let dims = crate::trace::image_size(path)?;
        let camera = region_camera(region);
        let poly: Vec<[f64; 2]> = outline.points.iter().map(|p| crate::trace::pixel_to_view(region, dims, *p)).collect();
        let shaded = self.shade(&camera, size, true);
        let mut cells = vec![0_u8; size * size];
        let (mut both, mut either, mut mesh_only, mut photo_only) = (0_usize, 0_usize, 0_usize, 0_usize);
        for row in 0..size {
            for col in 0..size {
                let at = pixel_view(&camera, size, col, row);
                let i = row * size + col;
                if outline.ignore.iter().any(|b| at[0] >= b[0] && at[0] <= b[2] && at[1] >= b[1] && at[1] <= b[3]) {
                    cells[i] = 255;
                    continue;
                }
                let photo = inside(&poly, at);
                let mesh = shaded.covered[i];
                cells[i] = u8::from(photo) + 2 * u8::from(mesh);
                both += usize::from(photo && mesh);
                either += usize::from(photo || mesh);
                mesh_only += usize::from(mesh && !photo);
                photo_only += usize::from(photo && !mesh);
            }
        }
        let pixel = camera.extent * 2.0 / count(size);
        let photo_marks: BTreeMap<&String, [f64; 2]> = region.landmarks.iter().map(|(n, p)| (n, crate::trace::pixel_to_view(region, dims, *p))).collect();
        let mut landmarks = Vec::new();
        let mut unmatched = Vec::new();
        for (name, p) in marks {
            match photo_marks.get(name) {
                Some(photo) => landmarks.push(LandmarkGap { name: name.clone(), photo: *photo, mesh: to_view(&camera, *p) }),
                None => unmatched.push(name.clone()),
            }
        }
        Ok(Compare {
            iou: if either == 0 { 0.0 } else { count(both) / count(either) },
            mesh_only: count(mesh_only) * pixel * pixel,
            photo_only: count(photo_only) * pixel * pixel,
            pixel,
            landmarks,
            unmatched,
            cells,
            size,
        })
    }
}

impl Compare {
    /// The overlap as an image: both grey, mesh only red, photo only blue.
    #[must_use]
    pub fn rgb(&self) -> Vec<u8> {
        self.cells
            .iter()
            .flat_map(|c| match c {
                1 => [60, 110, 255],
                2 => [240, 60, 50],
                3 => [150, 150, 150],
                255 => [60, 60, 40],
                _ => [30, 32, 38],
            })
            .collect()
    }
}

/// Landmark marks placed: name and vertex.
pub type Placed = Vec<(String, u64)>;

/// How far off the mesh, in the view plane, a landmark whose ray misses
/// may still snap to the nearest vertex: outline landmarks (chin, crown,
/// nose tip in profile) sit on the silhouette, where rays graze past.
pub const SNAP: f64 = 0.012;

/// What `landmark_marks` did with each landmark.
#[derive(Debug, Default)]
pub struct Cast {
    /// Every mark set: hit or snapped.
    pub placed: Placed,
    /// Landmarks whose ray missed, set on the vertex nearest in the view plane.
    pub snapped: Vec<String>,
    /// Landmarks with no vertex within `SNAP` of their ray.
    pub missed: Vec<String>,
}

impl Mesh {
    /// Place `region`'s marks: each photo landmark (all, or those in
    /// `names`) is cast through the region's camera onto the mesh, and the
    /// hit face's corner nearest the hit becomes the landmark's vertex. A
    /// ray that misses snaps to the vertex nearest it in the view plane,
    /// within `SNAP`. `clear` drops the old marks first.
    ///
    /// # Errors
    /// No such region, or one with no reference image.
    pub fn landmark_marks(&mut self, region: &str, names: Option<&[String]>, clear: bool) -> Result<Cast, String> {
        let r = self.regions.get(region).ok_or_else(|| format!("no region {region}"))?;
        let path = r.reference.as_deref().ok_or("the region has no reference image")?;
        let dims = crate::trace::image_size(path)?;
        let camera = Camera { yaw: r.yaw, pitch: r.pitch, center: r.center, extent: 1.0 };
        let (right, up, _) = camera.axes();
        let mut cast = Cast::default();
        for (name, px) in &r.landmarks {
            if names.is_some_and(|list| !list.contains(name)) {
                continue;
            }
            let at = crate::trace::pixel_to_view(r, dims, *px);
            let hit = self.probe(at, r.yaw, r.pitch, r.center);
            let vertex = hit.and_then(|h| {
                let corners = self.model.faces.get(&h.face)?;
                corners.iter().copied().min_by(|a, b| {
                    let d = |v: &u64| self.model.vertices.get(v).map_or(f64::INFINITY, |p| length(sub(*p, h.point)));
                    d(a).total_cmp(&d(b))
                })
            });
            if let Some(v) = vertex {
                cast.placed.push((name.clone(), v));
                continue;
            }
            let off = |p: &V3| {
                let d = sub(*p, r.center);
                (dot(d, right) - at[0]).hypot(dot(d, up) - at[1])
            };
            let near = self.model.vertices.iter().map(|(v, p)| (*v, off(p))).min_by(|a, b| a.1.total_cmp(&b.1));
            match near {
                Some((v, d)) if d <= SNAP => {
                    cast.placed.push((name.clone(), v));
                    cast.snapped.push(name.clone());
                }
                _ => cast.missed.push(name.clone()),
            }
        }
        let r = self.regions.get_mut(region).ok_or("no region")?;
        if clear {
            r.marks.clear();
        }
        r.marks.extend(cast.placed.iter().cloned());
        Ok(cast)
    }
}
