use super::{spatial::Index, Plant, Vec3, World};
use crate::scope::{basis, ScopeView};
use genos_load::LOD_HYSTERESIS;
use genos_scene::Camera;

pub struct PlantMesh {
    pub vertices: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 3]>,
}

/// Static plant levels, finest first. Keep this handle with the world that
/// owns its surface slots and discard it when restoring the surface mark.
pub struct PlantLods {
    objects: [usize; 4],
    slots: [usize; 4],
    source: std::sync::Arc<Index>,
    branch_start: Option<usize>,
    held: Vec<Option<u8>>,
    errors: [f32; 4],
}

impl PlantLods {
    /// Register four meshes for the same placements. The source bounds define
    /// visibility at every level. Errors are in units of plant height.
    ///
    /// # Errors
    /// Rejects malformed meshes, transforms or non-increasing error estimates.
    pub fn add(
        world: &mut World,
        meshes: [PlantMesh; 4],
        plants: &[Plant],
        errors: [f32; 4],
    ) -> Result<Self, String> {
        if errors[0] != 0. || !errors.windows(2).all(|a| a[1].is_finite() && a[1] > a[0]) {
            return Err("expected increasing plant errors from zero".into());
        }
        // Some coarse sprays extend past the source. Include them in the
        // spatial envelope without changing the original LOD metric.
        let extent = |mesh: &PlantMesh| {
            mesh.vertices
                .iter()
                .fold([0.0_f32, f32::MIN, f32::MIN], |[r, lo, hi], &[x, y, z]| {
                    [r.max(x.hypot(z)), lo.max(-y), hi.max(y)]
                })
        };
        let original = extent(&meshes[0]);
        let mut extra = [0.0_f32; 3];
        for mesh in &meshes[1..] {
            let [r, low, high] = extent(mesh);
            extra[0] = extra[0].max(r - original[0]);
            extra[1] = extra[1].max(low - original[1]).max(high - original[2]);
        }
        extra[2] = extra[0];
        let start = world.objects.len();
        let mark = world.mark_surfaces();
        let mut slots = [0; 4];
        for (i, mesh) in meshes.into_iter().enumerate() {
            slots[i] = world.surfaces.len();
            // Remaining levels borrow the first level's immutable hierarchy.
            let initial = if i == 0 { plants } else { &plants[..1] };
            match world.register_plants(mesh.vertices, mesh.normals, mesh.colors, initial, extra) {
                Ok(id) => world.objects[id].bounds = world.objects[start].bounds,
                Err(e) => {
                    world.objects.truncate(start);
                    world.restore_surfaces(mark);
                    return Err(e);
                }
            }
        }
        let source = world.plants[&slots[0]].index.clone();
        for slot in &slots[1..] {
            if let Some(batch) = world.plants.get_mut(slot) {
                batch.index = source.clone();
                batch.family = slots[0];
                batch.members.clear();
            }
        }
        Ok(Self {
            objects: std::array::from_fn(|i| start + i),
            slots,
            source,
            branch_start: None,
            held: vec![None; plants.len()],
            errors,
        })
    }

