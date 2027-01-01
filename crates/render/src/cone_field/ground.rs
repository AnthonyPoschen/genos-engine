//! Nearby terrain and opaque landscape models. Rasterize in world space, so
//! turning the camera never removes the source of a wall's indirect light.
use std::sync::Arc;
use super::{add, cross, dot, normalize, sub, voxel_size, FieldPoint, V3, WHOLE_FINEST};
use crate::{
    cache_probe::floor_i32, DrawKind, MaterialAtlas, Object, Surface, World, MAT_ALPHA_METAL,
    MAT_TERRAIN,
};

const MAX_SURFACES: usize = 65532;
fn grid_side(distant: bool) -> u16 {
    if distant { 256 } else { 128 }
}

const STEP: f32 = 0.25;
fn half_extent(distant: bool) -> f32 {
    f32::from(grid_side(distant)) * spacing(distant) * 0.5
}
const FADE: f32 = 6.0;
const MIN_UP: f32 = 0.5;

#[derive(Clone, Copy)]
struct Vertex {
    pos: V3,
    color: V3,
    uv: [f32; 2],
}

#[derive(Clone, Copy)]
enum SampleSource {
    Terrain,
    Mesh(u16),
}

#[derive(Default)]
pub(crate) struct Ground {
    pub(super) omit_floor: bool,
    weather: bool,
    origin: V3,
    distant: bool,
    samples: Vec<FieldPoint>,
    sources: Vec<SampleSource>,
    pub(crate) lower_samples: usize,
    pub(crate) side_samples: usize,
    pub(crate) underside_samples: usize,
}

#[derive(Default)]
pub(crate) struct GroundRaster {
    omit_floor: bool,
    origin: V3,
    distant: bool,
    hits: Vec<(Column, FieldPoint, SampleSource)>,
}

// Keep opposing faces in different columns, even on a thin sheet. The
// outward face wins a close overlap, including on a negative axis.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct Column {
    axis: usize,
    negative: bool,
    cell: u16,
}

impl Column {
    fn depth(self, at: V3) -> f32 {
        if self.negative {
            -at[self.axis]
        } else {
            at[self.axis]
        }
    }

    fn ground(self) -> bool {
        self.axis == 1 && !self.negative
    }
}

// Keep the heightfield and its overlays on the same XZ grid. For steep
// faces use the larger horizontal component. Cyclic permutations preserve
// winding and keep the depth divisor away from zero.
fn projection(n: V3) -> [usize; 3] {
    if n[1].abs() >= MIN_UP {
        [0, 1, 2]
    } else if n[0].abs() >= n[2].abs() {
        [2, 0, 1]
    } else {
        [1, 2, 0]
    }
}

const DISTANT_STEP: f32 = 1.0;

fn spacing(distant: bool) -> f32 {
    if distant { DISTANT_STEP } else { STEP }
}

// A region can leave the cache while the same roof remains in the
// landscape tree. Keep its area with the caster across terrain changes.
#[derive(Clone, Debug)]
pub(crate) struct RoofArea {
    pose: [f32; 16],
    footprint: f32,
    both: bool,
    area: f32,
}

struct Reflector {
    vertices: Arc<Vec<V3>>,
    colors: Arc<Vec<V3>>,
    texcoords: Arc<Vec<[f32; 2]>>,
}

struct GroundInstance {
    owner: u16,
    bounds: crate::Bounds,
    pose: [f32; 16],
    color: V3,
    mesh: Arc<Reflector>,
    material: Option<Surface>,
    uniform_albedo: Option<u32>,
}

// The stream may replace any tile immediately after submission. Copy only
// geometry that contributes to a requested grid, once even where grids overlap.
#[derive(Default)]
pub(crate) struct GroundSnapshot {
    omit_floor: bool,
    weather: bool,
    terrain: Vec<Object>,
    casters: Vec<GroundInstance>,
    atlas: MaterialAtlas,
}

// Only the latest distant job owns a cache. Local-only clip updates
// can borrow those meshes without evicting them on each camera step.
#[derive(Default)]
pub(crate) struct GroundMeshes(std::collections::HashMap<u64, Arc<Reflector>>);

impl GroundSnapshot {
    #[cfg(test)]
    fn capture(world: &World, eye: V3, distant: &[V3]) -> Self {
        Self::capture_cached(world, eye, distant, &mut GroundMeshes::default())
    }

    pub(crate) fn capture_cached(
        world: &World,
        eye: V3,
        distant: &[V3],
        previous: &mut GroundMeshes,
    ) -> Self {
        if !enabled(world) || world.landscape.is_empty() {
            previous.0.clear();
        }
        if !enabled(world) {
            return Self::default();
        }
        let local = |o: &Object| nearby(o, eye, half_extent(false));
        let needed = |o: &Object| local(o) || distant.iter().any(|&at| nearby(o, at, half_extent(true)));
        let terrain = world.objects.iter().filter(|o| match &o.kind {
            DrawKind::Terrain { patch, .. } => if patch.is_regional() { needed(o) } else { local(o) },
            DrawKind::Mesh { surface: Some(i), .. } => {
                world.surfaces[*i].material_flags & MAT_TERRAIN != 0 && needed(o)
            }
            DrawKind::Fixed(_) | DrawKind::Mesh { .. } | DrawKind::SkinnedMesh { .. }
            | DrawKind::Particles { .. } | DrawKind::Shader { .. } => false,
        }).cloned().collect();
        // The caster key covers local triangles, UVs and vertex colours.
        // A repeated building needs only one set of those arrays in the job.
        let mut meshes = std::collections::HashMap::new();
        let casters = world.landscape.iter().filter_map(|caster| {
            if caster.plant.is_some() { return None; }
            let o = world.objects.get(caster.object)?;
            if !needed(o) { return None; }
            let DrawKind::Mesh { vertices, colors, texcoords, pose, color, surface, .. } = &o.kind else {
                return None;
            };
            let mesh = meshes.entry(caster.key).or_insert_with(|| {
                previous.0.get(&caster.key).cloned().unwrap_or_else(|| Arc::new(Reflector {
                    vertices: vertices.clone(),
                    colors: colors.clone(),
                    texcoords: texcoords.clone(),
                }))
            });
            Some(GroundInstance {
                owner: caster.surface_owner(),
                bounds: o.bounds,
                pose: *pose,
                color: *color,
                mesh: Arc::clone(mesh),
                material: surface.map(|i| world.surfaces[i]),
                uniform_albedo: (colors.is_empty() && !texcoords.is_empty()
                    && world.fixed_scenery.get(caster.object).is_some_and(Option::is_some))
                    .then(|| caster.imported_albedo(world)).flatten(),
            })
        }).collect();
        if !distant.is_empty() {
            previous.0 = meshes;
        }
        let source = &world.color_atlas;
        let atlas = if world.landscape.is_empty() || source.rgba.is_empty() {
            MaterialAtlas::empty()
        } else {
            MaterialAtlas {
                width: source.width,
                height: source.height,
                key: source.key,
                rgba: source.rgba.clone(),
                ..MaterialAtlas::default()
            }
        };
        Self { omit_floor: hidden_floor(world), weather: world.weather.is_some(), terrain, casters, atlas }
    }

