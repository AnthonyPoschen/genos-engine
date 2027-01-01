//! A separate render world keeps draft roots, draw handles and terrain out of the map.
use genos_foliage::grass::Grass;
use genos_json::Value;
use genos_render::{
    foliage::GrassDraw, Bounds, DrawKind, Object, Surface, TerrainPatch, TerrainSample,
    TerrainVertex, World, MAT_TERRAIN,
};
use genos_scene::{solar_angles, sun_direction, Floor, Light, Scene, Sky, SunClock, Vec3};
use std::collections::BTreeMap;
use std::path::Path;

const HALF: f32 = 16.;

pub(super) struct Daylight {
    pub hour: f32,
    clock: SunClock,
    sun: [f32; 3],
    sky: [f32; 3],
}

impl Daylight {
    pub fn new(scene: &Scene) -> Self {
        Self {
            hour: 9.,
            clock: scene.sun_clock,
            sun: scene
                .lights()
                .find(|l| genos_scene::is_sun(l))
                .map_or([5.12, 4.88, 4.56], |l| l.color),
            sky: scene.sky.as_ref().map_or([0.36, 0.48, 0.62], |s| s.color),
        }
    }
}

pub(in crate::grass_brush) struct Patch {
    world: World,
    ground: World,
    scene_dir: std::path::PathBuf,
    sites: BTreeMap<String, usize>,
    tree_ids: Vec<String>,
    plants: GrassDraw,
    trees: GrassDraw,
    counts: [usize; 3],
    areas: Vec<u16>,
    pub(super) shares: Vec<Vec<f32>>,
    pub(super) extent: f32,
}

impl Patch {
    pub(super) fn new(
        history: &Value,
        tree_ids: Vec<String>,
        daylight: &Daylight,
        scene_dir: &Path,
    ) -> Result<Self, String> {
        let mut preview = Self {
            world: stage(),
            ground: stage(),
            scene_dir: scene_dir.to_owned(),
            sites: BTreeMap::new(),
            tree_ids,
            plants: GrassDraw::default(),
            trees: GrassDraw::default(),
            counts: [0; 3],
            areas: Vec::new(),
            shares: vec![],
            extent: 640.,
        };
        preview.relight(daylight);
        preview.refresh(history)?;
        Ok(preview)
    }

    pub(super) fn relight(&mut self, daylight: &Daylight) {
        let Daylight {
            hour,
            clock,
            sun,
            sky,
        } = *daylight;
        // Scenes with a solar clock follow their latitude and season. Fixed
        // rigs use a twelve-hour arc with sunrise at 06:00 and noon at 60°.
        let (azimuth, elevation) = if clock.follow {
            solar_angles(clock.latitude, clock.day_of_year, hour)
        } else {
            let arc = (hour - 6.).rem_euclid(24.) / 12.;
            (90. + 180. * arc, 60. * (arc * std::f32::consts::PI).sin())
        };
        let height = (elevation.abs() / 60.).min(1.);
        let mix =
            |a: [f32; 3], b: [f32; 3], t: f32| std::array::from_fn(|i| a[i] * (1. - t) + b[i] * t);
        let twilight = [0.16, 0.095, 0.085];
        let fade = (height * 5.).min(1.);
        let (direction, color, sky) = if elevation >= 0. {
            (
                sun_direction(azimuth, elevation, 1.),
                mix([2.8, 1.05, 0.42], sun, height.sqrt()).map(|c| c * fade),
                mix(twilight, sky, height.sqrt()),
            )
        } else {
            (
                sun_direction(azimuth + 180., -elevation, 1.),
                [0.075, 0.105, 0.175].map(|c| c * height),
                mix(twilight, [0.006, 0.011, 0.026], fade),
            )
        };
        for world in [&mut self.world, &mut self.ground] {
            world.scene.lighting.time_of_day = hour;
            world.scene.sun_clock = clock;
            world.scene.sky = Some(Sky { color: sky });
            *world.scene.light_mut(0) = Light {
                position: Vec3::ZERO,
                direction,
                color,
            };
        }
    }

