//! One immutable mesh per species variant. Compact the placements for the current
//! frustum into binding 8, which already carries other foliage data.
use super::spatial::{Batch, Visibility};
use super::{BoneDualQuat, Bounds, DrawKind, Object, Surface, Vec3, World, identity_pose};
use crate::world::in_view;

mod albedo;
pub(crate) use albedo::Albedo;

#[derive(Clone, Copy, Debug)]
pub struct Plant {
    pub root: Vec3,
    pub height: f32,
    pub yaw: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct Placement {
    pub(crate) bounds: Bounds,
    pub(crate) record: BoneDualQuat,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PlantWind {
    pub(crate) strength: f32,
    pub(crate) direction: [f32; 2],
    pub(crate) wave: (f32, f32),
    pub(crate) ripple: (f32, f32),
}

// Maximum horizontal tip excursion in plant heights. Short plants are more flexible.
pub(crate) fn flex(height: f32) -> f32 {
    0.025 + 0.12 * (1. - 0.2 * height).max(0.).powi(2)
}

fn padded(mut bounds: Bounds, distance: f32) -> Bounds {
    bounds.half[0] += distance;
    bounds.half[2] += distance;
    bounds
}

impl Placement {
    pub(super) fn envelope(&self) -> Bounds {
        let height = self.record.real[3];
        padded(self.bounds, height * flex(height))
    }

    pub(crate) fn wind_bounds(&self, wind: PlantWind) -> Bounds {
        if wind.strength == 0. {
            return self.bounds;
        }
        let height = self.record.real[3];
        padded(self.bounds, height * flex(height) * wind.strength)
    }

    fn animated(&self, wind: PlantWind) -> BoneDualQuat {
        let mut record = self.record;
        if wind.strength == 0. {
            record.dual[2..].fill(0.);
            return record;
        }
        let [cos, sin, phase_sin, phase_cos] = record.dual;
        // The travelling wave follows the world. Yaw offsets the faster
        // movement so adjacent crowns respond a little differently.
        let wave = phase_sin * wind.wave.1 - phase_cos * wind.wave.0;
        let ripple = sin * wind.ripple.1 + cos * wind.ripple.0;
        let amplitude = flex(record.real[3]) * wind.strength;
        let [x, z] = wind.direction;
        let along = 0.38 + 0.45 * wave + 0.1 * ripple;
        let across = 0.16 * ripple;
        record.dual[2] = amplitude * (x * along - z * across);
        record.dual[3] = amplitude * (z * along + x * across);
        record
    }
}

impl World {
    /// Set absolute simulation time and wind strength for all instanced plants.
    /// Call before selecting LOD. Zero (default) freezes the rest pose, 0.2
    /// gives a gentle idle sway and 1 is full strength.
    pub fn set_plant_wind(&mut self, seconds: f32, strength: f32) {
        self.plant_wind = if seconds.is_finite() && strength.is_finite() && strength > 0. {
            PlantWind {
                strength: strength.min(1.),
                direction: [1., 0.],
                wave: (0.81 * seconds).sin_cos(),
                ripple: (1.73 * seconds).sin_cos(),
            }
        } else {
            PlantWind::default()
        };
    }

    /// Sample the broad gust envelope once for the shared plant palettes.
    /// Per-placement phases add spatial variation within the wind field.
    pub fn set_foliage_wind(&mut self, seconds: f32, wind: &genos_foliage::Wind) {
        let velocity = wind.sample(Vec3::ZERO, seconds);
        let speed = velocity.x.hypot(velocity.z);
        self.set_plant_wind(seconds, speed / 6.);
        if self.plant_wind.strength > 0. {
            self.plant_wind.direction = [velocity.x / speed, velocity.z / speed];
        }
    }

    /// Add one static, upright, vertex-coloured mesh in unit-height local space.
    /// Each variant owns its surface slot. Restore the surface mark when removing it.
    /// Main raster passes only, like grass this does not supply GI casters.
    ///
    /// # Errors
    /// Rejects incomplete triangle streams, invalid scales or transforms and batches
    /// outside the 16-bit placement range.
    pub fn add_plants(
        &mut self,
        vertices: Vec<[f32; 3]>,
        normals: Vec<[f32; 3]>,
        colors: Vec<[f32; 3]>,
        plants: &[Plant],
    ) -> Result<usize, String> {
        self.register_plants(vertices, normals, colors, plants, [0.; 3])
    }

    pub(super) fn register_plants(
        &mut self,
        vertices: Vec<[f32; 3]>,
        normals: Vec<[f32; 3]>,
        colors: Vec<[f32; 3]>,
        plants: &[Plant],
        extra: [f32; 3],
    ) -> Result<usize, String> {
        if vertices.is_empty()
            || !vertices.len().is_multiple_of(3)
            || vertices.len() != normals.len()
            || vertices.len() != colors.len()
            || plants.is_empty()
            || plants.len() > usize::from(u16::MAX)
        {
            return Err("expected coloured plant triangles and 1..65535 placements".into());
        }
        let (bounds, placements) = placements(&vertices, plants)?;
        let slot = self.surfaces.len();
        self.surfaces.push(Surface {
            two_sided: true,
            roughness: 0.9,
            ..Surface::default()
        });
        let mut batch = Batch::new(slot, placements, extra);
        batch.albedo = Albedo::from_faces(&vertices, &colors);
        self.plants.insert(slot, batch);
        let index = self.objects.len();
        self.objects.push(Object {
            hidden: false,
            affects_light: false,
            bounds,
            kind: DrawKind::Mesh {
                vertices: vertices.into(),
                normals: normals.into(),
                colors: colors.into(),
                texcoords: Default::default(),
                pose: identity_pose(),
                color: [1.; 3],
                emission: [0.; 3],
                surface: Some(slot),
            },
        });
        Ok(index)
    }
}

fn placements(vertices: &[[f32; 3]], plants: &[Plant]) -> Result<(Bounds, Vec<Placement>), String> {
    let mut radius = 0.0_f32;
    let mut bottom = f32::MAX;
    let mut top = f32::MIN;
    for &[x, y, z] in vertices {
        radius = radius.max(x.hypot(z));
        bottom = bottom.min(y);
        top = top.max(y);
    }
    let mut low = [f32::MAX; 3];
    let mut high = [f32::MIN; 3];
    let mut placements = Vec::with_capacity(plants.len());
    for &Plant { root, height, yaw } in plants {
        if height <= 0.
            || ![root.x, root.y, root.z, height, yaw]
                .into_iter()
                .all(f32::is_finite)
        {
            return Err("expected finite plant transform with positive height".into());
        }
        let (sin, cos) = yaw.sin_cos();
        let bounds = Bounds {
            center: [root.x, root.y + height * f32::midpoint(bottom, top), root.z],
            half: [
                radius * height,
                height * (top - bottom) * 0.5,
                radius * height,
            ],
        };
        let envelope = padded(bounds, height * flex(height));
        for k in 0..3 {
            low[k] = low[k].min(envelope.center[k] - envelope.half[k]);
            high[k] = high[k].max(envelope.center[k] + envelope.half[k]);
        }
        let (phase_sin, phase_cos) = (0.21 * root.x + 0.12 * root.z).sin_cos();
        placements.push(Placement {
            bounds,
            record: BoneDualQuat {
                real: [root.x, root.y, root.z, height],
                dual: [cos, sin, phase_sin, phase_cos],
            },
        });
    }
    Ok((
        Bounds {
            center: std::array::from_fn(|i| f32::midpoint(low[i], high[i])),
            half: std::array::from_fn(|i| (high[i] - low[i]) * 0.5),
        },
        placements,
    ))
}

fn build_replacement(object: &Object, plants: &[Plant]) -> (Bounds, Batch) {
    let DrawKind::Mesh { vertices, surface: Some(slot), .. } = &object.kind else {
        unreachable!("a planted object must retain its species mesh");
    };
    let (bounds, data) = placements(vertices, plants)
        .unwrap_or_else(|error| unreachable!("invalid placements for surface {slot}: {error}"));
    (bounds, Batch::new(*slot, data, [0.; 3]))
}

pub(super) fn install(world: &mut World, object: usize, (bounds, mut batch): (Bounds, Batch)) {
    world.objects[object].bounds = bounds;
    world.objects[object].hidden = false;
    let Some(old) = world.plants.get_mut(&batch.family) else {
        unreachable!("missing planted surface {}", batch.family);
    };
    batch.kind = old.kind;
    batch.albedo = old.albedo;
    batch.shadow_slots = old.shadow_slots;
    *old = batch;
}

pub(crate) fn replant(world: &mut World, object: usize, plants: &[Plant]) {
    let replacement = build_replacement(&world.objects[object], plants);
    install(world, object, replacement);
}

pub(super) fn replant_groups(world: &mut World, groups: &[(usize, &[Plant])]) {
    if groups.is_empty() {
        return;
    }
    let inputs: Vec<_> = groups.iter().map(|&(i, plants)| (&world.objects[i], plants)).collect();
    for (&(object, _), replacement) in groups.iter().zip(build_groups(&inputs)) {
        install(world, object, replacement);
    }
}

pub(super) fn build_groups(groups: &[(&Object, &[Plant])]) -> Vec<(Bounds, Batch)> {
    let count: usize = groups.iter().map(|(_, plants)| plants.len()).sum();
    if groups.len() < 2 || count < 4096 {
        return groups.iter().map(|&(object, plants)| build_replacement(object, plants)).collect();
    }
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(6)).min(groups.len());
    let mut ready: Vec<_> = groups.iter().map(|_| None).collect();
    let mut jobs: Vec<_> = groups.iter().zip(&mut ready).collect();
    jobs.sort_unstable_by_key(|((_, plants), _)| std::cmp::Reverse(plants.len()));
    let mut lanes: Vec<Vec<_>> = (0..workers).map(|_| Vec::new()).collect();
    for (i, job) in jobs.into_iter().enumerate() {
        lanes[i % workers].push(job);
    }
    thread_local! {
        static REPLANT: std::cell::RefCell<crate::pack::workers::Team> = std::cell::RefCell::default();
    }
    REPLANT.with_borrow_mut(|team| {
        team.run(&mut lanes, |lane| {
            for (&(object, plants), result) in lane.drain(..) {
                *result = Some(build_replacement(object, plants));
            }
        });
    });
    ready.into_iter().map(|result| result.unwrap_or_else(|| unreachable!("unbuilt plant batch"))).collect()
}

/// Vertex order is [original forks, common limbs, alternate forks]. Each
/// version therefore occupies a single contiguous slice of the same upload.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BranchRange {
    pub(crate) original_count: usize,
    pub(crate) head: u32,
    pub(crate) tail: u32,
    pub(crate) voxel_colors: [[u32; 2]; 2],
}