    pub(crate) fn resolve(&self, eye: V3, distant: bool) -> Ground {
        let mut ground = GroundRaster::rasterize(self, eye, distant).resolve();
        ground.weather = self.weather;
        ground
    }
}

impl GroundRaster {
    // Prefer a broad underside to isolated trim. Bound the area by the
    // footprint so a dense model cannot win just by having more layers.
    pub(crate) fn roofs(world: &World) -> Vec<(crate::Bounds, f32)> {
        let mut candidates = Vec::new();
        for caster in &world.landscape {
            if caster.plant.is_some() { continue; }
            let Some(obj) = world.objects.get(caster.object).filter(|o| !o.hidden) else {
                continue;
            };
            let DrawKind::Mesh { vertices, pose, surface, .. } = &obj.kind else {
                continue;
            };
            let half = obj.bounds.half;
            let footprint = (4. * half[0] * half[2]).min(32. * 32.);
            if footprint < 4. {
                continue;
            }
            let both = surface.is_some_and(|s| world.surfaces[s].two_sided);
            let measure = || {
                let mut area = 0.;
                for tri in vertices.as_chunks::<3>().0 {
                    let [a, b, c] = tri.map(|v| crate::world::transform_pose(pose, v));
                    let n = cross(sub(b, a), sub(c, a));
                    if (both || n[1] < 0.) && n[1]*n[1] >= MIN_UP*MIN_UP*dot(n, n) {
                        area += 0.5 * n[1].abs();
                    }
                    if area >= footprint {
                        break;
                    }
                }
                RoofArea { pose: *pose, footprint, both, area }
            };
            let saved = caster.roof.get_or_init(measure);
            let area = if saved.pose.map(f32::to_bits) == pose.map(f32::to_bits)
                && saved.both == both && saved.footprint.to_bits() == footprint.to_bits()
            {
                saved.area
            } else {
                measure().area
            };
            if area >= 4. {
                candidates.push((obj.bounds, area.min(footprint)));
            }
        }
        candidates
    }

    pub(crate) fn roof_anchors(roofs: &[(crate::Bounds, f32)], eye: V3, limit: usize) -> Vec<V3> {
        let mut candidates = Vec::with_capacity(roofs.len());
        for &(bounds, area) in roofs {
            let delta = sub(bounds.center, eye);
            let score = area / dot(delta, delta).max(1.);
            let anchor: V3 = std::array::from_fn(|i| {
                let inset = (bounds.half[i] - 32.).max(0.);
                bounds.center[i] + (eye[i] - bounds.center[i]).clamp(-inset, inset)
            });
            candidates.push((score, anchor.map(|v| (v / 16.).round() * 16.)));
        }
        candidates.sort_by(|a,b| b.0.total_cmp(&a.0));
        let mut anchors: Vec<V3> = Vec::new();
        for (_, anchor) in candidates {
            if anchors.len() >= limit { break; }
            if !anchors.iter().any(|other| (0..3).all(|i| (other[i]-anchor[i]).abs() <= 96.)) {
                anchors.push(anchor);
            }
        }
        anchors
    }

    fn rasterize(input: &GroundSnapshot, eye: V3, distant: bool) -> Self {
        let step = spacing(distant);
        let half = half_extent(distant);
        let origin = eye.map(|v| (v / step).floor() * step - half);
        let mut grid = Self {
            omit_floor: input.omit_floor,
            origin,
            distant,
            hits: Vec::new(),
        };
        let linear = crate::gltf_draw::srgb_lut();
        for obj in input.terrain.iter().filter(|o| nearby(o, eye, half)) {
            match &obj.kind {
                DrawKind::Terrain { patch, blend, .. } => {
                    if distant && !patch.is_regional() { continue; }
                    for start in (0..patch.len() / 3).map(|face| face * 3) {
                        let vertices = [start, start + 1, start + 2].map(|index| {
                            let v = patch.vertices.corner(index);
                            if *blend == 0.0 {
                                return Vertex { pos: v.pos, color: v.albedo, uv: v.uv };
                            }
                            let mut pos = v.pos;
                            pos[1] = (v.uv[1] - pos[1]).mul_add(*blend, pos[1]);
                            let color = std::array::from_fn(|c| {
                                let coarse = f32::from(v.weights[c]) / 65535.0;
                                (coarse - v.albedo[c]).mul_add(*blend, v.albedo[c])
                            });
                            Vertex {
                                pos,
                                color,
                                uv: [0.0; 2],
                            }
                        });
                        grid.triangle(vertices, None, SampleSource::Terrain);
                    }
                }
                DrawKind::Mesh { vertices, colors, texcoords, pose, color, .. } => {
                    grid.mesh((vertices, colors, texcoords), pose, *color, None, SampleSource::Terrain);
                }
                DrawKind::Fixed(_) | DrawKind::SkinnedMesh { .. }
                | DrawKind::Particles { .. } | DrawKind::Shader { .. } => {}
            }
        }
        let all_faces = crate::gate::guard(crate::LANDSCAPE_FACES);
        for obj in &input.casters {
            if !overlaps(obj.bounds, eye, half) { continue; }
            let texture = obj.material.map(|surface| Texture {
                atlas: &input.atlas,
                surface,
                linear: &linear,
                distant_mean: obj.uniform_albedo.filter(|_| distant && surface.color[2] != 0),
            });
            let mesh = &obj.mesh;
            let source = if all_faces { SampleSource::Mesh(obj.owner) } else { SampleSource::Terrain };
            grid.mesh((&mesh.vertices, &mesh.colors, &mesh.texcoords), &obj.pose, obj.color, texture, source);
        }
        grid
    }

    fn mesh(
        &mut self,
        (vertices, colors, texcoords): (&[V3], &[V3], &[[f32; 2]]),
        pose: &[f32; 16],
        color: V3,
        texture: Option<Texture<'_>>,
        source: SampleSource,
    ) {
        for (i, tri) in vertices.as_chunks::<3>().0.iter().enumerate() {
            let face = std::array::from_fn(|j| {
                let index = 3 * i + j;
                Vertex {
                    pos: crate::world::transform_pose(pose, tri[j]),
                    color: colors.get(index).copied().unwrap_or(color),
                    uv: texcoords.get(index).copied().unwrap_or_default(),
                }
            });
            self.triangle(face, texture, source);
        }
    }

