//! Draw order for the walls, solids, and lights stored on [`Scene`].
//!
//! The values live in the archetype columns. Each kind also keeps the handle
//! order a script or a removal produced. The renderer rebuilds `FixedPart`
//! ordinals from that order, so a wall that was index 2 is still index 2
//! until something removes a wall in front of it.

#![expect(
    clippy::panic,
    reason = "a draw-list index panics when the ordinal is out of range, the same contract as a slice"
)]
#![expect(
    clippy::expect_used,
    reason = "the floor row is the first spawn in an empty store"
)]

use std::sync::Arc;

use genos_ecs::{SceneHandle, World};

use crate::model::Model;
use crate::transform::{attach_transform, LocalTransform};
use crate::types::{Floor, Light, Scene, Solid, Wall};
use crate::{
    DebugSettings, EventLoopSettings, FogSettings, FpsCounterSettings, GeometrySettings,
    HdrSettings, LightingSettings, MenuSettings, ParticleSettings, ReflectionSettings,
};

/// Clones share a revision until either copy takes mutable access. Two
/// independently edited copies can have the same ECS clock but different rows.
#[derive(Clone)]
pub(crate) struct Objects {
    world: World,
    revision: Arc<()>,
    // A moving sun changes a Light value without touching the hierarchy.
    non_light_revision: Arc<()>,
}

impl std::ops::Deref for Objects {
    type Target = World;

    fn deref(&self) -> &World {
        &self.world
    }
}

impl std::ops::DerefMut for Objects {
    fn deref_mut(&mut self) -> &mut World {
        Arc::make_mut(&mut self.revision);
        Arc::make_mut(&mut self.non_light_revision);
        &mut self.world
    }
}

impl Scene {
    /// An empty room: one floor row, no walls, solids, or lights.
    ///
    /// # Panics
    ///
    /// The floor row is the first spawn. That spawn does not fail.
    #[must_use]
    pub fn empty(floor: Floor) -> Self {
        let mut objects = World::new();
        let floor_handle = objects.spawn_with(floor.clone()).expect("floor");
        attach_transform(&mut objects, floor_handle, floor.position);
        Self {
            floor,
            objects: Objects {
                world: objects,
                revision: Arc::new(()),
                non_light_revision: Arc::new(()),
            },
            floor_handle,
            wall_order: Vec::new(),
            solid_order: Vec::new(),
            light_order: Vec::new(),
            spotlights: std::collections::BTreeMap::new(),
            model_order: Vec::new(),
            cycle_rejects: 0,
            full_compares: 0,
            rhai_calls: 0,
            jobs: genos_jobs::JobSettings::low(),
            net: genos_net::NetSettings::default(),
            poses: crate::types::PoseCache::new(),
            ceiling: None,
            sky: None,
            night_sky: None,
            lighting: LightingSettings::default(),
            sun_clock: crate::SunClock::default(),
            debug: DebugSettings::default(),
            fps_counter: FpsCounterSettings::default(),
            scope: crate::ScopeSettings::default(),
            animation: crate::animation::AnimationSettings::preset(crate::animation::AnimQuality::High),
            menu: MenuSettings::default(),
            event_loop: EventLoopSettings::default(),
            reflections: ReflectionSettings::default(),
            water: crate::water::Water::new(),
            water_seconds: 0.0,
            hdr: HdrSettings::default(),
            fog: FogSettings::default(),
            particles: ParticleSettings::default(),
            heat: crate::HeatSettings::default(),
            geometry: GeometrySettings::default(),
        }
    }

    /// Place `walls`, then `solids`, then `lights`, after the floor row.
    ///
    /// The vec order is the draw order. Handles follow that order.
    #[must_use]
    pub fn from_lists(
        floor: Floor,
        walls: Vec<Wall>,
        solids: Vec<Solid>,
        lights: Vec<Light>,
    ) -> Self {
        let mut scene = Self::empty(floor);
        scene.extend_walls(walls);
        scene.extend_solids(solids);
        scene.extend_lights(lights);
        scene
    }

