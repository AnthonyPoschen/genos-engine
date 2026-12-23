//! A conservative skyline for a continuous heightfield. A ray that passes
//! above one row and below another crosses the front of the terrain. Store
//! lower bounds for complete angular intervals so a gap can never be bridged.
use crate::{Bounds, DrawKind, TerrainPatch, World};
use std::sync::Arc;

/// Static grid extracted from one opaque terrain draw. Rebuild when replacing
/// the patch. Clones share the rows.
#[derive(Clone, Debug)]
pub struct TerrainOccluder {
    object: usize,
    key: u64,
    grid: Arc<[Grid; 2]>,
}

#[derive(Debug)]
struct Grid {
    x: Vec<f32>,
    rows: Vec<Row>,
}

#[derive(Debug)]
struct Row {
    z: f32,
    heights: Vec<f32>,
}

const BINS: usize = 256;
const HALF: f32 = 128.;
const SCALE: f32 = 64.;
// Expand the query on both axes for raster subpixel snapping and rounding.
const PAD: f32 = 0.001;
const DEPTH_MARGIN: f32 = 2.0e-6 / genos_scene::CAMERA_NEAR;

struct Skyline<'a> {
    row: &'a Row,
    slopes: [f32; BINS],
}

pub(crate) struct TerrainView<'a> {
    eye: [f32; 3],
    forward: [f32; 3],
    sectors: [Option<Sector<'a>>; 4],
}

struct Sector<'a> {
    origin: f32,
    above: [f32; BINS],
    below: Vec<Skyline<'a>>,
}

fn patch_at(world: &World, index: usize) -> Option<&TerrainPatch> {
    let object = world.objects.get(index)?;
    let DrawKind::Terrain {
        patch,
        surface,
        blend,
    } = &object.kind
    else {
        return None;
    };
    let material = world.surfaces.get(*surface)?;
    if object.hidden
        || *blend != 0.
        || material.cutoff != 0.
        || material.material_flags != crate::MAT_TERRAIN
    {
        return None;
    }
    Some(patch)
}

impl TerrainOccluder {
    /// Accept only a complete, upward-wound grid of pairs of triangles.
    /// Rows and columns must increase along Z and X respectively. The two
    /// triangles share the diagonal from the front left to the back right.
    /// Unsupported topology, holes and moving ground disable occlusion.
    #[must_use]
    pub fn new(world: &World, object: usize) -> Option<Self> {
        let patch = patch_at(world, object)?;
        let grid = Grid::read(patch)?;
        let across = grid.transpose();
        Some(Self {
            object,
            key: patch.key,
            grid: Arc::new([across, grid]),
        })
    }

    /// Verify admission of this object before relying on the skyline.
    #[must_use]
    pub fn object(&self) -> usize {
        self.object
    }

    pub(crate) fn view(
        &self,
        world: &World,
        vp: &[f32; 16],
        eye: [f32; 3],
    ) -> Option<TerrainView<'_>> {
        if patch_at(world, self.object)?.key != self.key
            || world.terrain_horizon_m <= 0.
            || !world.terrain_horizon_m.is_finite()
        {
            return None;
        }
        // Inside this draw's bounds World::projection uses CAMERA_NEAR
        // and eye-relative depth. A parallel camera has no perspective W.
        let bounds = world.objects[self.object].bounds;
        let forward = [vp[3], vp[7], vp[11]];
        if forward.iter().all(|v| *v == 0.)
            || !vp.iter().all(|v| v.is_finite())
            || !eye.into_iter().all(f32::is_finite)
            || (0..3).any(|i| (eye[i] - bounds.center[i]).abs() > bounds.half[i])
        {
            return None;
        }
        let sectors = std::array::from_fn(|i| {
            let axis = i & 2;
            let sign = if i % 2 == 0 { -1. } else { 1. };
            if forward[axis] * sign < -0.5 {
                return None;
            }
            let grid = &self.grid[axis / 2];
            let local = [eye[2 - axis], eye[1], eye[axis]];
            let rows = &grid.rows;
            if sign < 0. {
                Sector::build(
                    grid,
                    local,
                    rows.iter().rev().filter(|r| local[2] - r.z >= 1.),
                )
            } else {
                Sector::build(grid, local, rows.iter().filter(|r| r.z - local[2] >= 1.))
            }
        });
        sectors.iter().any(Option::is_some).then_some(TerrainView {
            eye,
            forward,
            sectors,
        })
    }
}

