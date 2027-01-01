use crate::gate::{
    guard, CREST_FOAM, OCEAN_WAVES, WATERLINE, WATER_APPEARANCE, WATER_CLOCK, WATER_LIGHT,
    WATER_WAKE,
};
use crate::pack::GpuVertex;
use genos_math::f32_from_f64;
use genos_scene::water::{Water, WidePos};
use genos_scene::{Camera, Vec3, CAMERA_NEAR};

/// A body crossing the surface, in the same world coordinates as the camera.
/// The renderer subtracts the sampled current from the body's velocity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterMotion {
    pub center: Vec3,
    pub velocity: Vec3,
    /// Half the beam in meters.
    pub half_width: f32,
    /// Vertical extent on either side of the center in meters.
    pub half_height: f32,
}

// Match WAKE_CAP and Wake in reflections_water.frag.
pub(crate) const WAKE_CAP: usize = 6;

#[derive(Clone, Copy, Default)]
pub(crate) struct Wake {
    pub origin: [f32; 4],
    pub motion: [f32; 4],
}

impl WaterMotion {
    fn wake(&self, grid: &Grid<'_>) -> Option<Wake> {
        let p = self.center;
        let point = WidePos::new(f64::from(p.x), f64::from(p.y), f64::from(p.z));
        let sample = grid.water.sample(point, grid.seconds)?;
        let relative = self.velocity - sample.velocity;
        let speed = relative.x.hypot(relative.z);
        if !self.half_width.is_finite()
            || self.half_width <= 0.0
            || !self.half_height.is_finite()
            || sample.immersion.abs() >= self.half_height
            || !speed.is_finite()
            || speed < 0.15
        {
            return None;
        }
        let overlap = 1.0 - sample.immersion.abs() / self.half_height;
        Some(Wake {
            origin: [
                f32_from_f64(point.x - grid.eye.x),
                f32_from_f64(point.z - grid.eye.z),
                self.half_width,
                f32::from(u16::try_from(sample.region).ok()?),
            ],
            motion: [relative.x / speed, relative.z / speed, speed, overlap],
        })
    }
}

// Cover up to 360 km without changing the near-wave spacing. The single-ocean
// upload has 25 nodes, 14 per outer level and up to 3 lens nodes (water_data.glsl).
const AXIS_LEVELS: usize = 17;
const AXIS_CAP: usize = 252;
const WAVE_CAP: usize = 8;
const BED_AT: usize = 2 + WAVE_CAP * 2 + AXIS_CAP / 2;
const BED_SIDE: usize = genos_scene::water::BED_SIDE;
const TILES_AT: usize = BED_AT + 1 + (BED_SIDE * BED_SIDE).div_ceil(4);
pub(crate) const OCEAN_BLOCKS: usize = TILES_AT + 64 + 17 * 48;

#[derive(Clone)]
pub(crate) struct OceanGrid {
    pub blocks: Box<[[f32; 4]; OCEAN_BLOCKS]>,
    pub cells: u32,
}

#[derive(Clone, Default)]
pub(crate) struct WaterDraw {
    pub ocean: Option<OceanGrid>,
    pub ocean_shade: f32,
    pub light: WaterLight,
    pub wakes: [Wake; WAKE_CAP],
    pub first: u32,
    pub count: u32,
    pub immersion: f32,
    /// Local surface normal and near distance while the water crosses the lens.
    pub lens: [f32; 4],
    pub view_tan: f32,
    pub seconds: f32,
    pub relative_z: f32,
    pub far: f32,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct WaterLight {
    pub sun: [f32; 4],
    pub sunlight: [f32; 4],
    pub clouds: [f32; 4],
    pub ambient: [f32; 4],
}

impl WaterLight {
    fn from_world(world: &crate::World) -> Self {
        let scene = &world.scene;
        let scale = crate::pack::sky_scale(scene);
        let sky = scene
            .sky
            .as_ref()
            .map_or(world.reflection_sky, |sky| sky.color);
        let mut light = Self::default();
        for (i, color) in sky.into_iter().enumerate() {
            light.ambient[i] = color.max(0.0) * scale[i];
        }
        light.ambient[3] = f32::from(u8::from(scene.reflections.crest_foam && guard(CREST_FOAM)));
        if guard(WATER_LIGHT) {
            if let Some(sun) = (0..scene.light_len())
                .map(|i| scene.light(i))
                .find(|light| genos_scene::is_sun(light))
            {
                let dir = -sun.direction.normalize();
                light.sun = [dir.x, dir.y, dir.z, 0.0];
                let direct = scene.lighting.solar_irradiance(sun.color, dir.y);
                for (i, color) in direct.iter().enumerate() {
                    light.sunlight[i] = color.max(0.0) * dir.y.max(0.0);
                }
            }
        }
        light.clouds = scene.lighting.clouds;
        light.sunlight[3] = scene.lighting.atmosphere_per_km;
        light.sun[3] = f32::from(u8::from(world.terrain_horizon_m > 0.));
        light
    }
}

impl WaterDraw {
    pub fn active(&self) -> bool {
        self.count != 0 || self.overlay()
    }