    fn triangle(&mut self, face: [Vertex; 3], texture: Option<Texture<'_>>, source: SampleSource) {
        let all_faces = matches!(source, SampleSource::Mesh(_));
        let side = grid_side(self.distant);
        let step = spacing(self.distant);
        let half = f32::from(side) * step * 0.5;
        let [start, second, third] = face.map(|v| sub(v.pos, self.origin));
        let ab = sub(second, start);
        let ac = sub(third, start);
        let projected = cross(ab, ac);
        let normal = normalize(projected);
        if !all_faces && normal[1] < MIN_UP {
            return;
        }
        let [horizontal, depth, vertical] = projection(normal);
        let facing = normal[depth];
        if facing.abs() < MIN_UP {
            return;
        }
        let range = |axis: usize| {
            let index = |n: f32| {
                u16::try_from(floor_i32(n / step).clamp(0, i32::from(side))).unwrap_or(side)
            };
            index(start[axis].min(second[axis]).min(third[axis]))
                ..index(start[axis].max(second[axis]).max(third[axis]) + step)
        };
        let xs = range(horizontal);
        let zs = range(vertical);
        if xs.is_empty() || zs.is_empty() {
            return;
        }
        if self.hits.is_empty() {
            self.hits.reserve(usize::from(side).pow(2));
        }
        let centre = |index: u16| (f32::from(index) + 0.5) * step;
        let mean = texture.and_then(|tex| tex.distant_mean)
            .filter(|_| tile_fits_sample(face, ab, ac, [horizontal, vertical], step))
            .map(crate::cache_probe::unpack_rgb9e5);
        for row in zs {
            let dz = centre(row) - start[vertical];
            for column in xs.clone() {
                let dx = centre(column) - start[horizontal];
                let u = (ac[horizontal] * dz - ac[vertical] * dx) / projected[depth];
                let v = (ab[vertical] * dx - ab[horizontal] * dz) / projected[depth];
                let w = 1.0 - u - v;
                if u.min(v).min(w) < -1.0e-5 {
                    continue;
                }
                let distance = start[depth] + u * ab[depth] + v * ac[depth];
                if !(0.0..2.0 * half).contains(&distance) {
                    continue;
                }
                let mut local = [0.; 3];
                local[horizontal] = centre(column);
                local[depth] = distance;
                local[vertical] = centre(row);
                let at = add(self.origin, local);
                let weights = [w, u, v];
                let color = mean.unwrap_or_else(|| {
                    let tint = std::array::from_fn(|i| dot(weights, face.map(|vert| vert.color[i])));
                    let Some(tex) = texture else { return tint };
                    let uv = std::array::from_fn(|i| dot(weights, face.map(|vert| vert.uv[i])));
                    tex.diffuse(uv, tint)
                });
                let edge = local
                    .into_iter()
                    .map(|v| v.min(2.0 * half - v))
                    .fold(half, f32::min);
                let t = (edge / FADE).clamp(0., 1.);
                let coverage = t * t * (3.0 - 2.0 * t);
                let area = coverage * step * step / facing.abs();
                let key = Column {
                    axis: depth,
                    negative: facing < 0.,
                    cell: row * side + column,
                };
                self.hits.push((key, (at, normal, area, color), source));
                if all_faces && texture.is_some_and(|t| t.surface.two_sided) {
                    let opposite = Column {
                        negative: !key.negative,
                        ..key
                    };
                    self.hits
                        .push((opposite, (at, normal.map(|n| -n), area, color), source));
                }
            }
        }
    }

    /// Walk inwards from each side on the field worker. Compare actual
    /// distances so an overlay straddling a voxel boundary adds no area.
    pub(crate) fn resolve(mut self) -> Ground {
        let layers = crate::gate::guard(crate::TERRAIN_OVERHANG);
        // Stable sort and reverse iteration give the last draw an exact tie.
        self.hits.sort_by(|(a, (p, ..), _), (b, (q, ..), _)| {
            a.cmp(b).then_with(|| a.depth(*p).total_cmp(&b.depth(*q)))
        });
        let mut ground = Ground {
            origin: self.origin,
            distant: self.distant,
            omit_floor: self.omit_floor,
            samples: Vec::with_capacity(self.hits.len().min(usize::from(grid_side(self.distant)).pow(2))),
            ..Ground::default()
        };
        let mut previous = None;
        for (column, point, source) in self.hits.into_iter().rev() {
            let depth = column.depth(point.0);
            if let Some((last, outer)) = previous {
                if last == column {
                    if (!layers && column.ground()) || outer - depth < STEP {
                        continue;
                    }
                    ground.lower_samples += usize::from(column.ground());
                }
            }
            previous = Some((column, depth));
            if column.axis != 1 {
                ground.side_samples += 1;
            } else if column.negative {
                ground.underside_samples += 1;
            }
            ground.samples.push(point);
            ground.sources.push(source);
        }
        if ground.distant && ground.samples.len() > MAX_SURFACES {
            ground.keep_sheltered_ground();
        }
        ground
    }
}

impl Ground {
    // Eight words per receiver, one cached point sum and 64 first-hit
    // pairs. Keep allocation and distant upload trimming in sync.
    pub(crate) const VISIBILITY_BYTES: usize = (8 + 1 + 64) * 4;