    pub(super) fn ground(&self) -> &World {
        &self.ground
    }

    pub(in crate::grass_brush) fn world(&self) -> &World {
        &self.world
    }

    pub(super) fn percentage(&self, index: usize) -> f32 {
        f32::from(self.areas.get(index).copied().unwrap_or(0)) * 100. / 4096.
    }

    pub(in crate::grass_brush) fn counts(&self) -> [usize; 3] {
        self.counts
    }

    pub(super) fn repaint_edges(&mut self, history: &Value) -> Result<(), String> {
        // Resolve only the brush records. The distant eye skips root generation.
        let field = Grass::terrain_from_json_with_trees(
            history,
            Vec3::X * 10000.,
            self.tree_ids.clone(),
            |_, _| None,
        )?;
        self.world.set_painted_cover(&field);
        self.ground.set_painted_cover(&field);
        Ok(())
    }
    pub(in crate::grass_brush) fn refresh(&mut self, history: &Value) -> Result<(), String> {
        let field = Grass::terrain_from_json_with_trees(
            history,
            Vec3::ZERO,
            self.tree_ids.clone(),
            |x, z| (x.abs() <= HALF && z.abs() <= HALF).then_some(0.),
        )?;
        // Resolve new meshes before touching the last valid preview. Existing meshes
        // keep their upload slots as the author changes weights and patch sizes.
        for id in field.procedural_mesh_ids() {
            let draw = if field.is_tree_mesh(id) {
                &mut self.trees
            } else {
                &mut self.plants
            };
            if !draw.has_mesh(id) {
                genos_scene_program::brush_mesh(&self.scene_dir, id)
                    .and_then(|mesh| draw.register_mesh(id, mesh))
                    .map_err(|e| format!("{id}: {e}"))?;
            }
        }
        self.plants.load_details(field.detail_meshes(), |id| {
            genos_scene_program::brush_mesh(&self.scene_dir, id)
        })?;
        let trees = field.painted_trees([0.; 2], HALF * std::f32::consts::SQRT_2);
        // Sample local target shares independently of the fine clump noise.
        let layers = field.terrain_layers(0);
        self.shares = vec![Vec::with_capacity(41 * 41); layers.len()];
        for z in -20i16..=20 {
            for x in -20i16..=20 {
                let point = [x, z].map(|a| f32::from(a) * self.extent / 40.);
                let mut total = 0.;
                for (layer, channel) in layers.iter().zip(&mut self.shares) {
                    let weight = layer.local_weight(point);
                    total += weight;
                    channel.push(weight);
                }
                for channel in &mut self.shares {
                    *channel.last_mut().ok_or("Missing terrain weight")? /= total;
                }
            }
        }
        self.areas = vec![0; field.terrain_layers(0).len()];
        for z in 0..64u16 {
            for x in 0..64u16 {
                let p = [x, z].map(|c| f32::midpoint(f32::from(c), 0.5) - HALF);
                if let Some(i) = field.layer_index(0, p) {
                    self.areas[i] += 1;
                }
            }
        }
        self.world.set_painted_cover(&field);
        self.ground.set_painted_cover(&field);
        self.plants.replant(&mut self.world, &field);
        self.trees.replant_trees(&mut self.world, trees.iter());
        self.counts = [0, 0, trees.len()];
        self.update_sites(&field)?;
        self.world.refresh_plant_shadows();
        for clump in field.clumps_for_view(self.world.vegetation_focal_px) {
            let kind = clump
                .mesh
                .as_deref()
                .map_or(super::Kind::Grass, super::Kind::of);
            self.counts[usize::from(kind == super::Kind::Plant)] += 1;
        }
        Ok(())
    }