pub(crate) fn append_visible(
    batch: &Batch,
    members: &[u16],
    flags: Option<&[Visibility]>,
    vp: &[f32; 16],
    lens: Option<&[f32; 16]>,
    wind: PlantWind,
    records: &mut Vec<BoneDualQuat>,
) -> ((u32, u32), u32, u32) {
    let wind = if matches!(batch.kind, super::spatial::BatchKind::Rigid | super::spatial::BatchKind::Rock) {
        PlantWind::default()
    } else {
        wind
    };
    let first = records.len();
    // Lens-only, shared, main-only. Both passes use contiguous ranges.
    let mut inner = first;
    let mut end = first;
    for &id in members {
        let id = usize::from(id);
        let p = &batch.index.plants[id];
        let hit = if let Some(flags) = flags {
            if flags[id] == Visibility::Hidden {
                continue;
            }
            flags[id] != Visibility::Main
        } else {
            let bounds = p.wind_bounds(wind);
            if !in_view(vp, bounds) {
                continue;
            }
            lens.is_some_and(|matrix| in_view(matrix, bounds))
        };
        let next = records.len();
        records.push(p.animated(wind));
        if hit {
            records.swap(end, next);
            if flags.is_some_and(|f| f[id] == Visibility::Lens) {
                records.swap(inner, end);
                inner += 1;
            }
            end += 1;
        }
    }
    (
        (
            u32::try_from(first).unwrap_or_default(),
            u32::try_from(records.len() - first).unwrap_or_default(),
        ),
        u32::try_from(end - first).unwrap_or_default(),
        u32::try_from(inner - first).unwrap_or_default(),
    )
}