    // An uninterrupted apron can exhaust the 16-bit link table by itself.
    // Keep the floor beneath each roof and a ring of sunlit ground outside.
    fn keep_sheltered_ground(&mut self) {
        const TILE: usize = 8;
        let width = usize::from(grid_side(true)) / TILE;
        let mut covered = vec![false; width * width];
        let origin = self.origin;
        let tile = |at: V3| {
            [0, 2].map(|axis| {
                let cell = floor_i32((at[axis] - origin[axis]) / DISTANT_STEP);
                (usize::try_from(cell).unwrap_or(0) / TILE).min(width - 1)
            })
        };
        for &(at, normal, ..) in &self.samples {
            if normal[1] <= -MIN_UP {
                let [x, z] = tile(at);
                for row in z.saturating_sub(1)..=(z + 1).min(width - 1) {
                    for col in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                        covered[row * width + col] = true;
                    }
                }
            }
        }
        let mut sources = self.sources.iter().copied();
        let mut retained = Vec::new();
        self.samples.retain(|&(at, normal, ..)| {
            let [x, z] = tile(at);
            let keep = normal[1] < MIN_UP || covered[z * width + x];
            let source = sources.next().unwrap_or(SampleSource::Mesh(0));
            if keep { retained.push(source); }
            keep
        });
        self.sources = retained;
    }

    // Only trim crowded local grids. Legacy scenes drop complete outer
    // rows. With weather, keep the nearest complete spherical shells so
    // distant corners cannot displace surfaces in front of a moving eye.
    fn visibility_limits(&self) -> (f32, f32) {
        if self.distant || self.samples.len() <= MAX_SURFACES {
            return (0., 0.);
        }
        if self.weather {
            let mut distances: Vec<_> = self.samples.iter().map(|p| self.distance_squared(p.0)).collect();
            let (_, edge, _) = distances.select_nth_unstable_by(MAX_SURFACES, f32::total_cmp);
            (0., *edge)
        } else {
            let mut distances: Vec<_> = self.samples.iter().map(|p| self.edge_distance(p.0)).collect();
            let excess = distances.len() - MAX_SURFACES;
            let (_, edge, _) = distances.select_nth_unstable_by(excess - 1, f32::total_cmp);
            (((*edge / STEP).floor() + 1.) * STEP, 0.)
        }
    }

    fn edge_distance(&self, at: V3) -> f32 {
        let half = half_extent(false);
        sub(at, self.origin).into_iter().map(|x| half - (x - half).abs()).fold(half, f32::min)
    }

    fn distance_squared(&self, at: V3) -> f32 {
        let offset = sub(sub(at, self.origin), [half_extent(false); 3]);
        dot(offset, offset)
    }

    pub(crate) fn needs_visibility(&self) -> bool {
        crate::gate::guard(crate::LANDSCAPE_VISIBILITY)
            && (!self.distant || (self.underside_samples != 0 && self.samples.len() <= MAX_SURFACES))
            && self.side_samples + self.underside_samples != 0
    }

    // The coarse buffer ends with a directory of oriented surface columns.
    // Two 16-bit first hits per word, with zero for a blocked ray and
    // reserved codes above the sample range. Never upload a partial enclosure.
    pub(crate) fn append_visibility(&self, bytes: &mut Vec<u8>) -> u32 {
        const HEADER: usize = 7;
        if !self.needs_visibility() {
            return 0;
        }
        let (inset, radius_squared) = self.visibility_limits();
        let side = grid_side(self.distant);
        let step = spacing(self.distant);
        let plane = usize::from(side).pow(2);
        let mut words = Vec::with_capacity(HEADER + plane * 7 + self.samples.len().min(MAX_SURFACES) * 10);
        words.extend(self.origin.map(f32::to_bits));
        let mut count = 0u32;
        words.push(count);
        // The seventh grid is the streamed terrain, absent from the mesh
        // tree. Bound traversal to the vertical span of its sloping cells.
        let mut low = f32::MAX;
        let mut high = f32::MIN;
        words.resize(HEADER + 7 * plane, 0);
        // A negative inset or positive radius travels with the field.
        // The old field can still be drawn while its replacement builds.
        words[6] = (radius_squared.sqrt() - inset).to_bits();
        for (&(at, normal, _, color), &source) in self.samples.iter().zip(&self.sources) {
            if (inset > 0. && self.edge_distance(at) < inset)
                || (radius_squared > 0. && self.distance_squared(at) >= radius_squared) {
                continue;
            }
            count += 1;
            let id = count;
            let [u, axis, v] = projection(normal);
            let cell = |i: usize| {
                usize::try_from(floor_i32((at[i] - self.origin[i]) / step))
                    .unwrap_or(0).min(usize::from(side) - 1)
            };
            let orientation = 2 * axis + usize::from(normal[axis] < 0.);
            let offset = cell(v) * usize::from(side) + cell(u);
            let column = HEADER + plane * orientation + offset;
            let owner = match source {
                SampleSource::Mesh(owner) => owner,
                SampleSource::Terrain => {
                    words[HEADER + 6 * plane + offset] = id;
                    let half = 0.5 * step * (normal[0].abs() + normal[2].abs()) / normal[1];
                    low = low.min(at[1] - half);
                    high = high.max(at[1] + half);
                    0
                }
            };
            let prev = words[column];
            words[column] = id;
            words.extend(at.map(f32::to_bits));
            words.extend(normal.map(f32::to_bits));
            words.extend(color.map(f32::to_bits));
            // MAX_SURFACES leaves the upper half free for the TLAS owner.
            words.push(prev | (u32::from(owner) << 16));
        }
        let Ok(surfaces) = usize::try_from(count) else { return 0 };
        if surfaces == 0 || surfaces > MAX_SURFACES {
            return 0;
        }
        words[3] = count;
        words[4] = low.to_bits();
        words[5] = high.to_bits();
        bytes.extend(words.into_iter().flat_map(u32::to_le_bytes));
        // The shader initializes the working storage (cone_landscape.glsl).
        bytes.resize(bytes.len() + surfaces * Self::VISIBILITY_BYTES, 0);
        count
    }

    pub(crate) fn count(&self) -> usize {
        self.samples.len() - self.side_samples - self.underside_samples
    }

    pub(super) fn extend(&self, points: &mut Vec<FieldPoint>, level: u8, bounds: Option<(V3, V3)>) {
        if level == WHOLE_FINEST {
            points.extend_from_slice(&self.samples);
            return;
        }
        let size = voxel_size(level);
        let count = 1u16 << (WHOLE_FINEST - 1 - level);
        for &(at, n, area, color) in &self.samples {
            if bounds.is_some_and(|(lo, hi)| {
                (0..3).any(|a| at[a] < lo[a] - STEP || at[a] > hi[a] + STEP)
            }) {
                continue;
            }
            let [horizontal, depth, vertical] = projection(n);
            let offset = |i| (f32::from(i) + 0.5) * size - STEP * 0.5;
            for z in 0..count {
                for x in 0..count {
                    let mut delta = [0.; 3];
                    delta[horizontal] = offset(x);
                    delta[vertical] = offset(z);
                    delta[depth] =
                        -(n[horizontal] * offset(x) + n[vertical] * offset(z)) / n[depth];
                    points.push((add(at, delta), n, area / f32::from(count).powi(2), color));
                }
            }
        }
    }
}

fn nearby(obj: &Object, eye: V3, half: f32) -> bool {
    !obj.hidden && overlaps(obj.bounds, eye, half)
}

fn overlaps(bounds: crate::Bounds, eye: V3, half: f32) -> bool {
    (0..3).all(|a| (eye[a] - bounds.center[a]).abs() <= half + bounds.half[a])
}

#[derive(Clone, Copy)]
struct Texture<'a> {
    surface: Surface,
    atlas: &'a MaterialAtlas,
    linear: &'a [f32],
    distant_mean: Option<u32>,
}