impl<'a> Sector<'a> {
    fn build(
        grid: &'a Grid,
        eye: [f32; 3],
        mut rows: impl Iterator<Item = &'a Row>,
    ) -> Option<Self> {
        let start = rows.next()?;
        let mut above = [f32::INFINITY; BINS];
        start.scan(&grid.x, eye, |i, _, high| above[i] = high);
        let mut below = Vec::with_capacity(64);
        let mut slopes = [f32::NEG_INFINITY; BINS];
        let mut next = 0.;
        for row in rows {
            let depth = (eye[2] - row.z).abs();
            if depth < next {
                continue;
            }
            // Omitting intermediate rows can only lose occlusion.
            next = depth * 1.06;
            row.scan(&grid.x, eye, |i, low, _| slopes[i] = slopes[i].max(low));
            below.push(Skyline { row, slopes });
        }
        (!below.is_empty()).then_some(Self {
            origin: eye[2],
            above,
            below,
        })
    }
}

impl Grid {
    fn transpose(&self) -> Self {
        let x = self.rows.iter().map(|r| r.z).collect();
        let rows = self
            .x
            .iter()
            .enumerate()
            .map(|(i, &z)| Row {
                z,
                heights: self.rows.iter().map(|r| r.heights[i]).collect(),
            })
            .collect();
        Self { x, rows }
    }

    fn read(patch: &TerrainPatch) -> Option<Self> {
        let vertices: Vec<_> = patch.vertices.corners().map(|v| v.pos).collect();
        let (cells, rest) = vertices.as_chunks::<6>();
        let first = cells.first()?[0];
        let columns = cells
            .iter()
            .take_while(|c| c[0][2].to_bits() == first[2].to_bits())
            .count();
        if !rest.is_empty() || !cells.len().is_multiple_of(columns) {
            return None;
        }
        let mut x = vec![first[0]];
        x.extend(cells[..columns].iter().map(|cell| cell[2][0]));
        if !x.windows(2).all(|w| w[0] < w[1]) {
            return None;
        }
        let mut rows = Vec::new();
        for line in cells.chunks_exact(columns) {
            if rows.is_empty() {
                let mut heights = vec![first[1]];
                heights.extend(line.iter().map(|c| c[2][1]));
                rows.push(Row {
                    z: first[2],
                    heights,
                });
            }
            let back = rows.last()?;
            let z = line[0][1][2];
            if z <= back.z {
                return None;
            }
            let mut heights = vec![line[0][1][1]];
            for (i, cell) in line.iter().enumerate() {
                let back_left = [x[i], back.heights[i], back.z];
                let front_left = [x[i], heights[i], z];
                let back_right = [x[i + 1], back.heights[i + 1], back.z];
                let front_right = [x[i + 1], cell[5][1], z];
                for (actual, expected) in cell.iter().zip([
                    back_left,
                    front_left,
                    back_right,
                    back_right,
                    front_left,
                    front_right,
                ]) {
                    if !expected.into_iter().all(f32::is_finite)
                        || actual.map(f32::to_bits) != expected.map(f32::to_bits)
                    {
                        return None;
                    }
                }
                heights.push(front_right[1]);
            }
            rows.push(Row { z, heights });
        }
        Some(Self { x, rows })
    }
}