    /// Upload each level as two overlapping draws. Each input level contains
    /// the common wood and foliage, original forks and alternate forks, in
    /// that order. Every placement keeps its chosen forks through LOD changes.
    ///
    /// # Errors
    /// Rejects invalid parts, placement counts and errors as in [`Self::add`].
    pub fn add_branched(
        world: &mut World,
        levels: [[genos_foliage::procedural::PlantGeometry; 3]; 4],
        plants: &[Plant],
        alternate: &[bool],
        errors: [f32; 4],
    ) -> Result<Self, String> {
        if alternate.len() != plants.len()
            || levels.iter().flatten().any(|part| {
                let n = part.vertices.len();
                n == 0
                    || !n.is_multiple_of(3)
                    || n != part.normals.len()
                    || n != part.colors.len()
                    || u32::try_from(n).map_or(true, |length| length > u32::MAX / 3)
            })
        {
            return Err("expected complete branch parts and one choice per plant".into());
        }
        let ordered = |choice| {
            plants
                .iter()
                .zip(alternate)
                .filter_map(move |(&p, &v)| (v == choice).then_some(p))
        };
        let mut sorted = ordered(false).collect::<Vec<_>>();
        let split = sorted.len();
        sorted.extend(ordered(true));
        let levels = levels.map(|[common, mut original, other]| {
            let head = original.vertices.len();
            let tail = other.vertices.len();
            for part in [common, other] {
                original.vertices.extend(part.vertices);
                original.normals.extend(part.normals);
                original.colors.extend(part.colors);
            }
            let mesh = PlantMesh {
                vertices: original.vertices,
                normals: original.normals,
                colors: original.colors,
            };
            let range = super::plants::BranchRange {
                original_count: 0,
                head: u32::try_from(head).unwrap_or_default(),
                tail: u32::try_from(tail).unwrap_or_default(),
                voxel_colors: super::plants::Albedo::forks(&mesh.vertices, &mesh.colors, head, tail),
            };
            (mesh, range)
        });
        let mut variants = levels.each_ref().map(|(_, range)| *range);
        variants[0].original_count = split;
        let meshes = levels.map(|(mesh, _)| mesh);
        let mut batch = Self::add(world, meshes, &sorted, errors)?;
        batch.branch_start = Some(split);
        for (slot, range) in batch.slots.into_iter().zip(variants) {
            world.plant_branches.insert(slot, range);
        }
        Ok(batch)
    }

    #[must_use]
    pub fn objects(&self) -> [usize; 4] {
        self.objects
    }

    /// Partition before frame packing. Both views share the same placement
    /// and wind phase. Each placement belongs to one batch.
    ///
    /// # Errors
    /// Returns an error if a required surface has been removed.
    pub fn select(
        &mut self,
        world: &mut World,
        camera: &Camera,
        height: u32,
        scope: Option<&ScopeView>,
        reset: bool,
    ) -> Result<(), String> {
        let [Some(source), Some(near), Some(mid), Some(far_batch)] =
            world.plants.get_disjoint_mut(self.slots.each_ref())
        else {
            return Err("missing plant LOD batch".into());
        };
        let changed = self.update_levels(
            camera,
            height,
            scope,
            reset,
            world.plant_culling,
            world.plant_wind,
        );
        if changed {
            let mut batches = [source, near, mid, far_batch];
            for batch in &mut batches {
                batch.members.clear();
            }
            let split = self.branch_start.unwrap_or(self.source.plants.len());
            let mut entries = (0..u16::MAX).zip(&self.held);
            for (p, level) in entries.by_ref().take(split) {
                batches[usize::from(level.unwrap_or_default())]
                    .members
                    .push(p);
            }
            if self.branch_start.is_some() {
                for (slot, batch) in self.slots.iter().zip(&batches) {
                    let range = world
                        .plant_branches
                        .get_mut(slot)
                        .ok_or("missing branch range")?;
                    range.original_count = batch.members.len();
                }
                for (p, level) in entries {
                    batches[usize::from(level.unwrap_or_default())]
                        .members
                        .push(p);
                }
            }
        }
        Ok(())
    }