// Project one full UV repeat into the ground grid. Keep point samples
// for small charts and for strips that still resolve along either axis.
fn tile_fits_sample(face: [Vertex; 3], ab: V3, ac: V3, axes: [usize; 2], step: f32) -> bool {
    let delta = |v: Vertex| [v.uv[0] - face[0].uv[0], v.uv[1] - face[0].uv[1]];
    let [u1, v1] = delta(face[1]);
    let [u2, v2] = delta(face[2]);
    let det = (u1 * v2 - u2 * v1).abs();
    det >= 1. && axes.into_iter().all(|i| {
        (ab[i] * v2 - ac[i] * v1).abs() + (ac[i] * u1 - ab[i] * u2).abs() <= step * det
    })
}

impl MaterialAtlas {
    pub(crate) fn diffuse_mean(&self, surface: Surface) -> V3 {
        static LINEAR: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
        let [x, y, width, height] = surface.color;
        if width == 0 || height == 0 { return [1.; 3]; }
        let constant = 1. - surface.metallic.clamp(0., 1.);
        let fallback = [0.35 * constant; 3];
        if self.rgba.is_empty() || width > self.width.saturating_sub(x)
            || height > self.height.saturating_sub(y) {
            return fallback;
        }
        let linear = LINEAR.get_or_init(crate::gltf_draw::srgb_lut);
        let mapped = surface.material_flags & MAT_ALPHA_METAL != 0;
        let mut sum = [0.0_f64; 3];
        let stride = usize::try_from(self.width).unwrap_or(0);
        let left = usize::try_from(x).unwrap_or(0);
        let span = usize::try_from(width).unwrap_or(0);
        let pixels = self.rgba.as_chunks::<4>().0;
        for row in y..y + height {
            let from = usize::try_from(row).unwrap_or(0) * stride + left;
            let Some(line) = pixels.get(from..from + span) else { return fallback };
            for pixel in line {
                let diffuse = if mapped { 1. - f32::from(pixel[3]) / 255. } else { constant };
                for i in 0..3 {
                    sum[i] += f64::from(linear[usize::from(pixel[i])] * diffuse);
                }
            }
        }
        let count = f64::from(width) * f64::from(height);
        sum.map(|v| genos_math::f32_from_f64(v / count))
    }
}

impl Texture<'_> {
    fn diffuse(self, uv: [f32; 2], color: V3) -> V3 {
        let [x, y, width, height] = self.surface.color;
        if width == 0 || height == 0 {
            return color;
        }
        let texel = |v: f32, size: u32| {
            let span = u16::try_from(size).unwrap_or(u16::MAX);
            u32::try_from(floor_i32((v - v.floor()) * f32::from(span)))
                .unwrap_or_default()
                .min(size - 1)
        };
        let row = y + texel(uv[1], height);
        let col = x + texel(uv[0], width);
        if row >= self.atlas.height || col >= self.atlas.width {
            return color;
        }
        let index = u64::from(row) * u64::from(self.atlas.width) + u64::from(col);
        let Ok(at) = usize::try_from(index * 4) else {
            return color;
        };
        let Some(p) = self.atlas.rgba.get(at..at + 4) else {
            return color;
        };
        let metal = if self.surface.material_flags & MAT_ALPHA_METAL != 0 {
            f32::from(p[3]) / 255.0
        } else {
            self.surface.metallic
        };
        std::array::from_fn(|i| color[i] * self.linear[usize::from(p[i])] * (1.0 - metal))
    }
}

// An outdoor scene hides the analytic floor. Keeping its placeholder
// in the field would span the brick directory all the way to the map origin.
fn hidden_floor(world: &World) -> bool {
    world.objects.iter().any(|o| {
        o.hidden && !o.affects_light && matches!(o.kind, DrawKind::Fixed(crate::FixedPart::Floor))
    })
}

fn enabled(world: &World) -> bool {
    crate::gate::guard(crate::TERRAIN_BOUNCE)
        && (!world.landscape.is_empty()
            || world.terrain_horizon_m > 0.0
            || world
                .surfaces
                .iter()
                .any(|s| s.material_flags & MAT_TERRAIN != 0))
}

pub(crate) fn ground_key(world: &World, eye: V3, distant: &[V3]) -> u64 {
    geometry_key(world, Some(eye), distant)
}

pub(crate) fn geometry_key(world: &World, eye: Option<V3>, distant: &[V3]) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    if !enabled(world) {
        return 0;
    }
    let mut hash = DefaultHasher::new();
    // Only switching modes changes the local sample selection. Clouds
    // moving within a weather field must not rebuild geometry.
    if eye.is_some() && world.weather.is_some() {
        true.hash(&mut hash);
    }
    hidden_floor(world).hash(&mut hash);
    world.color_atlas.key.hash(&mut hash);
    for caster in &world.landscape {
        if caster.plant.is_some() { continue; }
        // Match GroundSnapshot::capture_cached. A remote animated prop
        // outside every sampled region cannot affect this ground field.
        let Some(object) = world.objects.get(caster.object).filter(|o| {
            // The roof index (no eye) still covers the entire landscape.
            eye.map_or(!o.hidden, |at| nearby(o, at, half_extent(false)))
                || distant.iter().any(|&at| nearby(o, at, half_extent(true)))
        }) else {
            continue;
        };
        if let DrawKind::Mesh {
            pose,
            color,
            surface,
            ..
        } = &object.kind
        {
            caster.key.hash(&mut hash);
            caster.surface_owner().hash(&mut hash);
            pose.map(f32::to_bits).hash(&mut hash);
            color.map(f32::to_bits).hash(&mut hash);
            if let Some(index) = surface {
                let material = world.surfaces[*index];
                material.color.hash(&mut hash);
                material.two_sided.hash(&mut hash);
                material.metallic.to_bits().hash(&mut hash);
                material.material_flags.hash(&mut hash);
            }
        }
    }
    for obj in &world.objects {
        let local = eye.is_some_and(|at| nearby(obj, at, half_extent(false)));
        match &obj.kind {
            DrawKind::Terrain { patch, blend, .. }
                if local || (patch.is_regional() && distant.iter().any(|&at| nearby(obj, at, half_extent(true)))) => {
                patch.key.hash(&mut hash);
                blend.to_bits().hash(&mut hash);
            }
            DrawKind::Mesh {
                surface: Some(index),
                vertices,
                pose,
                color,
                colors,
                ..
            } if (local || distant.iter().any(|&at| nearby(obj, at, half_extent(true))))
                && world.surfaces[*index].material_flags & MAT_TERRAIN != 0 => {
                pose.map(f32::to_bits).hash(&mut hash);
                color.map(f32::to_bits).hash(&mut hash);
                for v in vertices.iter().chain(colors.iter()) {
                    v.map(f32::to_bits).hash(&mut hash);
                }
            }
            DrawKind::Fixed(_)
            | DrawKind::Terrain { .. }
            | DrawKind::Mesh { .. }
            | DrawKind::SkinnedMesh { .. }
            | DrawKind::Particles { .. }
            | DrawKind::Shader { .. } => {}
        }
    }
    hash.finish()
}

