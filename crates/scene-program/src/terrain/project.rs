//! A project viewport streams the landscape independently from the editable solids.
use super::{Entry, Kind, Stream, World};
use crate::outdoor_world;
use genos_scene::{Camera, Scene};

/// A single resident landscape. The project document owns edits and the view owns its camera.
pub struct ProjectTerrain {
    stream: Stream,
    world: World,
    environment: Scene,
}

impl ProjectTerrain {
    /// Open only the terrain assets relative to the selected scene file.
    ///
    /// # Errors
    /// Reports a missing source, checkpoint or invalid terrain asset.
    pub fn open(entry: &Entry) -> Result<Self, String> {
        let Kind::Terrain {
            sun, sky, lamps, ..
        } = &entry.kind
        else {
            return Err("Expected a terrain scene".into());
        };
        let dir = entry
            .path
            .as_deref()
            .and_then(std::path::Path::parent)
            .ok_or("Missing scene path")?;
        if entry.checkpoints.is_empty() {
            return Err("Missing terrain checkpoint".into());
        }
        let mut world = outdoor_world(sun.as_ref(), *sky, lamps);
        world.scene.water.clone_from(&entry.water);
        crate::adopt_hdr_preset(&mut world.scene);
        world.scene.lighting.clouds = entry.clouds;
        world.scene.lighting.atmosphere_per_km = entry.atmosphere_per_km;
        crate::apply_entry_hdr(&mut world.scene.hdr, entry);
        let mut environment = world.scene.clone();
        let stream = Stream::open(dir, entry, &mut world, &mut environment)?.ok_or("Missing terrain stream")?;
        Ok(Self {
            stream,
            world,
            environment,
        })
    }

    /// Keep resident tiles, textures and authored lighting when a drag or shared edit
    /// replaces the fixed objects. Rebind the landscape only on topology changes.
    pub fn replace_solids(&mut self, mut scene: Scene) {
        let old = &self.environment;
        scene.set_lights(old.lights_cloned());
        scene.sky.clone_from(&old.sky);
        scene.water.clone_from(&old.water);
        scene.lighting.clouds = old.lighting.clouds;
        scene.lighting.atmosphere_per_km = old.lighting.atmosphere_per_km;
        scene.hdr.clone_from(&old.hdr);
        scene.floor.clone_from(&old.floor);
        scene.sync_floor();
        if self.world.scene.solid_len() == scene.solid_len()
            && self.world.scene.wall_len() == scene.wall_len()
        {
            self.world.scene = scene;
        } else {
            let mut next = World::from_scene(scene);
            self.stream.move_to(&mut self.world, &mut next);
            self.world = next;
        }
    }

    /// Stream around this view and set the projection range for its sample spacing.
    ///
    /// # Errors
    /// Reports errors reading the visible tiles and foliage.
    pub fn frame(&mut self, camera: &mut Camera) -> Result<&mut World, String> {
        camera.far = self.stream.view_m();
        let p = camera.position;
        self.stream.update([p.x, p.y, p.z], &mut self.world)?;
        camera.physics.terrain_frame = self.stream.frame_at(p);
        Ok(&mut self.world)
    }

    /// Height of the resident terrain at this position.
    #[must_use]
    pub fn height(&self, eye: genos_scene::Vec3) -> Option<f32> {
        self.stream.ground.survey_height(eye, self.world.scene.water.sea_level())
    }

    /// Regional pack origins and sizes in cells, independent of streamed tiles.
    pub fn grid_bounds(&self) -> impl Iterator<Item = ([i32; 2], [u32; 2])> + '_ {
        self.stream.grid_bounds()
    }

    /// World width of one loaded terrain cell.
    #[must_use]
    pub fn cell_m(&self) -> f32 {
        self.stream.cell_m()
    }
}
