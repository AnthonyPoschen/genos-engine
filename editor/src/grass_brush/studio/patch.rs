//! A separate render world keeps draft roots, draw handles and terrain out of the map.
use genos_foliage::grass::Grass;
use genos_json::Value;
use genos_render::{
    foliage::GrassDraw, Bounds, DrawKind, Object, Surface, TerrainPatch, TerrainSample,
    TerrainVertex, World, MAT_TERRAIN,
};
use genos_scene::{Floor, Light, Scene, Sky, Vec3};
use std::path::Path;

const HALF: f32 = 16.;

pub(in crate::grass_brush) struct Patch {
    world: World,
    ground: World,
    tree_ids: Vec<String>,
    plants: GrassDraw,
    trees: GrassDraw,
    counts: [usize; 3],
    areas: Vec<u16>,
    pub(super) shares: Vec<Vec<f32>>,
    pub(super) extent: f32,
}

impl Patch {
    pub(in crate::grass_brush) fn new(
        history: &Value,
        tree_ids: Vec<String>,
    ) -> Result<Self, String> {
        let mut preview = Self {
            world: stage(),
            ground: stage(),
            tree_ids,
            plants: GrassDraw::default(),
            trees: GrassDraw::default(),
            counts: [0; 3],
            areas: Vec::new(),
            shares: vec![],
            extent: 640.,
        };
        preview.refresh(history)?;
        Ok(preview)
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
        for id in field.mesh_ids() {
            let draw = if field.is_tree_mesh(id) {
                &mut self.trees
            } else {
                &mut self.plants
            };
            if !draw.has_mesh(id) {
                let dir = std::env::var_os("GENOS_SCENES").ok_or("missing scene directory")?;
                genos_scene_program::brush_mesh(Path::new(&dir), id)
                    .and_then(|mesh| draw.register_mesh(id, mesh))
                    .map_err(|e| format!("{id}: {e}"))?;
            }
        }
        self.plants.load_details(field.detail_meshes(), |id| {
            let dir = std::env::var_os("GENOS_SCENES").ok_or("missing scene directory")?;
            genos_scene_program::brush_mesh(Path::new(&dir), id)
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
                    *channel.last_mut().unwrap() /= total;
                }
            }
        }
        self.areas = vec![0; field.terrain_layers(0).len()];
        for z in 0..64u16 {
            for x in 0..64u16 {
                let p = [x, z].map(|c| (f32::from(c) + 0.5) * 0.5 - HALF);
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
        for clump in field.clumps_for_view(self.world.vegetation_focal_px) {
            let kind = clump
                .mesh
                .as_deref()
                .map_or(super::Kind::Grass, super::Kind::of);
            self.counts[usize::from(kind == super::Kind::Plant)] += 1;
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
    scene.sky = Some(Sky {
        color: [0.36, 0.48, 0.62],
    });
    scene.push_light(Light {
        position: Vec3::ZERO,
        direction: Vec3::new(0.78, -1., 0.57).normalize(),
        color: [5.12, 4.88, 4.56],
    });
    scene.lighting.cone.enabled = false;
    scene.lighting.ambient.mode = genos_scene::AmbientMode::Hemisphere;
    scene.lighting.ambient.color = [0.60, 0.69, 0.79];
    scene.lighting.ambient.ground = [0.28, 0.24, 0.20];
    scene.lighting.ambient.intensity = 3.6;
    scene.hdr.legacy_bytes = false;
    scene.hdr.display = genos_scene::DisplayTransform::Agx;
    scene.lighting.shadows.enabled = false;
    let mut world = World::from_scene(scene);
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
        let mut patch = Patch::new(&turf, vec![])?;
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