#[test]
fn the_lens_shares_replayable_wind_records_including_edge_plants() -> Result<(), String> {
    use genos_scene::{Floor, Scene};
    let mut world = World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 5.,
        half_z: 5.,
        color: [0.; 3],
    }));
    let slot = world.surfaces.len();
    world.add_plants(
        vec![[-0.01, 0., 0.], [0.01, 0., 0.], [0., 1., 0.]],
        vec![[0., 0., 1.]; 3],
        vec![[1.; 3]; 3],
        &[0.8, 0.52, 0., 1.02, 2.].map(|x| Plant {
            root: Vec3::new(x, 0., 0.5),
            height: 1.,
            yaw: 0.,
        }),
    )?;
    let pack = |world: &World| {
        let vp = identity_pose();
        let mut lens = vp;
        lens[0] = 2.;
        let mut records = vec![BoneDualQuat::IDENTITY];
        let range = append_visible(
            &world.plants[&slot],
            &world.plants[&slot].members,
            None,
            &vp,
            Some(&lens),
            world.plant_wind,
            &mut records,
        );
        (range, records)
    };
    let still = pack(&world);
    assert_eq!(still.0, ((1, 3), 1, 0));
    assert_eq!(&still.1[1].dual[2..], &[0., 0.]);
    world.set_plant_wind(1., 0.2);
    let moving = pack(&world);
    assert_eq!(moving.0, ((1, 4), 2, 0));
    assert_eq!(moving.1[0], BoneDualQuat::IDENTITY);
    assert!(moving.1[1..3].iter().all(|p| p.real[0] < 0.6));
    assert!(moving.1[3..].iter().all(|p| p.real[0] > 0.6));
    world.set_plant_wind(2., 0.2);
    assert_ne!(pack(&world), moving);
    world.set_plant_wind(1., 0.2);
    assert_eq!(pack(&world), moving);
    world.set_plant_wind(2., 0.);
    assert_eq!(pack(&world), still);
    Ok(())
}

#[test]
fn cliff_rocks_keep_their_pose_in_wind_after_a_zone_edit() -> Result<(), String> {
    use genos_scene::{Floor, Scene};
    let mut world = World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO, half_x: 5., half_z: 5., color: [0.; 3],
    }));
    let object = world.objects.len();
    let slot = world.surfaces.len();
    let mut rocks = [Plant { root: Vec3::new(0., 0., 0.5), height: 1., yaw: 0.2 }];
    world.add_terrain_rocks(super::PlantMesh {
        vertices: vec![[-0.1, 0., 0.], [0.1, 0., 0.], [0., 1., 0.]],
        normals: vec![[0., 0., 1.]; 3], colors: vec![[1.; 3]; 3],
    }, &rocks)?;
    rocks[0].height = 1.3;
    world.replant_terrain_plants(object, &rocks);
    world.set_plant_wind(4., 1.);
    let batch = &world.plants[&slot];
    let mut records = Vec::new();
    append_visible(batch, &batch.members, None, &identity_pose(), None, world.plant_wind, &mut records);
    assert_eq!(records.len(), 1);
    assert_eq!(&records[0].dual[2..], &[0., 0.]);
    Ok(())
}