    /// Copy of `self` with a new draw list. Settings and the floor stay.
    #[must_use]
    pub fn replace_parts(&self, walls: Vec<Wall>, solids: Vec<Solid>, lights: Vec<Light>) -> Self {
        let mut scene = Self::from_lists(self.floor.clone(), walls, solids, lights);
        for (&handle, &spot) in &self.spotlights {
            if let Some(i) = self.light_order.iter().position(|h| *h == handle) {
                if let Some(next) = scene.light_handle(i).filter(|_| self.light(i) == scene.light(i)) {
                    scene.spotlights.insert(next, spot);
                }
            }
        }
        scene.ceiling.clone_from(&self.ceiling);
        scene.sky.clone_from(&self.sky);
        scene.lighting.clone_from(&self.lighting);
        scene.debug.clone_from(&self.debug);
        scene.fps_counter = self.fps_counter;
        scene.scope = self.scope;
        scene.menu.clone_from(&self.menu);
        scene.event_loop = self.event_loop;
        scene.reflections = self.reflections;
        scene.water.clone_from(&self.water);
        scene.water_seconds = self.water_seconds;
        scene.hdr.clone_from(&self.hdr);
        scene.fog.clone_from(&self.fog);
        scene.particles.clone_from(&self.particles);
        scene.geometry = self.geometry;
        scene.jobs = self.jobs;
        scene.net.clone_from(&self.net);
        scene
    }

    /// Write the floor field into its row when the bits differ.
    pub fn sync_floor(&mut self) {
        let stale = self
            .objects
            .get::<Floor>(self.floor_handle)
            .is_none_or(|row| !same_floor(row, &self.floor));
        if !stale {
            return;
        }
        let floor = self.floor.clone();
        let handle = self.floor_handle;
        let _ = self.objects.insert(handle, floor);
    }

    /// The store the draw lists name.
    #[must_use]
    pub const fn object_world(&self) -> &World {
        &self.objects.world
    }

    /// Handle of the floor row. It is index 0, generation 1, on a scene built
    /// by [`Self::empty`] or [`Self::from_lists`].
    #[must_use]
    pub const fn floor_handle(&self) -> SceneHandle {
        self.floor_handle
    }

    /// Walls in draw order.
    pub fn walls(&self) -> impl Iterator<Item = &Wall> {
        let objects = &self.objects;
        self.wall_order
            .iter()
            .filter_map(|handle| objects.get(*handle))
    }

    /// Solids in draw order.
    pub fn solids(&self) -> impl Iterator<Item = &Solid> {
        let objects = &self.objects;
        self.solid_order
            .iter()
            .filter_map(|handle| objects.get(*handle))
    }

    /// Lights in draw order.
    pub fn lights(&self) -> impl Iterator<Item = &Light> {
        let objects = &self.objects;
        self.light_order
            .iter()
            .filter_map(|handle| objects.get(*handle))
    }

    #[must_use]
    pub fn wall_len(&self) -> usize {
        self.wall_order.len()
    }

    #[must_use]
    pub fn solid_len(&self) -> usize {
        self.solid_order.len()
    }

    #[must_use]
    pub fn light_len(&self) -> usize {
        self.light_order.len()
    }

    #[must_use]
    pub fn walls_cloned(&self) -> Vec<Wall> {
        self.walls().cloned().collect()
    }

    #[must_use]
    pub fn solids_cloned(&self) -> Vec<Solid> {
        self.solids().cloned().collect()
    }

    #[must_use]
    pub fn lights_cloned(&self) -> Vec<Light> {
        self.lights().cloned().collect()
    }

    /// # Panics
    ///
    /// `index` is past the last wall.
    #[must_use]
    pub fn wall(&self, index: usize) -> &Wall {
        match self.wall_at(index) {
            Some(wall) => wall,
            None => panic!("wall {index} is not in the draw list"),
        }
    }

    /// # Panics
    ///
    /// `index` is past the last solid.
    #[must_use]
    pub fn solid(&self, index: usize) -> &Solid {
        match self.solid_at(index) {
            Some(solid) => solid,
            None => panic!("solid {index} is not in the draw list"),
        }
    }

    /// # Panics
    ///
    /// `index` is past the last light.
    #[must_use]
    pub fn light(&self, index: usize) -> &Light {
        match self.light_at(index) {
            Some(light) => light,
            None => panic!("light {index} is not in the draw list"),
        }
    }

    #[must_use]
    pub fn wall_at(&self, index: usize) -> Option<&Wall> {
        let handle = *self.wall_order.get(index)?;
        self.objects.get(handle)
    }

    #[must_use]
    pub fn solid_at(&self, index: usize) -> Option<&Solid> {
        let handle = *self.solid_order.get(index)?;
        self.objects.get(handle)
    }

    #[must_use]
    pub fn light_at(&self, index: usize) -> Option<&Light> {
        let handle = *self.light_order.get(index)?;
        self.objects.get(handle)
    }

    /// # Panics
    ///
    /// `index` is past the last wall.
    pub fn wall_mut(&mut self, index: usize) -> &mut Wall {
        match self.wall_at_mut(index) {
            Some(wall) => wall,
            None => panic!("wall {index} is not in the draw list"),
        }
    }