    pub fn overlay(&self) -> bool {
        self.immersion > 0.0 || self.lens[3] > 0.0
    }
}

pub(crate) fn append(
    vertices: &mut Vec<GpuVertex>,
    world: &crate::World,
    camera: &Camera,
    relative_z: f32,
    aspect: f32,
) -> WaterDraw {
    MeshInput::capture(world, camera, relative_z, aspect)
        .map_or_else(WaterDraw::default, |input| input.append(vertices))
}

// Everything read by the water pass on the CPU. The worker never clones
// the game's mesh library, scene graph, lighting history or physics world.
#[derive(PartialEq)]
pub(crate) struct MeshInput {
    sides: Option<[[f32; 4]; 4]>,
    water: Water,
    seconds: f32,
    eye: WidePos,
    far: f32,
    view_tan: f32,
    relative_z: f32,
    aspect: f32,
    motions: Vec<WaterMotion>,
    light: WaterLight,
}

impl MeshInput {
    pub(crate) fn capture(
        world: &crate::World,
        camera: &Camera,
        relative_z: f32,
        aspect: f32,
    ) -> Option<Self> {
        let scene = &world.scene;
        if scene.water.is_empty()
            || !scene.reflections.enabled
            || !scene.reflections.water
            || camera.parallel_half > 0.0
        {
            return None;
        }
        let eye = camera.position;
        Some(Self {
            sides: None,
            water: scene.water.clone(),
            seconds: if guard(WATER_CLOCK) {
                scene.water_seconds
            } else {
                0.0
            },
            eye: WidePos::new(f64::from(eye.x), f64::from(eye.y), f64::from(eye.z)),
            far: camera.far,
            view_tan: camera.view_tan,
            relative_z,
            aspect,
            motions: world.water_motions.clone(),
            light: WaterLight::from_world(world),
        })
    }

    // Only the live worker knows the final jittered projection. Prepared
    // snapshots can outlive a resize, so leave those omnidirectional.
    pub(crate) fn clip_to_view(&mut self, matrix: &[f32; 16]) {
        let planes = crate::world::frustum_planes(matrix);
        self.sides = Some([planes[0], planes[1], planes[2], planes[3]]);
    }