#[cfg(test)]
mod tests {
    use super::{GroundRaster, SampleSource, Vertex};
    use crate::cone_field::{FieldVoxels, WHOLE_FINEST};
    use crate::{Bounds, DrawKind, Object, Surface, World, MAT_TERRAIN};
    use genos_scene::{Floor, Scene, Vec3};

    #[test]
    fn stacked_surfaces_keep_disjoint_owner_and_link_indices() {
        let mut raster = GroundRaster::default();
        for (depth, owner) in [(1., 7), (2., u16::MAX)] {
            let face = [[0., 0.], [0.5, 0.], [0., 0.5]].map(|[x, y]| Vertex {
                pos: [x, y, depth],
                color: [1.; 3],
                uv: [0.; 2],
            });
            raster.triangle(face, None, SampleSource::Mesh(owner));
        }
        let mut bytes = Vec::new();
        let count = raster.resolve().append_visibility(&mut bytes);
        assert!(count >= 2);
        let word = |i: usize| u32::from_le_bytes(std::array::from_fn(|j| bytes[i * 4 + j]));
        let plane = 128 * 128;
        let head = word(7 + 4 * plane);
        let record = |id: u32| {
            assert!((1..=count).contains(&id));
            7 + 7 * plane + 10 * usize::try_from(id - 1).unwrap_or_default()
        };
        let near = record(head);
        assert_eq!(word(near + 2), 1_f32.to_bits());
        assert_eq!(word(near + 9) >> 16, 7);
        let far = record(word(near + 9) & 0xffff);
        assert_eq!(word(far + 2), 2_f32.to_bits());
        assert_eq!(word(far + 9), 0xffff_0000);
    }

    #[test]
    fn checkerboard_reflects_linear_light_without_neighbor_bleed() {
        let mut pixels = Vec::new();
        for y in 0..8 {
            pixels.extend([255, 0, 0, 255]);
            for x in 0..8 {
                let v = if (x + y) % 2 == 0 { 255 } else { 0 };
                pixels.extend([v, v, v, v]);
            }
            pixels.extend([0, 255, 0, 255]);
        }
        let atlas = crate::MaterialAtlas::from_rgba(10, 8, pixels);
        let mut tile = Surface {
            color: [1, 0, 8, 8], metallic: 0.25, ..Surface::default()
        };
        let mean = atlas.diffuse_mean(tile);
        assert_eq!(mean.map(f32::to_bits), [0.375_f32.to_bits(); 3]);
        let linear = crate::gltf_draw::srgb_lut();
        let texture = super::Texture {
            surface: tile,
            atlas: &atlas,
            linear: &linear,
            distant_mean: Some(crate::mesh_field::pack_rgb9e5(mean)),
        };
        for (width, expected) in [(1., 0.375_f32), (2., 0.75_f32)] {
            let mut raster = GroundRaster { distant: true, ..GroundRaster::default() };
            let face = [[0., 0.], [0., 2.], [2., 0.]].map(|[x, z]| Vertex {
                pos: [x, 0., z],
                color: [1.; 3],
                uv: [x / width, z],
            });
            raster.triangle(face, Some(texture), SampleSource::Mesh(1));
            let (_, (_, _, _, sample), _) = raster.hits[0];
            assert_eq!(sample.map(f32::to_bits), [expected.to_bits(); 3]);
        }
        tile.material_flags |= crate::MAT_ALPHA_METAL;
        assert_eq!(atlas.diffuse_mean(tile).map(f32::to_bits), [0; 3]);
    }

    #[test]
    fn crowded_visibility_keeps_nearest_surfaces_in_either_draw_order() {
        // A stack of decks exceeds the link budget. Check the actual
        // uploaded columns at large world coordinates in both draw orders.
        let mut ground = super::Ground {
            origin: [-80_896., 40., 74_400.],
            weather: true,
            underside_samples: 4 * 128 * 128,
            ..super::Ground::default()
        };
        let centre = super::add(ground.origin, [16.; 3]);
        for deck in -4_i16..4 {
            for x in -64_i16..64 {
                for z in -64_i16..64 {
                    let offset = |i| (f32::from(i) + 0.5) * super::STEP;
                    let at = super::add(centre, [offset(x), f32::from(deck) * 2., offset(z)]);
                    let up = if deck < 0 { 1. } else { -1. };
                    ground.samples.push((at, [0., up, 0.], 1., [1.; 3]));
                    ground.sources.push(SampleSource::Mesh(0));
                }
            }
        }
        let mut distances: Vec<_> = ground.samples.iter().map(|p| {
            let d = super::sub(p.0, centre);
            super::dot(d, d)
        }).collect();
        distances.sort_unstable_by(f32::total_cmp);
        let first_missing = distances[super::MAX_SURFACES];
        let expected = distances.partition_point(|&d| d < first_missing);
        for _ in 0..2 {
            let mut bytes = Vec::new();
            let count = usize::try_from(ground.append_visibility(&mut bytes)).unwrap_or(0);
            assert_eq!(count, expected);
            let word = |i: usize| f32::from_le_bytes(std::array::from_fn(|j| bytes[i * 4 + j]));
            assert_eq!(word(6), first_missing.sqrt());
            for i in 0..count {
                let start = 7 + 7 * 128 * 128 + 10 * i;
                let at = std::array::from_fn(|axis| word(start + axis));
                let delta = super::sub(at, centre);
                assert!(super::dot(delta, delta) < first_missing);
            }
            ground.samples.reverse();
        }
        // In legacy mode 90 by 90 on eight decks fits the 16-bit
        // directory. The next complete square (92 by 92) does not.
        ground.weather = false;
        let mut bytes = Vec::new();
        assert_eq!(ground.append_visibility(&mut bytes), 90 * 90 * 8);
        let word = |i: usize| f32::from_le_bytes(std::array::from_fn(|j| bytes[i * 4 + j]));
        assert_eq!(word(6), -4.75);
        for i in 0..90 * 90 * 8 {
            let start = 7 + 7 * 128 * 128 + 10 * i;
            for axis in [0, 2] {
                assert!((word(start + axis) - centre[axis]).abs() < 11.25);
            }
        }
    }