    /// # Panics
    ///
    /// `index` is past the last solid.
    pub fn solid_mut(&mut self, index: usize) -> &mut Solid {
        match self.solid_at_mut(index) {
            Some(solid) => solid,
            None => panic!("solid {index} is not in the draw list"),
        }
    }

    /// # Panics
    ///
    /// `index` is past the last light.
    pub fn light_mut(&mut self, index: usize) -> &mut Light {
        match self.light_at_mut(index) {
            Some(light) => light,
            None => panic!("light {index} is not in the draw list"),
        }
    }

    #[must_use]
    pub fn wall_at_mut(&mut self, index: usize) -> Option<&mut Wall> {
        let handle = *self.wall_order.get(index)?;
        self.objects.borrow_mut(handle).ok()
    }

    #[must_use]
    pub fn solid_at_mut(&mut self, index: usize) -> Option<&mut Solid> {
        let handle = *self.solid_order.get(index)?;
        self.objects.borrow_mut(handle).ok()
    }

    #[must_use]
    pub fn light_at_mut(&mut self, index: usize) -> Option<&mut Light> {
        let handle = *self.light_order.get(index)?;
        Arc::make_mut(&mut self.objects.revision);
        self.objects.world.borrow_mut(handle).ok()
    }

    #[must_use]
    pub fn wall_handle(&self, index: usize) -> Option<SceneHandle> {
        self.wall_order.get(index).copied()
    }

    #[must_use]
    pub fn solid_handle(&self, index: usize) -> Option<SceneHandle> {
        self.solid_order.get(index).copied()
    }

    /// Draw-list index of a solid handle.
    #[must_use]
    pub fn solid_index(&self, handle: SceneHandle) -> Option<usize> {
        self.solid_order.iter().position(|item| *item == handle)
    }

    #[must_use]
    pub fn light_handle(&self, index: usize) -> Option<SceneHandle> {
        self.light_order.get(index).copied()
    }

    pub fn push_wall(&mut self, wall: Wall) {
        let translation = wall.position;
        if let Ok(handle) = self.objects.spawn_with(wall) {
            attach_transform(&mut self.objects, handle, translation);
            self.wall_order.push(handle);
        }
    }

    pub fn push_solid(&mut self, solid: Solid) {
        let translation = solid.position;
        if let Ok(handle) = self.objects.spawn_with(solid) {
            attach_transform(&mut self.objects, handle, translation);
            self.solid_order.push(handle);
        }
    }

    /// Models in spawn order. Each is one scene-store row.
    pub fn models(&self) -> impl Iterator<Item = (SceneHandle, &Model)> {
        let objects = &self.objects;
        self.model_order.iter().filter_map(move |handle| {
            objects.get::<Model>(*handle).map(|model| (*handle, model))
        })
    }

    /// Standalone saved models. Open documents are temporary. Terrain children
    /// come from their owning model and save only their placement overrides.
    pub fn saved_models(&self) -> impl Iterator<Item = (SceneHandle, &Model)> {
        self.models().filter(|(_, model)| model.document().is_none() && model.terrain_child_id().is_none())
    }

    /// Insert a model row. The handle stays until [`Self::despawn_model`].
    ///
    /// # Errors
    ///
    /// The store cannot take another object.
    pub fn spawn_model(&mut self, model: Model) -> Result<SceneHandle, genos_ecs::StoreError> {
        let handle = self.objects.spawn_with(model)?;
        self.model_order.push(handle);
        Ok(handle)
    }

    /// Replace the model on `handle`.
    ///
    /// # Errors
    ///
    /// `handle` is not a live model row.
    pub fn replace_model(&mut self, handle: SceneHandle, model: Model) -> Result<(), genos_ecs::StoreError> {
        if !self.model_order.contains(&handle) {
            return Err(genos_ecs::StoreError::Stale);
        }
        let mut slot = self.objects.get_mut::<Model>(handle)?;
        *slot = model;
        Ok(())
    }

    /// Remove a model row.
    ///
    /// # Errors
    ///
    /// `handle` is not a live model row.
    pub fn despawn_model(&mut self, handle: SceneHandle) -> Result<Model, genos_ecs::StoreError> {
        let model = self.objects.get::<Model>(handle).cloned().ok_or(genos_ecs::StoreError::Stale)?;
        self.objects.despawn(handle)?;
        self.model_order.retain(|item| *item != handle);
        Ok(model)
    }

