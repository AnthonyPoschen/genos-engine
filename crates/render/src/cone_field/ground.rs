//! Near-ground reflectance for the cone field. Rasterize in world XZ, so
//! turning the camera never removes the source of a wall's indirect light.
use super::{add, cross, dot, normalize, sub, voxel_size, FieldPoint, V3, WHOLE_FINEST};
use crate::{
    cache_probe::floor_i32, DrawKind, MaterialAtlas, Object, Surface, World, MAT_ALPHA_METAL,
    MAT_TERRAIN,
};

// Match the coarsest clip volume. One column owns the uppermost
// upward-facing sample, including where a yard overlays the heightfield.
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
    samples: Vec<Option<FieldPoint>>,
}

impl Ground {
    pub(crate) fn count(&self) -> usize {
        self.samples.iter().flatten().count()
    }

    pub(crate) fn capture(world: &World, eye: V3) -> Self {
        let origin = eye.map(|v| (v / STEP).floor() * STEP - HALF);
        if !enabled(world) {
            return Self::default();
        }
        let mut grid = Self {
            omit_floor: hidden_floor(world),
            origin,
            samples: Vec::new(),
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
                        grid.triangle(vertices, None);
                    }
                }
                DrawKind::Mesh {
                    surface: Some(s), ..
                } if world.surfaces[*s].material_flags & MAT_TERRAIN != 0 => {
                    grid.mesh(obj, None);
                }
                DrawKind::Fixed(_)
                | DrawKind::Mesh { .. }
                | DrawKind::SkinnedMesh { .. }
                | DrawKind::Particles { .. }
                | DrawKind::Shader { .. } => {}
            }
        }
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
            grid.mesh(obj, texture);
        }
        grid
    }

    fn mesh(&mut self, obj: &Object, texture: Option<Texture<'_>>) {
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
            self.triangle(face, texture);
        }
    }

    fn triangle(&mut self, face: [Vertex; 3], texture: Option<Texture<'_>>) {
        let [start, second, third] = face.map(|v| sub(v.pos, self.origin));
        let ab = sub(second, start);
        let ac = sub(third, start);
        let projected = cross(ab, ac);
        if projected[1] <= 0.0 {
            return;
        }
        let normal = normalize(projected);
        if normal[1] < MIN_UP {
            return;
        }
        let range = |axis: usize| {
            let index = |n: f32| {
                u16::try_from(floor_i32(n / STEP).clamp(0, i32::from(SIDE))).unwrap_or(SIDE)
            };
            index(start[axis].min(second[axis]).min(third[axis]))
                ..index(start[axis].max(second[axis]).max(third[axis]) + STEP)
        };
        let xs = range(0);
        let zs = range(2);
        if xs.is_empty() || zs.is_empty() {
            return;
        }
        if self.samples.is_empty() {
            self.samples.resize(usize::from(SIDE).pow(2), None);
        }
        for row in zs {
            let dz = (f32::from(row) + 0.5) * STEP - start[2];
            for column in xs.clone() {
                let dx = (f32::from(column) + 0.5) * STEP - start[0];
                let u = (ac[0] * dz - ac[2] * dx) / projected[1];
                let v = (ab[2] * dx - ab[0] * dz) / projected[1];
                let w = 1.0 - u - v;
                if u.min(v).min(w) < -1.0e-5 {
                    continue;
                }
                let height = start[1] + u * ab[1] + v * ac[1];
                if !(0.0..2.0 * HALF).contains(&height) {
                    continue;
                }
                let local = [
                    (f32::from(column) + 0.5) * STEP,
                    height,
                    (f32::from(row) + 0.5) * STEP,
                ];
                let at = add(self.origin, local);
                let slot =
                    &mut self.samples[usize::from(row) * usize::from(SIDE) + usize::from(column)];
                if slot.is_some_and(|(old, ..)| old[1] > at[1]) {
                    continue;
                }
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
                *slot = Some((at, normal, coverage * STEP * STEP / normal[1], color));
            }
        }
    }

    pub(super) fn extend(&self, points: &mut Vec<FieldPoint>, level: u8, bounds: Option<(V3, V3)>) {
        if level == WHOLE_FINEST {
            points.extend(self.samples.iter().flatten().copied());
            return;
        }
        let size = voxel_size(level);
        let count = 1u16 << (WHOLE_FINEST - 1 - level);
        for &(at, n, area, color) in self.samples.iter().flatten() {
            if bounds.is_some_and(|(lo, hi)| {
                (0..3).any(|a| at[a] < lo[a] - STEP || at[a] > hi[a] + STEP)
            }) {
                continue;
            }
            let offset = |i| (f32::from(i) + 0.5) * size - STEP * 0.5;
            for z in 0..count {
                for x in 0..count {
                    let dy = -(n[0] * offset(x) + n[2] * offset(z)) / n[1];
                    points.push((
                        add(at, [offset(x), dy, offset(z)]),
                        n,
                        area / f32::from(count).powi(2),
                        color,
                    ));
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
    use super::Ground;
    use crate::cone_field::{FieldVoxels, WHOLE_FINEST};
    use crate::{Bounds, DrawKind, Object, Surface, World, MAT_TERRAIN};
    use genos_scene::{Floor, Scene, Vec3};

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
        let ground = Ground::capture(&world, eye);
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
