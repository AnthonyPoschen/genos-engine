use crate::gate::{guard, WATER_CLOCK, WATER_WAKE};
use crate::pack::GpuVertex;
use genos_math::f32_from_f64;
use genos_scene::water::{Water, WidePos};
use genos_scene::{Camera, Vec3, CAMERA_NEAR};

/// A body crossing the surface, in the same world coordinates as the camera.
/// The renderer subtracts the sampled current from the body's velocity.
#[derive(Clone, Copy, Debug)]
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

#[derive(Clone, Copy, Default)]
pub(crate) struct WaterDraw {
    pub wakes: [Wake; WAKE_CAP],
    pub first: u32,
    pub count: u32,
    pub immersion: f32,
    pub view_tan: f32,
    pub seconds: f32,
    pub relative_z: f32,
    pub far: f32,
}

impl WaterDraw {
    pub fn active(&self) -> bool {
        self.count != 0 || self.immersion > 0.0
    }
}

pub(crate) fn append(
    vertices: &mut Vec<GpuVertex>,
    world: &crate::World,
    camera: &Camera,
    relative_z: f32,
) -> WaterDraw {
    let scene = &world.scene;
    if scene.water.is_empty()
        || !scene.reflections.enabled
        || !scene.reflections.water
        || camera.parallel_half > 0.0
    {
        return WaterDraw::default();
    }
    let eye = camera.position;
    let grid = Grid {
        water: &scene.water,
        seconds: if guard(WATER_CLOCK) {
            scene.water_seconds
        } else {
            0.0
        },
        eye: WidePos::new(f64::from(eye.x), f64::from(eye.y), f64::from(eye.z)),
    };
    let immersion = grid
        .water
        .sample(grid.eye, grid.seconds)
        .filter(|s| s.immersion > 0.0 && s.immersion <= s.depth)
        .map_or(0.0, |s| s.immersion);
    if immersion > 0.0 {
        vertices.extend(
            [[-1.0, -1.0], [3.0, -1.0], [-1.0, 3.0]].map(|[x, y]| GpuVertex {
                pos: [x, y, 0.0],
                albedo: [0.0; 3],
                normal: [0.0, 1.0, 0.0],
                shade: 0.0,
                uv: [0.0; 2],
                joints: [0; 4],
                weights: [0; 4],
            }),
        );
    }
    let first = vertices.len();
    let xs = axis(grid.eye.x, camera.far);
    let zs = axis(grid.eye.z, camera.far);
    let mut previous = Vec::with_capacity(xs.len());
    let mut row = Vec::with_capacity(xs.len());
    for z in zs {
        row.extend(xs.iter().map(|&x| grid.sample([x, z])));
        for (top, bottom) in previous.windows(2).zip(row.windows(2)) {
            grid.triangle(vertices, [&top[0], &bottom[0], &bottom[1]]);
            grid.triangle(vertices, [&top[0], &bottom[1], &top[1]]);
        }
        std::mem::swap(&mut previous, &mut row);
        row.clear();
    }
    let (Ok(first), Ok(end)) = (u32::try_from(first), u32::try_from(vertices.len())) else {
        return WaterDraw::default();
    };
    let mut wakes = [Wake::default(); WAKE_CAP];
    if guard(WATER_WAKE) {
        for (slot, wake) in wakes
            .iter_mut()
            .zip(world.water_motions.iter().filter_map(|m| m.wake(&grid)))
        {
            *slot = wake;
        }
    }
    WaterDraw {
        wakes,
        first,
        count: end - first,
        immersion,
        view_tan: camera.view_tan,
        seconds: grid.seconds,
        relative_z: if relative_z == 0.0 {
            camera.far * CAMERA_NEAR / (CAMERA_NEAR - camera.far)
        } else {
            relative_z
        },
        far: camera.far,
    }
}

fn axis(eye: f64, far: f32) -> Vec<f64> {
    let mut points = Vec::new();
    let mut step = 0.5;
    for _ in 0..10 {
        let center = (eye / step).round() * step;
        for index in -12..=12 {
            if step > 0.5 && i32::abs(index) < 6 {
                continue;
            }
            points.push(center + f64::from(index) * step);
        }
        if step * 11.0 >= f64::from(far) {
            break;
        }
        step *= 2.0;
    }
    points.sort_unstable_by(f64::total_cmp);
    points.dedup();
    points
}

struct Grid<'a> {
    water: &'a Water,
    seconds: f32,
    eye: WidePos,
}

#[derive(Clone, Copy)]
struct Node {
    xz: [f64; 2],
    hit: Option<(usize, GpuVertex)>,
}

impl Grid<'_> {
    fn sample(&self, xz: [f64; 2]) -> Node {
        let [x, z] = xz;
        let point = WidePos::new(x, self.eye.y, z);
        let hit = self.water.sample(point, self.seconds).map(|s| {
            let vertex = GpuVertex {
                pos: [
                    f32_from_f64(x - self.eye.x),
                    f32_from_f64(s.surface_y - self.eye.y),
                    f32_from_f64(z - self.eye.z),
                ],
                albedo: [s.velocity.x, s.velocity.z, s.depth],
                normal: [s.normal.x, s.normal.y, s.normal.z],
                // Negative values distinguish region triangles from legacy quads.
                shade: -1.0 - u16::try_from(s.region).map_or(65_536.0, f32::from),
                uv: [f32_from_f64(x), f32_from_f64(z)],
                joints: [0; 4],
                weights: [0; 4],
            };
            (s.region, vertex)
        });
        Node { xz, hit }
    }

    fn triangle(&self, out: &mut Vec<GpuVertex>, nodes: [&Node; 3]) {
        let regions = nodes.map(|n| n.hit.map(|(region, _)| region));
        if regions[0] == regions[1] && regions[0] == regions[2] {
            if regions[0].is_some() {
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
