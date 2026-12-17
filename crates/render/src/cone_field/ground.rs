//! Nearby terrain and opaque landscape models. Rasterize in world space, so
//! turning the camera never removes the source of a wall's indirect light.
use super::{add, cross, dot, normalize, sub, voxel_size, FieldPoint, V3, WHOLE_FINEST};
use crate::{
    cache_probe::floor_i32, DrawKind, MaterialAtlas, Object, Surface, World, MAT_ALPHA_METAL,
    MAT_TERRAIN,
};

// Match the coarsest clip volume in all three axes.
const SIDE: u16 = 128;
const STEP: f32 = 0.25;
const HALF: f32 = 16.0;
const FADE: f32 = 6.0;
const MIN_UP: f32 = 0.5;

#[derive(Clone, Copy)]
struct Vertex {
    pos: V3,
    color: V3,
    uv: [f32; 2],
}

#[derive(Default)]
pub(crate) struct Ground {
    pub(super) omit_floor: bool,
    origin: V3,
    samples: Vec<FieldPoint>,
    terrain: Vec<bool>,
    pub(crate) lower_samples: usize,
    pub(crate) side_samples: usize,
    pub(crate) underside_samples: usize,
}

#[derive(Default)]
pub(crate) struct GroundRaster {
    omit_floor: bool,
    origin: V3,
    hits: Vec<(Column, FieldPoint, bool)>,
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

impl GroundRaster {
    pub(crate) fn capture(world: &World, eye: V3) -> Self {
        let origin = eye.map(|v| (v / STEP).floor() * STEP - HALF);
        if !enabled(world) {
            return Self::default();
        }
        let mut grid = Self {
            omit_floor: hidden_floor(world),
            origin,
            hits: Vec::new(),
        };
        let linear = crate::gltf_draw::srgb_lut();
        for obj in world.objects.iter().filter(|o| nearby(o, eye)) {
            match &obj.kind {
                DrawKind::Terrain { patch, blend, .. } => {
                    for face in patch.vertices.as_chunks::<3>().0 {
                        let vertices = face.map(|v| {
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
                        grid.triangle(vertices, None, false);
                    }
                }
                DrawKind::Mesh {
                    surface: Some(s), ..
                } if world.surfaces[*s].material_flags & MAT_TERRAIN != 0 => {
                    grid.mesh(obj, None, false);
                }
                DrawKind::Fixed(_)
                | DrawKind::Mesh { .. }
                | DrawKind::SkinnedMesh { .. }
                | DrawKind::Particles { .. }
                | DrawKind::Shader { .. } => {}
            }
        }
        let all_faces = crate::gate::guard(crate::LANDSCAPE_FACES);
        for caster in &world.landscape {
            let Some(obj) = world.objects.get(caster.object).filter(|o| nearby(o, eye)) else {
                continue;
            };
            let DrawKind::Mesh { surface, .. } = &obj.kind else {
                continue;
            };
            let texture = surface.map(|i| Texture {
                atlas: &world.color_atlas,
                surface: world.surfaces[i],
                linear: &linear,
            });
            grid.mesh(obj, texture, all_faces);
        }
        grid
    }

    fn mesh(&mut self, obj: &Object, texture: Option<Texture<'_>>, all_faces: bool) {
        let DrawKind::Mesh {
            vertices,
            pose,
            color,
            colors,
            texcoords,
            ..
        } = &obj.kind
        else {
            return;
        };
        for (i, tri) in vertices.as_chunks::<3>().0.iter().enumerate() {
            let face = std::array::from_fn(|j| {
                let index = 3 * i + j;
                Vertex {
                    pos: crate::world::transform_pose(pose, tri[j]),
                    color: colors.get(index).copied().unwrap_or(*color),
                    uv: texcoords.get(index).copied().unwrap_or_default(),
                }
            });
            self.triangle(face, texture, all_faces);
        }
    }

    fn triangle(&mut self, face: [Vertex; 3], texture: Option<Texture<'_>>, all_faces: bool) {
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
                u16::try_from(floor_i32(n / STEP).clamp(0, i32::from(SIDE))).unwrap_or(SIDE)
            };
            index(start[axis].min(second[axis]).min(third[axis]))
                ..index(start[axis].max(second[axis]).max(third[axis]) + STEP)
        };
        let xs = range(horizontal);
        let zs = range(vertical);
        if xs.is_empty() || zs.is_empty() {
            return;
        }
        if self.hits.is_empty() {
            self.hits.reserve(usize::from(SIDE).pow(2));
        }
        let centre = |index: u16| (f32::from(index) + 0.5) * STEP;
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
                if !(0.0..2.0 * HALF).contains(&distance) {
                    continue;
                }
                let mut local = [0.; 3];
                local[horizontal] = centre(column);
                local[depth] = distance;
                local[vertical] = centre(row);
                let at = add(self.origin, local);
                let weights = [w, u, v];
                let mut color =
                    std::array::from_fn(|i| dot(weights, face.map(|vert| vert.color[i])));
                if let Some(tex) = texture {
                    let uv = std::array::from_fn(|i| dot(weights, face.map(|vert| vert.uv[i])));
                    color = tex.diffuse(uv, color);
                }
                let edge = local
                    .into_iter()
                    .map(|v| v.min(2.0 * HALF - v))
                    .fold(HALF, f32::min);
                let t = (edge / FADE).clamp(0., 1.);
                let coverage = t * t * (3.0 - 2.0 * t);
                let area = coverage * STEP * STEP / facing.abs();
                let key = Column {
                    axis: depth,
                    negative: facing < 0.,
                    cell: row * SIDE + column,
                };
                self.hits.push((key, (at, normal, area, color), !all_faces));
                if all_faces && texture.is_some_and(|t| t.surface.two_sided) {
                    let opposite = Column {
                        negative: !key.negative,
                        ..key
                    };
                    self.hits
                        .push((opposite, (at, normal.map(|n| -n), area, color), false));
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
            omit_floor: self.omit_floor,
            samples: Vec::with_capacity(self.hits.len().min(usize::from(SIDE).pow(2))),
            ..Ground::default()
        };
        let mut previous = None;
        for (column, point, terrain) in self.hits.into_iter().rev() {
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
            ground.terrain.push(terrain);
        }
        ground
    }
}

impl Ground {
    // The coarse buffer ends with a directory of oriented surface columns.
    // Two 16-bit first hits per word, with zero for a blocked ray and
    // reserved codes above the sample range. Never upload a partial enclosure.
    pub(crate) fn append_visibility(&self, bytes: &mut Vec<u8>) -> u32 {
        let count = u32::try_from(self.samples.len()).unwrap_or(u32::MAX);
        if !crate::gate::guard(crate::LANDSCAPE_VISIBILITY)
            || self.side_samples + self.underside_samples == 0
            || count > 65532
        {
            return 0;
        }
        let plane = usize::from(SIDE).pow(2);
        let mut words = Vec::with_capacity(6 + plane * 7 + self.samples.len() * 10);
        words.extend(self.origin.map(f32::to_bits));
        words.push(count);
        // The seventh grid is the streamed terrain, absent from the mesh
        // tree. Bound traversal to the vertical span of its sloping cells.
        let mut low = f32::MAX;
        let mut high = f32::MIN;
        words.resize(6 + 7 * plane, 0);
        for (id, (&(at, normal, _, color), &terrain)) in (1..=count).zip(self.samples.iter().zip(&self.terrain)) {
            let [u, axis, v] = projection(normal);
            let cell = |i: usize| {
                usize::try_from(floor_i32((at[i] - self.origin[i]) / STEP))
                    .unwrap_or(0).min(usize::from(SIDE) - 1)
            };
            let side = 2 * axis + usize::from(normal[axis] < 0.);
            let offset = cell(v) * usize::from(SIDE) + cell(u);
            let column = 6 + plane * side + offset;
            if terrain {
                words[6 + 6 * plane + offset] = id;
                let half = 0.5 * STEP * (normal[0].abs() + normal[2].abs()) / normal[1];
                low = low.min(at[1] - half);
                high = high.max(at[1] + half);
            }
            let prev = words[column];
            words[column] = id;
            words.extend(at.map(f32::to_bits));
            words.extend(normal.map(f32::to_bits));
            words.extend(color.map(f32::to_bits));
            words.push(prev);
        }
        words[4] = low.to_bits();
        words[5] = high.to_bits();
        bytes.extend(words.into_iter().flat_map(u32::to_le_bytes));
        // Four clipping planes, direct and exchanged light, irradiance and
        // 128 packed first hits per sample (cone_landscape.glsl).
        bytes.resize(bytes.len() + self.samples.len() * (8 + 64) * 4, 0);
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

fn nearby(obj: &Object, eye: V3) -> bool {
    !obj.hidden
        && (0..3).all(|a| (eye[a] - obj.bounds.center[a]).abs() <= HALF + obj.bounds.half[a])
}

#[derive(Clone, Copy)]
struct Texture<'a> {
    surface: Surface,
    atlas: &'a MaterialAtlas,
    linear: &'a [f32],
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

pub(crate) fn ground_key(world: &World, eye: V3) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    if !enabled(world) {
        return 0;
    }
    let mut hash = DefaultHasher::new();
    hidden_floor(world).hash(&mut hash);
    world.color_atlas.key.hash(&mut hash);
    for caster in &world.landscape {
        let Some(object) = world.objects.get(caster.object).filter(|o| !o.hidden) else {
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
    for obj in world.objects.iter().filter(|o| nearby(o, eye)) {
        match &obj.kind {
            DrawKind::Terrain { patch, blend, .. } => {
                patch.key.hash(&mut hash);
                blend.to_bits().hash(&mut hash);
            }
            DrawKind::Mesh {
                surface: Some(index),
                vertices,
                colors,
                ..
            } if world.surfaces[*index].material_flags & MAT_TERRAIN != 0 => {
                for v in vertices.iter().chain(colors) {
                    v.map(f32::to_bits).hash(&mut hash);
                }
            }
            DrawKind::Fixed(_)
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
    use super::{GroundRaster, Vertex};
    use crate::cone_field::{FieldVoxels, WHOLE_FINEST};
    use crate::{Bounds, DrawKind, Object, Surface, World, MAT_TERRAIN};
    use genos_scene::{Floor, Scene, Vec3};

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
                    raster.triangle(face, None, true);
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
                raster.triangle(face, None, false);
            }
            let ground = raster.resolve();
            assert_eq!(ground.lower_samples, 2);
            let colours: Vec<_> = ground.samples.iter().map(|point| point.3[0]).collect();
            assert_eq!(colours, [5.1, 2.1, 0.02 + 0.1]);
            heights.reverse();
        }
    }

    #[test]
    fn distant_regional_ground_keeps_its_colour_in_a_local_field() {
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
                vertices: vertices.to_vec(),
                normals: vec![],
                texcoords: vec![],
                color: [1.; 3],
                colors: vec![[0.75, 0.5, 0.25]; 6],
                pose: crate::identity_pose(),
                emission: [0.; 3],
                surface: Some(surface),
            },
        });
        let eye = [center[0], center[1] + 1.6, center[2]];
        let ground = GroundRaster::capture(&world, eye).resolve();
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