    #[test]
    fn both_faces_of_thin_panels_survive_on_every_axis_and_clip_level() {
        // A 7.5 cm wall is thinner than the spacing used to merge floor
        // overlays. Its two finishes still face different rooms.
        for axis in 0..3 {
            let mut raster = GroundRaster {
                origin: [-16.; 3],
                ..GroundRaster::default()
            };
            for (side, distance) in [(1., 0.075), (-1., 0.)] {
                let corners = [[0., 0.], [0.25, 0.], [0.25, 0.25], [0., 0.25]];
                let mut indices = [0, 1, 2, 0, 2, 3];
                if side < 0. {
                    indices.reverse();
                }
                for triangle in indices.as_chunks::<3>().0 {
                    let face = triangle.map(|i| {
                        let mut pos = [0.; 3];
                        pos[axis] = distance;
                        pos[(axis + 1) % 3] = corners[i][0];
                        pos[(axis + 2) % 3] = corners[i][1];
                        Vertex {
                            pos,
                            color: [distance; 3],
                            uv: [0.; 2],
                        }
                    });
                    raster.triangle(face, None, SampleSource::Mesh(1));
                }
            }
            let ground = raster.resolve();
            assert_eq!(ground.samples.len(), 2, "shared diagonals counted twice");
            assert_eq!(ground.lower_samples, 0);
            assert_eq!(ground.side_samples, if axis == 1 { 0 } else { 2 });
            assert_eq!(ground.underside_samples, usize::from(axis == 1));
            for level in crate::cone_field::FIELD_FINEST..=WHOLE_FINEST {
                let mut points = Vec::new();
                ground.extend(&mut points, level, None);
                let mut areas = [0.; 2];
                for (at, normal, area, color) in points {
                    let front = normal[axis] > 0.;
                    let depth = if front { 0.075 } else { 0. };
                    assert!((at[axis] - depth).abs() < 1.0e-5);
                    assert!((color[0] - depth).abs() < 1.0e-5);
                    areas[usize::from(front)] += area;
                }
                assert_eq!(areas, [0.0625; 2]);
            }
        }
    }

    #[test]
    fn a_roof_and_a_platform_keep_one_floor_above_the_gravel_in_either_draw_order() {
        // The gravel and the panel span a voxel boundary but are only 3 cm apart.
        let mut heights = [-0.01, 0.004, 0.02, 2.0, 5.0];
        for _ in 0..2 {
            let mut raster = GroundRaster {
                origin: [-16.; 3],
                ..GroundRaster::default()
            };
            for y in heights {
                let face = [[0., y, 0.25], [0.25, y, 0.25], [0.25, y, 0.]].map(|pos| Vertex {
                    pos,
                    color: [y + 0.1; 3],
                    uv: [0.; 2],
                });
                raster.triangle(face, None, SampleSource::Terrain);
            }
            let ground = raster.resolve();
            assert_eq!(ground.lower_samples, 2);
            let colours: Vec<_> = ground.samples.iter().map(|point| point.3[0]).collect();
            assert_eq!(colours, [5.1, 2.1, 0.02 + 0.1]);
            heights.reverse();
        }
    }