    fn update_levels(
        &mut self,
        camera: &Camera,
        height: u32,
        scope: Option<&ScopeView>,
        reset: bool,
        policy: super::PlantCulling,
        wind: super::plants::PlantWind,
    ) -> bool {
        let (right, up, forward) = basis(camera);
        let absolute = |v: Vec3| Vec3::new(v.x.abs(), v.y.abs(), v.z.abs());
        let extent = absolute(forward);
        let lateral = absolute(right);
        let vertical = absolute(up);
        let lens = scope.filter(|s| s.magnification() > 1.).map(|s| {
            (
                s.magnification(),
                (0.5 * s.optic.true_field_deg.to_radians()).tan(),
            )
        });

        let height_px = genos_math::f32_from_f64(f64::from(height));
        let parallel = camera.parallel_half > 0.;
        let projection = if parallel {
            camera.parallel_half
        } else {
            camera.view_tan.max(1.0e-4)
        };
        let errors = self.errors.map(|e| e * height_px / (2. * projection));
        let mut changed = false;
        let distant = |bounds: super::Bounds, mut tallest: f32| {
            let [x, y, z] = bounds.center;
            let delta = Vec3::new(x, y, z) - camera.position;
            let [x, y, z] = bounds.half;
            let half = Vec3::new(x, y, z);
            let centre = delta.dot(forward);
            let reach = half.dot(extent);
            // Use the nearest depth and the worst magnification in any
            // intersecting node. Keep a margin beyond the hysteresis band.
            let guard = 0.001 * (1. + delta.x.abs() + delta.y.abs() + delta.z.abs() + x + y + z);
            let nearest = centre - reach - guard;
            if nearest <= 0. {
                return false;
            }
            if let Some((mag, tan)) = lens {
                let radius = (centre + reach + guard) * tan.abs() + guard;
                if delta.dot(right).abs() <= half.dot(lateral) + radius
                    && delta.dot(up).abs() <= half.dot(vertical) + radius
                {
                    tallest *= 2. * mag;
                }
            }
            errors[3] * tallest < nearest * (1. - LOD_HYSTERESIS)
        };
        let mut visit = |id: usize, far: bool| {
            let current = &mut self.held[id];
            if far {
                changed |= *current != Some(3);
                *current = Some(3);
                return;
            }
            let p = &self.source.plants[id];
            let [x, y, z] = p.bounds.center;
            let delta = Vec3::new(x, y, z) - camera.position;
            let [x, y, z] = p.wind_bounds(wind).half;
            let half = Vec3::new(x, y, z);
            let depth = delta.dot(forward);
            let depth_m = if parallel {
                1.
            } else {
                depth - half.dot(extent)
            };
            let mut scale = p.record.real[3];
            if let Some((mag, tan)) = lens {
                let far = depth + half.dot(extent);
                let horizontal = delta.dot(right);
                let vertical_offset = delta.dot(up);
                let x = (horizontal.abs() - half.dot(lateral)).max(0.);
                let y = (vertical_offset.abs() - half.dot(vertical)).max(0.);
                if far > 0. && x * x + y * y <= (far * tan).powi(2) {
                    // Preserve fine edges near the reticle. Taper the extra
                    // detail to zero before the centre crosses the field stop.
                    let radius_sq = (depth.max(0.) * tan).powi(2).max(f32::EPSILON);
                    let offset_sq = horizontal * horizontal + vertical_offset * vertical_offset;
                    scale *= mag * (1. + (1. - offset_sq / radius_sq).max(0.));
                }
            }
            let next = pick(
                errors,
                depth_m,
                scale,
                if reset {
                    None
                } else {
                    current.map(usize::from)
                },
            );
            let next = u8::try_from(next).unwrap_or_default();
            changed |= *current != Some(next);
            *current = Some(next);
        };
        if parallel || policy == super::PlantCulling::Linear {
            for id in 0..self.source.plants.len() {
                visit(id, false);
            }
        } else {
            self.source.visit_lod(distant, visit);
        }
        changed
    }
}

// Same comparisons as genos_load::select_lod at one pixel with no bias.
// Preproject the four thresholds once for the batch.
fn pick(errors: [f32; 4], depth: f32, scale: f32, current: Option<usize>) -> usize {
    let choose = |limit| {
        if errors[3] * scale < limit {
            3
        } else if errors[2] * scale < limit {
            2
        } else {
            usize::from(errors[1] * scale < limit)
        }
    };
    let nominal = choose(depth);
    match current {
        Some(level) if nominal > level => choose(depth * (1. - LOD_HYSTERESIS)).max(level),
        Some(level) if nominal < level && errors[level] * scale < depth * (1. + LOD_HYSTERESIS) => {
            level
        }
        _ => nominal,
    }
}

#[test]
fn batch_selection_tracks_the_cooked_selector_on_approach_and_retreat() {
    use genos_load::{select_lod, LodView};
    let errors = [0., 0.0013, 0.007, 0.023];
    for mag in [1., 4.] {
        let mut current = None;
        for step in (0..2000u16).chain((0..2000u16).rev()) {
            let view = LodView {
                depth_m: f32::from(step) * 0.731 - 2.1,
                scale: 11.1 * mag,
                height_px: 1440.,
                fov_y_rad: 1.047,
                error_px: 1.,
                bias: 0,
            };
            let projected =
                errors.map(|e| e * view.height_px / (2. * (view.fov_y_rad * 0.5).tan()));
            let next = pick(projected, view.depth_m, view.scale, current);
            assert_eq!(next, select_lod(&errors, view, current));
            current = Some(next);
        }
    }
}