    pub(crate) fn append(&self, vertices: &mut Vec<GpuVertex>) -> WaterDraw {
        let grid = Grid {
            curved: self.light.sun[3] > 0.,
            sides: self.sides,
            water: &self.water,
            seconds: self.seconds,
            eye: self.eye,
        };
        let relative_z = self.relative_z;
        let aspect = self.aspect;
        let relative_z = if relative_z == 0.0 {
            CAMERA_NEAR
        } else {
            relative_z
        };
        let near = relative_z;
        let column = grid
            .water
            .sample(grid.eye, grid.seconds)
            .filter(|s| s.immersion <= s.depth);
        // A surface farther from the eye than a near-plane corner cannot cross the lens.
        let radius = near * (1.0 + self.view_tan.powi(2) * (1.0 + aspect * aspect)).sqrt();
        let lens = column
            .filter(|s| guard(WATERLINE) && s.immersion.abs() * s.normal.y <= radius)
            .map_or([0.0; 4], |s| [s.normal.x, s.normal.y, s.normal.z, near]);
        let split = lens[3] > 0.0;
        let submerged = column.filter(|s| s.immersion > 0.0 || split);
        if let Some(sample) = submerged {
            let (weights, clarity) = grid.appearance(sample.region);
            vertices.extend(
                [[-1.0, -1.0], [3.0, -1.0], [-1.0, 3.0]].map(|[x, y]| GpuVertex {
                    pos: [x, y, 0.0],
                    albedo: [sample.velocity.x, sample.velocity.z, sample.depth],
                    normal: [0.0, 1.0, 0.0],
                    shade: 0.0,
                    uv: [0.0, clarity],
                    joints: [0; 4],
                    weights,
                }),
            );
        }
        let first = vertices.len();
        let moving = grid.water.has_river_motion();
        let xs = axis(grid.eye.x, self.far, lens[3], moving);
        let zs = axis(grid.eye.z, self.far, lens[3], moving);
        let view = grid
            .water
            .ocean_in_view(grid.eye, f64::from(self.far), self.seconds);
        let ocean = view.and_then(|ocean| grid.ocean(&xs, &zs, self.far, ocean));
        if let (Some(_), Some((region, ..))) = (&ocean, view) {
            let (weights, clarity) = grid.appearance(region);
            // One two-triangle template per instance. Keep the CPU path's diagonal.
            vertices.extend(
                [[0., 0.], [0., 1.], [1., 1.], [0., 0.], [1., 1.], [1., 0.]].map(|[x, z]| {
                    GpuVertex {
                        pos: [x, 0., z],
                        albedo: [0.; 3],
                        normal: [0.; 3],
                        shade: region_shade(region),
                        uv: [0.0, clarity],
                        joints: [0; 4],
                        weights,
                    }
                }),
            );
        } else {
            grid.append_cells(vertices, &xs, &zs);
        }
        let (Ok(first), Ok(end)) = (u32::try_from(first), u32::try_from(vertices.len())) else {
            return WaterDraw::default();
        };
        let mut wakes = [Wake::default(); WAKE_CAP];
        if guard(WATER_WAKE) {
            for (slot, wake) in wakes
                .iter_mut()
                .zip(self.motions.iter().filter_map(|m| m.wake(&grid)))
            {
                *slot = wake;
            }
        }
        WaterDraw {
            ocean,
            ocean_shade: grid.water.ocean_region().map_or(0.0, region_shade),
            light: self.light.clone(),
            wakes,
            first,
            count: end - first,
            immersion: submerged.map_or(0.0, |sample| sample.immersion),
            view_tan: self.view_tan,
            seconds: grid.seconds,
            lens,
            relative_z,
            far: self.far,
        }
    }
}

fn region_shade(region: usize) -> f32 {
    -1.0 - u16::try_from(region).map_or(65_536.0, f32::from)
}

fn axis(eye: f64, far: f32, lens: f32, moving: bool) -> Vec<f64> {
    let mut points = Vec::new();
    let mut step = 0.5;
    if moving {
        for (spacing, lo, hi) in [(0.5, 0, 16), (1., 9, 21), (2., 11, 28)] {
            let centre = (eye / spacing).round() * spacing;
            for index in lo..=hi {
                let offset = f64::from(index) * spacing;
                points.push(centre - offset);
                points.push(centre + offset);
            }
        }
        step = 8.;
    }
    for level in 0..AXIS_LEVELS {
        let inner = if moving && level == 0 { 7 } else { 6 };
        let center = (eye / step).round() * step;
        for index in -12..=12 {
            if step > 0.5 && i32::abs(index) < inner {
                continue;
            }
            points.push(center + f64::from(index) * step);
        }
        if step * 11.0 >= f64::from(far) {
            break;
        }
        step *= 2.0;
    }
    // Anchor the near triangles to the sampled eye height. Without this,
    // interpolation across a 50 cm cell can miss a crest by several cm.
    // Only the single-ocean GPU path has a fixed upload capacity.
    if lens > 0.0 && (moving || points.len() + 3 <= AXIS_CAP) {
        let offset = f64::from(lens);
        points.extend([eye - offset, eye, eye + offset]);
    }
    points.sort_unstable_by(f64::total_cmp);
    points.dedup();
    points
}

struct Grid<'a> {
    curved: bool,
    sides: Option<[[f32; 4]; 4]>,
    water: &'a Water,
    seconds: f32,
    eye: WidePos,
}