    /// Aim a point lamp in world space. Invalid inputs leave the previous aim intact.
    pub fn aim_spotlight(
        &mut self,
        index: usize,
        direction: crate::Vec3,
        half_angle_degrees: f32,
        range_m: f32,
    ) -> bool {
        let Some(handle) = self.light_handle(index) else {
            return false;
        };
        let length = direction.length();
        if self.light(index).direction != crate::Vec3::ZERO
            || !length.is_finite()
            || length <= 1.0e-6
            || !(0.1..=90.0).contains(&half_angle_degrees)
            || !range_m.is_finite()
            || range_m <= 0.0
        {
            return false;
        }
        let spot = crate::Spotlight {
            axis: direction.normalize(),
            soft_spill: false,
            outer_cos: half_angle_degrees.to_radians().cos(),
            range_m,
        };
        self.spotlights.insert(handle, spot);
        true
    }

    /// Aim a spotlight with a continuous falloff into the forward hemisphere.
    /// The half angle describes the primary beam. The faint spill shares its shadow.
    pub fn aim_headlight(
        &mut self,
        index: usize,
        direction: crate::Vec3,
        half_angle_degrees: f32,
        range_m: f32,
    ) -> bool {
        if !self.aim_spotlight(index, direction, half_angle_degrees, range_m) {
            return false;
        }
        if let Some(spot) = self.spotlights.get_mut(&self.light_order[index]) {
            spot.soft_spill = true;
        }
        true
    }

    #[must_use]
    pub fn spotlight(&self, index: usize) -> Option<crate::Spotlight> {
        if self.spotlights.is_empty() || self.light_at(index)?.direction != crate::Vec3::ZERO {
            return None;
        }
        self.spotlights.get(&self.light_handle(index)?).copied()
    }

    /// Restore omnidirectional emission.
    pub fn clear_spotlight(&mut self, index: usize) {
        if let Some(handle) = self.light_handle(index) {
            self.spotlights.remove(&handle);
        }
    }

    pub fn push_light(&mut self, light: Light) {
        let translation = light.position;
        if let Ok(handle) = self.objects.spawn_with(light) {
            attach_transform(&mut self.objects, handle, translation);
            self.light_order.push(handle);
        }
    }

    pub fn extend_walls(&mut self, walls: impl IntoIterator<Item = Wall>) {
        for wall in walls {
            self.push_wall(wall);
        }
    }

    pub fn extend_solids(&mut self, solids: impl IntoIterator<Item = Solid>) {
        for solid in solids {
            self.push_solid(solid);
        }
    }

    pub fn extend_lights(&mut self, lights: impl IntoIterator<Item = Light>) {
        for light in lights {
            self.push_light(light);
        }
    }

    /// Replace the wall draw list. Handles of the previous walls are freed.
    pub fn set_walls(&mut self, walls: Vec<Wall>) {
        self.clear_walls();
        self.extend_walls(walls);
    }

    /// Replace the solid draw list. Handles of the previous solids are freed.
    pub fn set_solids(&mut self, solids: Vec<Solid>) {
        self.clear_solids();
        self.extend_solids(solids);
    }

    /// Replace the light draw list. Handles of the previous lights are freed.
    pub fn set_lights(&mut self, lights: Vec<Light>) {
        self.clear_lights();
        self.extend_lights(lights);
    }

    pub fn clear_walls(&mut self) {
        while let Some(handle) = self.wall_order.pop() {
            crate::hierarchy::detach_orphans(self, handle);
            let _ = self.objects.despawn(handle);
        }
    }

    pub fn clear_solids(&mut self) {
        while let Some(handle) = self.solid_order.pop() {
            crate::hierarchy::detach_orphans(self, handle);
            let _ = self.objects.despawn(handle);
        }
    }

    pub fn clear_lights(&mut self) {
        self.spotlights.clear();
        while let Some(handle) = self.light_order.pop() {
            crate::hierarchy::detach_orphans(self, handle);
            let _ = self.objects.despawn(handle);
        }
    }

    /// # Panics
    ///
    /// `index` is past the last wall, or the row is missing.
    pub fn remove_wall(&mut self, index: usize) -> Wall {
        let handle = self.wall_order[index];
        crate::hierarchy::detach_orphans(self, handle);
        remove_at::<Wall>(&mut self.objects, &mut self.wall_order, index)
    }

    /// # Panics
    ///
    /// `index` is past the last solid, or the row is missing.
    pub fn remove_solid(&mut self, index: usize) -> Solid {
        let handle = self.solid_order[index];
        crate::hierarchy::detach_orphans(self, handle);
        remove_at::<Solid>(&mut self.objects, &mut self.solid_order, index)
    }