impl Row {
    // Bound the whole piecewise-linear row interval, including every interior
    // vertex. Including the outer endpoints of straddling segments is safe.
    fn scan(&self, x: &[f32], eye: [f32; 3], mut emit: impl FnMut(usize, f32, f32)) {
        let depth = (eye[2] - self.z).abs();
        let step = f64::from(depth / SCALE);
        let mut left = f64::from(eye[0]) - f64::from(HALF) * step;
        let mut i = 0;
        for bin in 0..BINS {
            let right = left + step;
            if right > f64::from(x[x.len() - 1]) {
                break;
            }
            if left >= f64::from(x[0]) {
                while f64::from(x[i + 1]) < left {
                    i += 1;
                }
                let mut low = self.heights[i];
                let mut high = low;
                let mut j = i;
                while f64::from(x[j]) < right {
                    j += 1;
                    low = low.min(self.heights[j]);
                    high = high.max(self.heights[j]);
                }
                emit(bin, (low - eye[1]) / depth, (high - eye[1]) / depth);
            }
            left = right;
        }
    }
}

impl TerrainView<'_> {
    /// Layout for `plant_skyline.glsl`. Relative offsets for -X, +X, -Z, +Z
    /// precede the projection and bin parameters. Each sector stores its row
    /// count, first-row upper bounds, depths and cumulative lower bounds.
    pub(crate) fn gpu_words(&self) -> Vec<u32> {
        let capacity = 12
            + self
                .sectors
                .iter()
                .flatten()
                .map(|s| (1 + BINS) * (1 + s.below.len()))
                .sum::<usize>();
        let mut words = Vec::with_capacity(capacity);
        words.extend([0; 4]);
        words.extend(self.forward.map(f32::to_bits));
        words.extend([DEPTH_MARGIN, PAD, SCALE, HALF].map(f32::to_bits));
        words.push(u32::try_from(BINS).unwrap_or(0));
        for (index, sector) in self.sectors.iter().enumerate() {
            let Some(s) = sector else { continue };
            words[index] = u32::try_from(words.len()).unwrap_or(0);
            words.push(u32::try_from(s.below.len()).unwrap_or(0));
            words.extend(s.above.map(f32::to_bits));
            words.extend(s.below.iter().map(|r| (r.row.z - s.origin).abs().to_bits()));
            for row in &s.below {
                words.extend(row.slopes.map(f32::to_bits));
            }
        }
        words
    }

    /// Reject only if all rays to this wind-padded box start above the
    /// first row and pass below the skyline before reaching the box.
    pub(crate) fn hidden(&self, bounds: Bounds) -> bool {
        let [x, y, z] = std::array::from_fn(|i| bounds.center[i] - self.eye[i]);
        let [rx, ry, rz] = bounds.half;
        let [fx, fy, fz] = self.forward;
        let clip_w = fx * x + fy * y + fz * z;
        let radius = fx.abs() * rx + fy.abs() * ry + fz.abs() * rz;
        let sector = |side: f32, rs, depth: f32, rd, base: usize| {
            let i = base + usize::from(depth > 0.);
            self.sectors[i]
                .as_ref()
                .is_some_and(|s| s.hidden([side, y, depth.abs()], [rs, ry, rd], clip_w, radius))
        };
        sector(x, rx, z, rz, 2) || sector(z, rz, x, rx, 0)
    }
}

impl Sector<'_> {
    fn hidden(
        &self,
        [x, y, z]: [f32; 3],
        [rx, ry, rz]: [f32; 3],
        clip_w: f32,
        radius: f32,
    ) -> bool {
        let near = z - rz;
        let far = z + rz;
        if near <= 1. || !clip_w.is_finite() || !radius.is_finite() || clip_w - radius < 0.25 * far
        {
            return false;
        }
        let inv = 1. / near;
        let distant = 1. / far;
        let slope = |a: f32| if a < 0. { a * inv } else { a * distant };
        let left = slope(x - rx) - PAD;
        let right = -slope(-x - rx) + PAD;
        if left <= -2. || right >= 2. {
            return false;
        }
        // Conventional perspective depth differs along each ray by at least
        // near_clip * (1/row_distance - 1/box_distance) / (W / distance).
        // Leave over 32 depth steps at the far end to avoid raster ties.
        let guard = DEPTH_MARGIN * (clip_w + radius) * inv;
        let limit = 1. / (inv + guard);
        let count = self
            .below
            .partition_point(|s| (s.row.z - self.origin).abs() < limit);
        let Some(skyline) = self.below[..count].last() else {
            return false;
        };
        let bin = |v: f32| {
            usize::try_from(genos_math::floor_i32(f64::from(v * SCALE + HALF))).unwrap_or(BINS)
        };
        let low = slope(y - ry) - PAD;
        let high = -slope(-y - ry) + PAD;
        let begin = bin(left);
        let end = bin(right);
        begin <= end
            && end < BINS
            && (begin..=end).all(|i| self.above[i] < low && skyline.slopes[i] > high)
    }
}

