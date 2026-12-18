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
    grid: Arc<Grid>,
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

// Horizontal direction is dx / -dz. Outside this sector we keep the draw.
const BINS: usize = 256;
const HALF: f32 = 128.;
const SCALE: f32 = 64.;
// Expand the query on both axes for raster subpixel snapping and rounding.
const PAD: f32 = 0.001;

struct Skyline<'a> {
    row: &'a Row,
    slopes: [f32; BINS],
}

pub(crate) struct TerrainView<'a> {
    eye: [f32; 3],
    forward: [f32; 3],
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
        Some(Self {
            object,
            key: patch.key,
            grid: Arc::new(grid),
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
        if vp[11] > -0.8
            || !vp.iter().all(|v| v.is_finite())
            || !eye.into_iter().all(f32::is_finite)
            || (0..3).any(|i| (eye[i] - bounds.center[i]).abs() > bounds.half[i])
        {
            return None;
        }
        let grid = &self.grid;
        // The first row must be clear of the near plane. Check ray directions
        // against the projection W again when querying each box.
        let mut rows = grid.rows.iter().rev().filter(|r| eye[2] - r.z >= 1.);
        let start = rows.next()?;
        let mut above = [f32::INFINITY; BINS];
        start.scan(&grid.x, eye, |i, _, high| above[i] = high);
        let mut below = Vec::with_capacity(64);
        let mut slopes = [f32::NEG_INFINITY; BINS];
        let mut next = 0.;
        for row in rows {
            let depth = eye[2] - row.z;
            if depth < next {
                continue;
            }
            // Omitting intermediate rows can only lose occlusion.
            next = depth * 1.06;
            row.scan(&grid.x, eye, |i, low, _| slopes[i] = slopes[i].max(low));
            below.push(Skyline { row, slopes });
        }
        Some(TerrainView {
            eye,
            forward: [vp[3], vp[7], vp[11]],
            above,
            below,
        })
    }
}

impl Grid {
    fn read(patch: &TerrainPatch) -> Option<Self> {
        let (cells, rest) = patch.vertices.as_chunks::<6>();
        let first = cells.first()?[0].pos;
        let columns = cells
            .iter()
            .take_while(|c| c[0].pos[2].to_bits() == first[2].to_bits())
            .count();
        if !rest.is_empty() || !cells.len().is_multiple_of(columns) {
            return None;
        }
        let mut x = vec![first[0]];
        x.extend(cells[..columns].iter().map(|cell| cell[2].pos[0]));
        if !x.windows(2).all(|w| w[0] < w[1]) {
            return None;
        }
        let mut rows = Vec::new();
        for line in cells.chunks_exact(columns) {
            if rows.is_empty() {
                let mut heights = vec![first[1]];
                heights.extend(line.iter().map(|c| c[2].pos[1]));
                rows.push(Row {
                    z: first[2],
                    heights,
                });
            }
            let back = rows.last()?;
            let z = line[0][1].pos[2];
            if z <= back.z {
                return None;
            }
            let mut heights = vec![line[0][1].pos[1]];
            for (i, cell) in line.iter().enumerate() {
                let back_left = [x[i], back.heights[i], back.z];
                let front_left = [x[i], heights[i], z];
                let back_right = [x[i + 1], back.heights[i + 1], back.z];
                let front_right = [x[i + 1], cell[5].pos[1], z];
                for (actual, expected) in cell.iter().zip([
                    back_left,
                    front_left,
                    back_right,
                    back_right,
                    front_left,
                    front_right,
                ]) {
                    if !expected.into_iter().all(f32::is_finite)
                        || actual.pos.map(f32::to_bits) != expected.map(f32::to_bits)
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
        let depth = eye[2] - self.z;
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
    /// Reject only if all rays to this wind-padded box start above the
    /// first row and pass below the skyline before reaching the box.
    pub(crate) fn hidden(&self, bounds: Bounds) -> bool {
        let [x, y, z] = std::array::from_fn(|i| bounds.center[i] - self.eye[i]);
        let [rx, ry, rz] = bounds.half;
        let near = -z - rz;
        let far = -z + rz;
        if near <= 1. {
            return false;
        }
        let [fx, fy, fz] = self.forward;
        let clip_w = fx * x + fy * y + fz * z;
        let radius = fx.abs() * rx + fy.abs() * ry + fz.abs() * rz;
        if !clip_w.is_finite() || !radius.is_finite() || clip_w - radius < 0.25 * far {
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
        // near_clip * (1/row_distance - 1/box_distance) / (W / -Z).
        // Leave over 32 depth steps at the far end to avoid raster ties.
        let guard = 2.0e-6 * (clip_w + radius) * inv / genos_scene::CAMERA_NEAR;
        let limit = self.eye[2] - 1. / (inv + guard);
        let count = self.below.partition_point(|s| s.row.z > limit);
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
        for (row, z) in [-80., -20., -2., 2.].windows(2).enumerate() {
            for (col, x) in [-100., -1., 0., 1., 100.].windows(2).enumerate() {
                let at = |u: usize, v: usize| {
                    let height = if row + v == 1 && (!notch || col + u != 2) {
                        10.
                    } else {
                        0.
                    };
                    let point = TerrainSample {
                        height,
                        normal: [0., 1., 0.],
                        color: [0.; 3],
                    };
                    TerrainVertex::new([x[u], z[v]], point, point)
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
                center: [0., 5., -40.],
                half: [100., 20., 60.],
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
        let visible = |limit, opaque| {
            let mut memory = crate::FrameMemory::with_limit(limit);
            memory.begin_frame();
            let (pack, _, stats) = crate::pack::pack_frame_with_lens(
                &world,
                &projection(&world),
                EYE,
                &mut memory,
                None,
                None,
                opaque,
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
        assert!(view.hidden(PLANT));
        assert!(!view.hidden(Bounds {
            half: [1., 25., 1.],
            ..PLANT
        }));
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
        assert!(hill
            .view(&world, &world.projection(&camera, 1.).0, EYE)
            .is_none());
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
        assert!(!hill
            .view(&world, &vp, EYE)
            .ok_or("missing view")?
            .hidden(PLANT));
        world.objects[0].hidden = true;
        assert!(hill.view(&world, &vp, EYE).is_none());
        world = ridge(false);
        assert!(hill.view(&world, &vp, EYE).is_none());
        if let DrawKind::Terrain { patch, .. } = &mut world.objects[0].kind {
            patch.vertices[3].pos[1] += 1.;
        }
        assert!(TerrainOccluder::new(&world, 0).is_none());
        Ok(())
    }
}