    // Authored sites scale the original model, while the grass brush normalises
    // model height. Use terrain batches here so the preview matches the map.
    fn update_sites(&mut self, field: &Grass) -> Result<(), String> {
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for site in field.planted_instances() {
            let id = site.mesh.ok_or("Plant missing mesh")?;
            self.counts[if field.is_tree_mesh(&id) { 2 } else { 1 }] += 1;
            groups.entry(id).or_default().push(genos_render::foliage::Plant {
                root: site.root,
                yaw: site.yaw,
                height: site.height,
            });
        }
        for (id, &slot) in &self.sites {
            let batch = groups.remove(id.as_str()).unwrap_or_default();
            self.world.replant_terrain_plants(slot, &batch);
        }
        for (id, batch) in groups {
            let mesh = genos_scene_program::brush_mesh(&self.scene_dir, &id)?;
            let slot = self.world.objects.len();
            self.world.add_terrain_plants(mesh, &batch)?;
            self.sites.insert(id.to_string(), slot);
        }
        Ok(())
    }
}

fn stage() -> World {
    let mut scene = Scene::empty(Floor {
        position: Vec3::new(0., -0.15, 0.),
        half_x: 240.,
        half_z: 240.,
        color: [0.052, 0.083, 0.105],
    });
    scene.push_light(Light {
        position: Vec3::ZERO,
        direction: -Vec3::Y,
        color: [0.; 3],
    });
    scene.lighting.cone.enabled = true;
    scene.lighting.cone.sun = true;
    scene.lighting.shadows.enabled = true;
    scene.lighting.sky = true;
    scene.hdr.legacy_bytes = false;
    scene.hdr.display = genos_scene::DisplayTransform::Agx;
    let mut world = World::from_scene(scene);
    // The preview tile is the ground. The placeholder floor would extend
    // the light field hundreds of metres beyond the planting.
    for object in &mut world.objects {
        if matches!(object.kind, DrawKind::Fixed(genos_render::FixedPart::Floor)) {
            object.hidden = true;
            object.affects_light = false;
        }
    }
    world.terrain_horizon_m = 512.;
    let tile = TerrainSample {
        height: 0.,
        normal: [0., 1., 0.],
        color: [0.235, 0.108, 0.056],
    };
    let corners = [[-HALF, -HALF], [-HALF, HALF], [HALF, -HALF], [HALF, HALF]];
    let vertices = [0, 1, 2, 2, 1, 3].map(|i| TerrainVertex::new(corners[i], tile, tile));
    let surface = world.surfaces.len();
    world.surfaces.push(Surface {
        material_flags: MAT_TERRAIN,
        ..Surface::default()
    });
    world.objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [0.; 3],
            half: [HALF, 0.1, HALF],
        },
        kind: DrawKind::Terrain {
            patch: TerrainPatch::new(vertices.to_vec()),
            surface,
            blend: 0.,
        },
    });
    world
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_coverage_clears_then_restores_visible_plants() -> Result<(), String> {
        let paint = r#"{
            "terrains":{"Turf":{"ground":"grass","coverage":1,"mix":[{"mesh":"grass:0","weight":1}]}},
            "templates":{"Park":[{"terrain":"Turf","weight":1,"clump":[3,8]}]},
            "strokes":[{"template":"Park","polygon":[[-16,-16],[16,-16],[16,16],[-16,16]],
                "seed":13,"density":110,"length":[0.1,0.2],"width":0.025}]
        }"#;
        let turf = genos_json::parse(paint)?;
        let daylight = Daylight::new(&stage().scene);
        let mut patch = Patch::new(&turf, vec![], &daylight, Path::new("."))?;
        let visible = |p: &Patch| {
            p.world()
                .objects
                .iter()
                .any(|obj| !obj.hidden && matches!(obj.kind, DrawKind::Mesh { .. }))
        };
        let planted = patch.counts();
        assert!(planted[0] > 0 && visible(&patch));
        let bad = genos_json::parse(&paint.replace("grass:0", "unavailable"))?;
        assert!(patch.refresh(&bad).is_err());
        assert_eq!(patch.counts(), planted);
        assert!(visible(&patch));
        patch.refresh(&genos_json::parse(
            &paint.replace("\"coverage\":1", "\"coverage\":0"),
        )?)?;
        assert_eq!(patch.counts(), [0; 3]);
        assert!(!visible(&patch));
        patch.refresh(&turf)?;
        assert_eq!(patch.counts(), planted);
        assert!(visible(&patch));
        Ok(())
    }
}