#[cfg(test)]
mod tests {
    use super::TerrainOccluder;
    use crate::{
        Bounds, DrawKind, Object, Surface, TerrainPatch, TerrainSample, TerrainVertex, World,
        MAT_TERRAIN,
    };
    use genos_scene::{Camera, Floor, Scene, Vec3};

    const EYE: [f32; 3] = [0., 3., 0.];
    const PLANT: Bounds = Bounds {
        center: [0., 3., -60.],
        half: [1.; 3],
    };

    fn ridge(notch: bool) -> World {
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 1.,
            half_z: 1.,
            color: [0.; 3],
        }));
        world.objects.clear();
        world.terrain_horizon_m = 6000.;
        let mut vertices = Vec::new();
        let axis: [i16; 9] = [-80, -20, -2, -1, 0, 1, 2, 20, 80];
        for z in axis.windows(2) {
            for x in axis.windows(2) {
                let at = |u: usize, v: usize| {
                    let height = if (x[u].abs() == 20 || z[v].abs() == 20) && (!notch || x[u] != 0)
                    {
                        10.
                    } else {
                        0.
                    };
                    let point = TerrainSample {
                        height,
                        normal: [0., 1., 0.],
                        color: [0.; 3],
                    };
                    TerrainVertex::new([x[u], z[v]].map(f32::from), point, point)
                };
                vertices.extend([at(0, 0), at(0, 1), at(1, 0), at(1, 0), at(0, 1), at(1, 1)]);
            }
        }
        let surface = world.surfaces.len();
        world.surfaces.push(Surface {
            material_flags: MAT_TERRAIN,
            ..Surface::default()
        });
        world.objects.push(Object {
            hidden: false,
            affects_light: false,
            bounds: Bounds {
                center: [0., 5., 0.],
                half: [80., 20., 80.],
            },
            kind: DrawKind::Terrain {
                patch: TerrainPatch::new(vertices),
                surface,
                blend: 0.,
            },
        });
        world
    }

    fn projection(world: &World) -> [f32; 16] {
        let mut camera = Camera::new(0., 0., 0.);
        camera.set_pose(Vec3::new(0., 3., 0.), 0., 0.);
        world.projection(&camera, 16. / 9.).0
    }

    #[test]
    fn only_resident_opaque_ground_can_remove_the_last_plant_draw() -> Result<(), String> {
        let mut world = ridge(false);
        world.plant_occluder = TerrainOccluder::new(&world, 0);
        let plant = world.add_plants(
            vec![[-0.1, 0., 0.], [0.1, 0., 0.], [0., 1., 0.]],
            vec![[0., 0., 1.]; 3],
            vec![[1.; 3]; 3],
            &[crate::foliage::Plant {
                root: Vec3::new(0., 3., -60.),
                height: 1.,
                yaw: 0.,
            }],
        )?;
        let visible = |limit, opaque: bool| {
            let mut memory = crate::FrameMemory::with_limit(limit);
            memory.begin_frame();
            let (pack, _, stats) = crate::pack::pack_frame_with_lens(
                &world,
                &projection(&world),
                EYE,
                &mut memory,
                None,
                None,
                crate::pack::PlantRaster {
                    mirrors: &[],
                    opaque,
                    indirect: false,
                    remote: false,
                },
            );
            (
                pack.draw_object.contains(&0),
                pack.draw_object.contains(&plant),
                stats.terrain_rejected,
            )
        };
        assert_eq!(visible(1 << 20, true), (true, false, 1));
        assert_eq!(visible(1 << 20, false), (true, true, 0));
        assert_eq!(visible(1024, true), (false, true, 0));
        Ok(())
    }

    #[test]
    fn ridge_hides_only_fully_covered_plants() -> Result<(), String> {
        let world = ridge(false);
        let hill = TerrainOccluder::new(&world, 0).ok_or("missing hill")?;
        let view = hill
            .view(&world, &projection(&world), EYE)
            .ok_or("missing view")?;
        for (turn, (x, z)) in (0_u8..).zip([
            (0., -60.),
            (60., -60.),
            (60., 0.),
            (60., 60.),
            (0., 60.),
            (-60., 60.),
            (-60., 0.),
            (-60., -60.),
        ]) {
            let yaw = f32::from(turn) * std::f32::consts::FRAC_PI_4;
            let mut camera = Camera::new(0., 0., yaw);
            camera.set_pose(Vec3::new(0., 3., 0.), yaw, 0.);
            let vp = world.projection(&camera, 16. / 9.).0;
            let turned = hill.view(&world, &vp, EYE).ok_or("missing rotated view")?;
            let tree = |height: f32| Bounds {
                center: [x, height * 0.5, z],
                half: [1., height * 0.5, 1.],
            };
            assert!(turned.hidden(tree(20.)), "turn {turn}");
            assert!(!turned.hidden(tree(24.)), "turn {turn}");
        }
        assert!(!view.hidden(Bounds {
            center: [0., 3., -10.],
            ..PLANT
        }));
        assert!(!view.hidden(Bounds {
            center: [0., 3., -20.005],
            half: [0.001; 3]
        }));
        Ok(())
    }

    #[test]
    fn unsupported_projection_and_moving_ground_disable_culling() -> Result<(), String> {
        let mut world = ridge(false);
        let hill = TerrainOccluder::new(&world, 0).ok_or("missing hill")?;
        let vp = projection(&world);
        let mut camera = Camera::new(0., 0., std::f32::consts::PI);
        camera.parallel_half = 10.;
        assert!(hill
            .view(&world, &world.projection(&camera, 1.).0, EYE)
            .is_none());
        assert!(hill.view(&world, &vp, [150., 3., 0.]).is_none());
        if let DrawKind::Terrain { blend, .. } = &mut world.objects[0].kind {
            *blend = 0.5;
        }
        assert!(hill.view(&world, &vp, EYE).is_none());
        Ok(())
    }

    #[test]
    fn notch_or_changed_ground_keeps_the_draw() -> Result<(), String> {
        let mut world = ridge(true);
        let hill = TerrainOccluder::new(&world, 0).ok_or("missing hill")?;
        let vp = projection(&world);
        let view = hill.view(&world, &vp, EYE).ok_or("missing view")?;
        assert!(!view.hidden(PLANT));
        let beside_notch = Bounds {
            center: [5., 3., -60.],
            ..PLANT
        };
        assert!(view.hidden(beside_notch));
        assert!(!view.hidden(Bounds {
            half: [5., 1., 1.],
            ..beside_notch
        }));
        world.objects[0].hidden = true;
        assert!(hill.view(&world, &vp, EYE).is_none());
        world = ridge(false);
        assert!(hill.view(&world, &vp, EYE).is_none());
        if let DrawKind::Terrain { patch, .. } = &mut world.objects[0].kind {
            let mut corners: Vec<_> = patch.vertices.corners().collect();
            corners[3].pos[1] += 1.;
            patch.vertices = crate::pool::PackedVertices::new(corners).into();
        }
        assert!(TerrainOccluder::new(&world, 0).is_none());
        Ok(())
    }
}