    /// # Panics
    ///
    /// `index` is past the last light, or the row is missing.
    pub fn remove_light(&mut self, index: usize) -> Light {
        let handle = self.light_order[index];
        self.spotlights.remove(&handle);
        crate::hierarchy::detach_orphans(self, handle);
        remove_at::<Light>(&mut self.objects, &mut self.light_order, index)
    }
}

fn remove_at<T: genos_ecs::Component>(
    objects: &mut World,
    order: &mut Vec<SceneHandle>,
    index: usize,
) -> T {
    let handle = order[index];
    let value = objects.get::<T>(handle).cloned();
    let _ = objects.despawn(handle);
    order.remove(index);
    match value {
        Some(value) => value,
        None => panic!("draw list row is not live"),
    }
}

fn same_floor(row: &Floor, field: &Floor) -> bool {
    row.position.x.to_bits() == field.position.x.to_bits()
        && row.position.y.to_bits() == field.position.y.to_bits()
        && row.position.z.to_bits() == field.position.z.to_bits()
        && row.half_x.to_bits() == field.half_x.to_bits()
        && row.half_z.to_bits() == field.half_z.to_bits()
        && row.color[0].to_bits() == field.color[0].to_bits()
        && row.color[1].to_bits() == field.color[1].to_bits()
        && row.color[2].to_bits() == field.color[2].to_bits()
}

impl PartialEq for Scene {
    fn eq(&self, other: &Self) -> bool {
        self.floor == other.floor
            && self.ceiling == other.ceiling
            && self.sky == other.sky
            && self.lighting == other.lighting
            && self.sun_clock == other.sun_clock
            && self.debug == other.debug
            && self.fps_counter == other.fps_counter
            && self.scope == other.scope
            && self.menu == other.menu
            && self.event_loop == other.event_loop
            && self.reflections == other.reflections
            && self.water == other.water
            && self.hdr == other.hdr
            && self.fog == other.fog
            && self.particles == other.particles
            && self.geometry == other.geometry
            && self.jobs == other.jobs
            && self.net == other.net
            && (Arc::ptr_eq(&self.objects.revision, &other.objects.revision)
                || self.same_rows(other))
    }
}

impl Scene {
    /// Whether two snapshots still share the same object rows, allowing
    /// light directions to change. Independent snapshots conservatively
    /// return false. The editor can retain its hierarchy and active drag.
    #[must_use]
    pub fn shares_rows_except_light_directions(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.objects.non_light_revision, &other.objects.non_light_revision)
            && self.floor == other.floor
            && self.light_order == other.light_order
            && self.lights().zip(other.lights()).all(|(a, b)| {
                a.position == b.position && a.color == b.color
            })
    }

    fn same_rows(&self, other: &Self) -> bool {
        self.walls().eq(other.walls())
            && self.solids().eq(other.solids())
            && self.lights().eq(other.lights())
            && same_transforms(self, other)
            && self.models().eq(other.models())
    }
}

fn same_transforms(left: &Scene, right: &Scene) -> bool {
    let mut handles = vec![left.floor_handle()];
    handles.extend(left.wall_order.iter().copied());
    handles.extend(left.solid_order.iter().copied());
    handles.extend(left.light_order.iter().copied());
    handles.extend(left.model_order.iter().copied());
    handles.iter().all(|handle| {
        left.local_transform(*handle) == right.local_transform(*handle)
            && left.objects.get::<LocalTransform>(*handle).is_some()
                == right.objects.get::<LocalTransform>(*handle).is_some()
    })
}

#[allow(clippy::missing_fields_in_debug)]
impl std::fmt::Debug for Scene {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Scene")
            .field("floor", &self.floor)
            .field("walls", &self.walls_cloned())
            .field("solids", &self.solids_cloned())
            .field("lights", &self.lights_cloned())
            .field("ceiling", &self.ceiling)
            .field("sky", &self.sky)
            .field("lighting", &self.lighting)
            .field("debug", &self.debug)
            .field("fps_counter", &self.fps_counter)
            .field("scope", &self.scope)
            .field("menu", &self.menu)
            .field("event_loop", &self.event_loop)
            .field("reflections", &self.reflections)
            .field("water", &self.water)
            .field("water_seconds", &self.water_seconds)
            .field("hdr", &self.hdr)
            .field("fog", &self.fog)
            .field("particles", &self.particles)
            .field("geometry", &self.geometry)
            .field("jobs", &self.jobs)
            .field("net", &self.net)
            .finish()
    }
}