    fn regional_ground() -> (World, [f32; 3]) {
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 0.01,
            half_z: 0.01,
            color: [0.; 3],
        }));
        world.objects[0].hidden = true;
        world.objects[0].affects_light = false;
        let surface = world.surfaces.len();
        world.surfaces.push(Surface {
            material_flags: MAT_TERRAIN,
            ..Surface::default()
        });
        let center = [-12_240., 207., -16_384.];
        let corners = [[-128., 128.], [128., 128.], [128., -128.], [-128., -128.]];
        let vertices = [0, 1, 2, 0, 2, 3].map(|i| {
            let [x, z] = corners[i];
            [center[0] + x, center[1], center[2] + z]
        });
        world.objects.push(Object {
            hidden: false,
            affects_light: false,
            bounds: Bounds {
                center,
                half: [128., 0.1, 128.],
            },
            kind: DrawKind::Mesh {
                vertices: vertices.to_vec().into(),
                normals: Default::default(),
                texcoords: Default::default(),
                color: [1.; 3],
                colors: vec![[0.75, 0.5, 0.25]; 6].into(),
                pose: crate::identity_pose(),
                emission: [0.; 3],
                surface: Some(surface),
            },
        });
        let eye = [center[0], center[1] + 1.6, center[2]];
        (world, eye)
    }

    #[test]
    fn foliage_and_oversized_object_indices_do_not_alias_other_reflectors() {
        let (mut world, _) = regional_ground();
        world.register_landscape(1);
        let caster = &mut world.landscape[0];
        for (index, expected) in [(0, 1), (65_534, u16::MAX), (65_535, 0), (65_536, 0)] {
            caster.object = index;
            assert_eq!(caster.surface_owner(), expected);
        }
        caster.object = 0;
        caster.plant = Some(1);
        assert_eq!(caster.surface_owner(), 0);
    }

    #[test]
    fn changing_weather_only_reselects_local_surfaces_on_enable_and_disable() -> Result<(), String> {
        use genos_scene::weather::{Column, WeatherGrid};
        let (mut world, eye) = regional_ground();
        let key = |world: &World| super::ground_key(world, eye, &[]);
        let legacy = key(&world);
        let distant = super::geometry_key(&world, None, &[]);
        let mut wet = Column::new(0., 20., 8., [0.; 2]);
        let mut active = None;
        for liquid in [0., 0.25] {
            wet.layers[3].liquid_g_kg = liquid;
            world.set_weather(Some(&WeatherGrid::new([0.; 2], [1, 1], 256., vec![wet])?))?;
            assert_ne!(key(&world), legacy);
            assert_eq!(*active.get_or_insert(key(&world)), key(&world));
            assert_eq!(super::geometry_key(&world, None, &[]), distant);
            assert!(super::GroundSnapshot::capture(&world, eye, &[]).resolve(eye, false).weather);
        }
        world.set_weather(None)?;
        assert_eq!(key(&world), legacy);
        assert!(!super::GroundSnapshot::capture(&world, eye, &[]).resolve(eye, false).weather);
        Ok(())
    }

    #[test]
    fn motion_invalidates_only_fields_that_sample_the_caster() {
        let (mut world, eye) = regional_ground();
        world.register_landscape(1);
        let remote = [0.; 3];
        let outside = super::ground_key(&world, remote, &[]);
        let local = super::ground_key(&world, eye, &[]);
        let distant = super::ground_key(&world, remote, &[eye]);
        if let DrawKind::Mesh { pose, .. } = &mut world.objects[1].kind {
            pose[12] += 1.;
        }
        assert_eq!(outside, super::ground_key(&world, remote, &[]));
        assert_ne!(local, super::ground_key(&world, eye, &[]));
        assert_ne!(distant, super::ground_key(&world, remote, &[eye]));
        world.objects[1].bounds.center = remote;
        assert_ne!(outside, super::ground_key(&world, remote, &[]));
    }

    #[test]
    fn successive_jobs_reuse_vertices_but_refresh_pose_and_drop_distant_meshes() {
        let (mut world, eye) = regional_ground();
        world.register_landscape(1);
        let mut cache = super::GroundMeshes::default();
        let away = [0.; 3];
        let first = super::GroundSnapshot::capture_cached(&world, away, &[eye], &mut cache);
        let _ = super::GroundSnapshot::capture_cached(&world, away, &[], &mut cache);
        if let DrawKind::Mesh { pose, .. } = &mut world.objects[1].kind {
            pose[12] += 1.;
        }
        let next = super::GroundSnapshot::capture_cached(&world, away, &[eye], &mut cache);
        assert!(std::sync::Arc::ptr_eq(&first.casters[0].mesh, &next.casters[0].mesh));
        assert_ne!(first.casters[0].pose.map(f32::to_bits), next.casters[0].pose.map(f32::to_bits));
        let _ = super::GroundSnapshot::capture_cached(&world, away, &[away], &mut cache);
        assert!(cache.0.is_empty());
    }

    #[test]
    fn repeated_casters_share_only_their_local_geometry() {
        let (mut world, eye) = regional_ground();
        world.register_landscape(1);
        let mut copy = world.objects[1].clone();
        if let DrawKind::Mesh { pose, color, surface, .. } = &mut copy.kind {
            pose[12] += 4.;
            *color = [0.25; 3];
            *surface = None;
        }
        copy.bounds.center[0] += 4.;
        world.objects.push(copy);
        world.register_landscape(2);
        let input = super::GroundSnapshot::capture(&world, eye, &[]);
        let first = &input.casters[0];
        let second = &input.casters[1];
        assert!(std::sync::Arc::ptr_eq(&first.mesh, &second.mesh));
        assert_eq!([first.owner, second.owner], [2, 3]);
        assert_ne!(first.pose.map(f32::to_bits), second.pose.map(f32::to_bits));
        assert_ne!(first.color.map(f32::to_bits), second.color.map(f32::to_bits));
        assert!(first.material.is_some() && second.material.is_none());
    }

    #[test]
    fn a_caster_rechecks_roof_area_after_a_change_in_sidedness() {
        let (mut world, _) = regional_ground();
        world.register_landscape(1);
        let DrawKind::Mesh { surface: Some(index), .. } = world.objects[1].kind else { unreachable!() };
        world.surfaces[index].two_sided = false;
        assert!(GroundRaster::roofs(&world).is_empty());
        world.surfaces[index].two_sided = true;
        assert_eq!(GroundRaster::roofs(&world).len(), 1);
        world.surfaces[index].two_sided = false;
        assert!(GroundRaster::roofs(&world).is_empty());
    }

    #[test]
    fn a_lighting_job_can_finish_after_the_stream_evicts_its_tiles() {
        let (mut world, eye) = regional_ground();
        // Distant lighting retains the ground under a roof.
        let mut roof = world.objects[1].clone();
        if let DrawKind::Mesh { vertices, surface, .. } = &mut roof.kind {
            *surface = None;
            let vertices = std::sync::Arc::make_mut(vertices);
            vertices.reverse();
            for point in vertices {
                point[1] += 4.;
            }
        }
        roof.bounds.center[1] += 4.;
        world.objects.push(roof);
        world.register_landscape(2);
        let DrawKind::Mesh { vertices, colors, surface: Some(surface), .. } = &world.objects[1].kind else {
            unreachable!()
        };
        let unique = [0, 1, 2, 5].map(|i| {
            crate::TerrainVertex::regional(vertices[i], [0., 1., 0.], colors[i], [-1.; 2])
        });
        let Some(patch) = crate::TerrainPatch::regional(unique.to_vec(), &[0, 1, 2, 0, 2, 3]) else {
            unreachable!()
        };
        world.objects[1].kind = DrawKind::Terrain { patch, surface: *surface, blend: 0.0 };
        let away = [eye[0] + 512., eye[1], eye[2]];
        world.color_atlas = crate::MaterialAtlas::from_rgba(1, 1, vec![7; 4]);
        let missed = super::GroundSnapshot::capture(&world, away, &[]);
        assert!(missed.terrain.is_empty());
        let snapshot = super::GroundSnapshot::capture(&world, away, &[eye, eye]);
        assert_eq!(snapshot.terrain.len(), 1);
        let (DrawKind::Terrain { patch: saved, .. }, DrawKind::Terrain { patch: live, .. }) =
            (&snapshot.terrain[0].kind, &world.objects[1].kind) else { unreachable!() };
        assert!(std::sync::Arc::ptr_eq(&saved.vertices, &live.vertices));
        assert_eq!(snapshot.atlas.rgba.as_ptr(), world.color_atlas.rgba.as_ptr());
        world.color_atlas = crate::MaterialAtlas::empty();
        assert_eq!(snapshot.atlas.rgba.as_slice(), &[7; 4]);
        world.objects.clear();
        assert_eq!(snapshot.resolve(away, false).count(), 0);
        let sheltered = snapshot.resolve(eye, true);
        assert!(sheltered.underside_samples > 0);
        assert!(sheltered.count() > 0);
    }

    #[test]
    fn terrain_colour_invalidates_only_fields_that_sample_the_tile() {
        let (mut world, eye) = regional_ground();
        let outside = [eye[0] + 512., eye[1], eye[2]];
        let edge = [eye[0] + 180., eye[1], eye[2]];
        let local = super::ground_key(&world, eye, &[]);
        let far = super::ground_key(&world, outside, &[edge]);
        let missed = super::ground_key(&world, edge, &[outside]);
        let Some(DrawKind::Mesh { colors, .. }) = world.objects.last_mut().map(|o| &mut o.kind) else {
            unreachable!()
        };
        std::sync::Arc::make_mut(colors).fill([0.; 3]);
        assert_ne!(local, super::ground_key(&world, eye, &[]));
        assert_ne!(far, super::ground_key(&world, outside, &[edge]));
        assert_eq!(missed, super::ground_key(&world, edge, &[outside]));
    }

    #[test]
    fn distant_regional_ground_keeps_its_colour_in_a_local_field() {
        let (world, eye) = regional_ground();
        let input = super::GroundSnapshot::capture(&world, eye, &[]);
        let ground = input.resolve(eye, false);
        let field = FieldVoxels::with_ground(&world.scene, None, eye, false, &ground);
        assert!(!field.cells.is_empty());
        for ((level, _), cell) in &field.cells {
            if *level == WHOLE_FINEST {
                let rgb = crate::cone_field::mean_albedo(cell);
                assert!(rgb[0] > rgb[1] && rgb[1] > rgb[2]);
            }
        }
        let packed = field.brick();
        assert!(
            packed.table.len() * 4 < 1024 * 1024,
            "the hidden floor stretched the brick table to the origin"
        );
    }
}