#[derive(Clone, Copy)]
struct Node {
    outside: u8,
    xz: [f64; 2],
    hit: Option<(usize, GpuVertex)>,
}

impl Grid<'_> {
    // Water vertices have no bones. Carry the region's RGB in the normalized
    // weight channels. Clarity scales the default visibility distance.
    fn appearance(&self, region: usize) -> ([u16; 4], f32) {
        let appearance = if guard(WATER_APPEARANCE) {
            self.water.appearance(region).unwrap_or_default()
        } else {
            genos_scene::water::WaterAppearance::default()
        };
        let [r, g, b] = appearance.color.map(crate::pack::unorm16);
        let river = if self.water.river_motion(region).is_some() {
            u16::MAX
        } else {
            0
        };
        ([r, g, b, river], appearance.clarity)
    }

    fn coast_tiles(&self, tiles: &mut [[f32; 4]], far: f32, y: f32, amplitude: f32) -> u16 {
        let mut count = 0u16;
        let mut step = 0.25;
        while step * 64. < y.abs() && step < 64. {
            step *= 2.;
        }
        let center = [self.eye.x, self.eye.z].map(|x| f32_from_f64((x * 4.).round() * 0.25 - x));
        for ring in 0..18 {
            for row in -4i16..4 {
                for col in -4i16..4 {
                    if ring > 0 && (-2..2).contains(&row) && (-2..2).contains(&col) {
                        continue;
                    }
                    let x = center[0] + f32::from(col) * 8. * step;
                    let z = center[1] + f32::from(row) * 8. * step;
                    let cx = x + 4. * step;
                    let cz = z + 4. * step;
                    let drop = if self.curved {
                        genos_scene::curvature::drop_m(cx, cz)
                    } else {
                        0.
                    };
                    let half = 4. * step;
                    let crest = 1.5 * amplitude + 0.8;
                    if self.sides.is_some_and(|planes| {
                        planes.iter().any(|[a, b, c, _]| {
                            let extent = (a.abs() + c.abs()) * (half + crest)
                                + b.abs() * (crest + half * 0.15);
                            a * cx + b * (y - drop) + c * cz < -extent
                        })
                    }) {
                        continue;
                    }
                    let mask = u8::from(col == -4)
                        | (u8::from(col == 3) << 1)
                        | (u8::from(row == -4) << 2)
                        | (u8::from(row == 3) << 3);
                    tiles[usize::from(count)] = [x, z, step, f32::from(mask)];
                    count += 1;
                }
            }
            if step * 32. >= far + 1. {
                break;
            }
            step *= 2.;
        }
        count
    }

    fn ocean(
        &self,
        xs: &[f64],
        zs: &[f64],
        far: f32,
        (region, level, depth, waves): (usize, f64, f32, &[genos_scene::water::GerstnerWave]),
    ) -> Option<OceanGrid> {
        if waves.len() > WAVE_CAP || xs.len().max(zs.len()) > AXIS_CAP {
            return None;
        }
        let mut blocks = Box::new([[0.0; 4]; OCEAN_BLOCKS]);
        let cols = u16::try_from(xs.len() - 1).ok()?;
        let rows = u16::try_from(zs.len() - 1).ok()?;
        let components = if guard(OCEAN_WAVES) {
            u16::try_from(waves.len()).ok()?
        } else {
            0
        };
        blocks[0] = [
            f32::from(cols),
            f32::from(rows),
            f32::from(components),
            genos_math::optics::SHORE_CAP,
        ];
        blocks[1] = [
            f32_from_f64(level - self.eye.y),
            depth,
            region_shade(region),
            waves.iter().map(|w| w.amplitude).sum(),
        ];
        if let Some(bed) = self.water.seabed() {
            blocks[BED_AT] = [
                bed.origin[0] - f32_from_f64(self.eye.x),
                bed.origin[1] - f32_from_f64(self.eye.z),
                genos_scene::water::BED_STEP,
                f32_from_f64(level),
            ];
            for (slot, heights) in blocks[BED_AT + 1..].iter_mut().zip(bed.heights.chunks(4)) {
                slot[..heights.len()].copy_from_slice(heights);
            }
        }
        for (i, wave) in waves.iter().enumerate() {
            let ([dx, dz], k, phase) = wave.phase_at([self.eye.x, self.eye.z], self.seconds);
            blocks[2 + 2 * i] = [dx, dz, k, phase % std::f64::consts::TAU].map(f32_from_f64);
            blocks[3 + 2 * i] = [wave.amplitude, wave.steepness, wave.speed, 0.0];
        }
        // Two interleaved vec2 entries per std430 vec4. X and Z lengths may differ.
        let axes = &mut blocks[2 + 2 * WAVE_CAP..];
        for (channel, points, eye) in [(0, xs, self.eye.x), (1, zs, self.eye.z)] {
            for (i, x) in points.iter().enumerate() {
                axes[i / 2][2 * (i % 2) + channel] = f32_from_f64(x - eye);
            }
        }
        let cells = if self.water.seabed().is_some() {
            let [y, _, _, amplitude] = blocks[1];
            let count = self.coast_tiles(&mut blocks[TILES_AT..], far, y, amplitude);
            blocks[0][0] = 64.;
            blocks[0][1] = f32::from(count);
            u32::from(count) * 64
        } else {
            u32::from(cols) * u32::from(rows)
        };
        Some(OceanGrid { blocks, cells })
    }

    fn append_cells(&self, vertices: &mut Vec<GpuVertex>, xs: &[f64], zs: &[f64]) {
        let mut previous = Vec::with_capacity(xs.len());
        let mut row = Vec::with_capacity(xs.len());
        for &z in zs {
            row.extend(xs.iter().map(|&x| self.sample([x, z])));
            for (top, bottom) in previous.windows(2).zip(row.windows(2)) {
                self.triangle(vertices, [&top[0], &bottom[0], &bottom[1]]);
                self.triangle(vertices, [&top[0], &bottom[1], &top[1]]);
            }
            std::mem::swap(&mut previous, &mut row);
            row.clear();
        }
    }

    fn sample(&self, xz: [f64; 2]) -> Node {
        let [x, z] = xz;
        let point = WidePos::new(x, self.eye.y, z);
        let hit =
            self.water
                .sample_with_compression(point, self.seconds)
                .map(|(s, compression)| {
                    let (weights, clarity) = self.appearance(s.region);
                    let vertex = GpuVertex {
                        pos: [
                            f32_from_f64(x - self.eye.x),
                            f32_from_f64(s.surface_y - self.eye.y),
                            f32_from_f64(z - self.eye.z),
                        ],
                        albedo: [s.velocity.x, s.velocity.z, s.depth],
                        normal: [s.normal.x, s.normal.y, s.normal.z],
                        // Negative values distinguish region triangles from legacy quads.
                        shade: region_shade(s.region),
                        uv: [if weights[3] > 0 { s.foam } else { compression }, clarity],
                        joints: [0; 4],
                        weights,
                    };
                    (s.region, vertex)
                });
        // The shader consumes eye-relative positions. Test the actual
        // displaced nodes, ignoring the translation of the world matrix.
        let mut outside = 0;
        if let (Some(planes), Some((_, vertex))) = (&self.sides, hit) {
            let [x, y, z] = vertex.pos;
            let y = if self.curved { y - genos_scene::curvature::drop_m(x, z) } else { y };
            for (i, &[a, b, c, _]) in planes.iter().enumerate() {
                let terms = [a * x, b * y, c * z];
                let tolerance = 1e-5 * (1. + terms[0].abs() + terms[1].abs() + terms[2].abs());
                if terms[0] + terms[1] + terms[2] < -tolerance {
                    outside |= 1 << i;
                }
            }
        }
        Node { outside, xz, hit }
    }

    fn triangle(&self, out: &mut Vec<GpuVertex>, nodes: [&Node; 3]) {
        let regions = nodes.map(|n| n.hit.map(|(region, _)| region));
        if regions[0] == regions[1] && regions[0] == regions[2] {
            // Mixed regions generate extra bank vertices. Only reject
            // uncut triangles wholly beyond a single side plane.
            if regions[0].is_some() && nodes[0].outside & nodes[1].outside & nodes[2].outside == 0 {
                out.extend(
                    nodes
                        .into_iter()
                        .filter_map(|node| node.hit.map(|(_, v)| v)),
                );
            }
            return;
        }
        for (index, region) in regions.into_iter().enumerate() {
            let Some(id) = region else { continue };
            if regions[..index].contains(&region) {
                continue;
            }
            let mut polygon = [None; 4];
            let mut count = 0;
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                if regions[a] == region {
                    polygon[count] = nodes[a].hit;
                    count += 1;
                }
                if (regions[a] == region) != (regions[b] == region) {
                    let (inside, outside) = if regions[a] == region { (a, b) } else { (b, a) };
                    polygon[count] = self.bank(*nodes[inside], *nodes[outside], id).hit;
                    count += 1;
                }
            }
            if let [Some((_, a)), Some((_, b)), Some((_, c)), d] = polygon {
                out.extend([a, b, c]);
                if let Some((_, d)) = d {
                    out.extend([a, c, d]);
                }
            }
        }
    }

    fn bank(&self, mut inside: Node, mut outside: Node, region: usize) -> Node {
        for _ in 0..7 {
            let mid = self.sample([
                inside.xz[0].midpoint(outside.xz[0]),
                inside.xz[1].midpoint(outside.xz[1]),
            ]);
            if mid.hit.is_some_and(|(id, _)| id == region) {
                inside = mid;
            } else {
                outside = mid;
            }
        }
        inside
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use genos_scene::water::GerstnerWave;
    use genos_scene::{Floor, Scene};

    #[test]
    fn river_vertices_follow_physics_at_the_eye_and_across_the_channel() -> Result<(), String> {
        let mut scene = Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 100.0,
            half_z: 100.0,
            color: [1.0; 3],
        });
        let points = [-100., 100.].map(|x| genos_scene::water::RiverPoint {
            center: WidePos::new(x, 0., 0.),
            width: 140.,
            depth: 3.,
            speed: 1.,
        });
        scene.water.add_river(points.to_vec())?;
        scene.water.enable_river_motion(0, &[])?;
        let mut world = crate::World::from_scene(scene);
        let mut camera = Camera::new(0., 0., 0.);
        camera.position = Vec3::new(0., 1.7, 0.);
        camera.far = 65_000.;
        let mut vertices = Vec::new();
        let mut first = [0.; 2];
        for time in [0., 1.] {
            world.scene.water_seconds = time;
            vertices.clear();
            append(&mut vertices, &world, &camera, 0., 1.);
            for (slot, z) in first.iter_mut().zip([0_f32, 50.]) {
                let point = WidePos::new(0., 0., z.into());
                let expected = world.scene.water.sample(point, time).ok_or("dry")?;
                let v = vertices
                    .iter()
                    .find(|v| v.pos[0].abs() < 1e-6 && (v.pos[2] - z).abs() < 1e-6)
                    .ok_or("missing river vertex")?;
                let height = v.pos[1] + camera.position.y;
                assert!((height - f32_from_f64(expected.surface_y)).abs() < 1e-5);
                if time > 0. {
                    assert!((height - *slot).abs() > 1e-5);
                }
                *slot = height;
            }
        }
        let matrix = genos_scene::view_proj(&camera, 1.);
        let mut input = MeshInput::capture(&world, &camera, 0., 1.).ok_or("missing water")?;
        input.clip_to_view(&matrix);
        let mut clipped = Vec::new();
        input.append(&mut clipped);
        assert!(!clipped.is_empty() && clipped.len() < vertices.len());
        // Every discarded triangle must be outside a common clip plane.
        let mut kept = clipped.as_chunks::<3>().0.iter().peekable();
        for triangle in vertices.as_chunks::<3>().0 {
            if kept.peek().is_some_and(|next| next.iter().zip(triangle).all(|(a,b)| a.pos.map(f32::to_bits) == b.pos.map(f32::to_bits))) {
                kept.next();
                continue;
            }
            assert!(crate::world::frustum_planes(&matrix)[..4].iter().any(|p|
                triangle.iter().all(|v| p[0]*v.pos[0] + p[1]*v.pos[1] + p[2]*v.pos[2] < 0.)));
        }
        assert!(kept.next().is_none());
        // Even a long view needs a node at a submerged camera's exact XZ.
        assert!(axis(0.123, camera.far, 0.05, true).contains(&0.123));
        Ok(())
    }

    #[test]
    fn far_water_spans_the_atlas_view_with_the_sea_horizon_inside_the_grid() {
        // A 100 m observer sees sea out to about 35.7 km. The apparent
        // highest water must be at the horizon, well before the mesh edge.
        let eye = -104_731.25;
        for moving in [false, true] {
            let nodes = axis(eye, 66_560., 0.05, moving);
            assert!(moving || nodes.len() <= AXIS_CAP);
            assert!(nodes[0] <= eye - 66_560.);
            assert!(nodes[nodes.len() - 1] >= eye + 66_560.);
            let slope = |x: f32| -(100. + genos_scene::curvature::drop_m(x, 0.)) / x;
            let distance = nodes.iter().map(|x| f32_from_f64(x - eye))
                .filter(|&x| x > 0.)
                .max_by(|a, b| slope(*a).total_cmp(&slope(*b))).unwrap_or_default();
            assert!((32_000.0..40_000.0).contains(&distance));
        }
    }

    #[test]
    fn coastal_draw_discards_offscreen_tiles_before_evaluating_waves() -> Result<(), String> {
        let mut scene = Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 50.,
            half_z: 50.,
            color: [1.; 3],
        });
        scene
            .water
            .add_lake(vec![[10_000., 0.], [10_020., 0.], [10_020., 20.]], 4., 10.)?;
        scene.water.add_ocean(
            0.,
            100.,
            vec![GerstnerWave {
                direction: [0., 1.],
                amplitude: 0.4,
                wavelength: 26.,
                speed: 6.,
                steepness: 0.8,
            }],
        )?;
        scene
            .water
            .follow_coast([0., 5., 0.], false, |_, z| Some(z * 0.03));
        let world = crate::World::from_scene(scene);
        let mut camera = Camera::new(0., 5., 0.);
        camera.position.y = 5.;
        camera.far = 4000.;
        let mut input = MeshInput::capture(&world, &camera, 0., 1.).ok_or("water")?;
        let full = input.append(&mut Vec::new()).ocean.ok_or("ocean")?.cells;
        input.clip_to_view(&genos_scene::view_proj(&camera, 1.));
        let mut vertices = Vec::new();
        let visible = input
            .append(&mut vertices)
            .ocean
            .ok_or("clipped sea")?
            .cells;
        assert!(visible > 0 && visible < full, "visible {visible} of {full}");
        assert_eq!(vertices.len(), 6);
        Ok(())
    }

    #[test]
    fn an_ocean_uploads_one_quad_and_falls_back_without_dropping_waves() -> Result<(), String> {
        let scene = Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 50.0,
            half_z: 50.0,
            color: [1.0; 3],
        });
        let mut world = crate::World::from_scene(scene);
        let mut camera = Camera::new(0.0, 5.25, 0.0);
        camera.position.y = 2.0;
        let mut vertices = Vec::new();
        let wave = GerstnerWave {
            direction: [1.0, 0.3],
            amplitude: 0.015,
            wavelength: 6.0,
            speed: 2.0,
            steepness: 0.3,
        };
        for count in [0, WAVE_CAP, WAVE_CAP + 1] {
            vertices.clear();
            world.scene.water = Water::new();
            world.scene.water.add_ocean(0.0, 4.0, vec![wave; count])?;
            let draw = append(&mut vertices, &world, &camera, 0.0, 1.0);
            if count <= WAVE_CAP {
                assert_eq!(vertices.len(), 6);
                let cells = draw.ocean.ok_or("missing instanced ocean")?.cells;
                assert!(cells > 1000);
            } else {
                assert!(draw.ocean.is_none());
                assert!(vertices.len() > 6000);
                let expected = world
                    .scene
                    .water
                    .sample(WidePos::new(0.0, 0.0, 0.0), 0.0)
                    .ok_or("surface")?;
                let at_origin = vertices
                    .iter()
                    .find(|v| v.pos[0].abs() < 1.0e-6 && (v.pos[2] + 5.25).abs() < 1.0e-6)
                    .ok_or("missing node")?;
                assert!((at_origin.pos[1] + 2.0 - f32_from_f64(expected.surface_y)).abs() < 1.0e-5);
            }
        }
        Ok(())
    }
}
