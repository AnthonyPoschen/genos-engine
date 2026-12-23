//! Prepare a first pose without the live world. Atlas placement and the
//! destination's object and palette indices remain on the render thread.
use super::{AnimatedInstance, AnimatedMesh, BoneDualQuat, DrawKind, World};
use genos_render::{CorrectiveTable, Object, PreparedSurfaces};
use std::sync::Arc;

/// A first pose and its local draw resources, ready to move into a world.
pub struct PreparedAnimatedMesh {
    actor: AnimatedInstance,
    draws: Vec<Object>,
    palette: Vec<BoneDualQuat>,
    correctives: Option<Arc<CorrectiveTable>>,
    surfaces: PreparedSurfaces,
}

impl AnimatedMesh {
    /// Triangulate, resolve materials and build the skin palette on the calling thread.
    /// Call this from an asset loader before returning to the render loop.
    ///
    /// # Errors
    /// Reports invalid meshes, skin data or animation graphs.
    pub fn prepare_gpu(self) -> Result<PreparedAnimatedMesh, String> {
        let mut stage = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
            position: genos_math::Vec3::ZERO,
            half_x: 1.,
            half_z: 1.,
            color: [0.; 3],
        }));
        let actor = self.attach_gpu(&mut stage)?;
        Ok(PreparedAnimatedMesh {
            surfaces: PreparedSurfaces::from_world(&stage),
            draws: stage.objects.split_off(actor.objects.start),
            palette: stage.skins.remove(actor.palette),
            correctives: stage.correctives.remove(&actor.palette),
            actor,
        })
    }
}

impl PreparedAnimatedMesh {
    /// Instantiate the same staged layer in another preview world.
    /// The new instance has independent pose state and owns its own draw slots.
    ///
    /// # Errors
    /// The destination atlas cannot accept the prepared textures.
    pub fn instantiate(&self, world: &mut World) -> Result<AnimatedInstance, String> {
        let actor = AnimatedInstance {
            motion: self.actor.motion.clone(),
            objects: 0..0,
            palette: 0,
            bounds: self.actor.bounds.clone(),
            lods: self.actor.lods.clone(),
            pending: self.actor.pending.clone(),
            surfaces: world.mark_surfaces(),
            surface_start: 0,
            surface_end: 0,
        };
        Self {
            actor,
            draws: self.draws.clone(),
            palette: self.palette.clone(),
            correctives: self.correctives.clone(),
            surfaces: self.surfaces.clone(),
        }.attach_gpu(world)
    }

    /// Install this prepared layer, keeping any matching resident texture tiles.
    ///
    /// # Errors
    /// The world's atlas cannot accept the prepared textures.
    pub fn attach_gpu(mut self, world: &mut World) -> Result<AnimatedInstance, String> {
        let actor = &mut self.actor;
        actor.surfaces = world.mark_surfaces();
        actor.surface_start = world.surfaces.len();
        self.surfaces.append(world)?;
        actor.surface_end = world.surfaces.len();
        actor.palette = world.skins.len();
        world.skins.push(self.palette);
        let start = world.objects.len();
        actor.objects = start..start + self.draws.len();
        world.objects.append(&mut self.draws);
        Ok(Self::bind(self.actor, world, self.correctives))
    }

    fn bind(
        actor: AnimatedInstance,
        world: &mut World,
        table: Option<Arc<CorrectiveTable>>,
    ) -> AnimatedInstance {
        for draw in &mut world.objects[actor.objects.clone()] {
            if let DrawKind::SkinnedMesh { skin, surface, .. } = &mut draw.kind {
                *skin = actor.palette;
                if let Some(index) = surface {
                    *index += actor.surface_start;
                }
            }
        }
        if let Some(table) = table {
            world.correctives.insert(actor.palette, table);
        }
        actor
    }

    fn reuse(mut self, old: AnimatedInstance, world: &mut World) -> AnimatedInstance {
        world.clear_texture_group(old.objects.clone());
        let actor = &mut self.actor;
        actor.objects = old.objects;
        actor.palette = old.palette;
        actor.surfaces = old.surfaces;
        actor.surface_start = old.surface_start;
        actor.surface_end = old.surface_end;
        world.skins[actor.palette] = self.palette;
        world.correctives.remove(&actor.palette);
        for (target, draw) in world.objects[actor.objects.clone()]
            .iter_mut()
            .zip(self.draws)
        {
            *target = draw;
        }
        Self::bind(self.actor, world, self.correctives)
    }

    /// Replace an actor's layers in attachment order. Retain identical material
    /// slots at the base of the stack and release the other layers in reverse.
    /// The caller must remove later attachments and duplicates first.
    ///
    /// # Errors
    /// Invalid texture data or an incompatible destination atlas.
    pub fn replace_gpu(
        layers: Vec<Self>,
        mut previous: Vec<AnimatedInstance>,
        world: &mut World,
    ) -> Result<Vec<AnimatedInstance>, String> {
        let keep = layers.iter().zip(&previous).take_while(|(new, old)| {
            new.draws.len() == old.objects.len()
                && old.palette < world.skins.len()
                && world.objects.get(old.objects.clone()).is_some_and(|draws| {
                    draws.iter().all(|o| matches!(o.kind, DrawKind::SkinnedMesh { skin, .. } if skin == old.palette))
                })
                && new.surfaces.matches(world, old.surface_start..old.surface_end)
        }).count();
        for layer in previous.drain(keep..).rev() {
            layer.remove(world);
        }
        let mut previous = previous.into_iter();
        let mut installed = Vec::with_capacity(layers.len());
        for layer in layers {
            if let Some(old) = previous.next() {
                installed.push(layer.reuse(old, world));
                continue;
            }
            match layer.attach_gpu(world) {
                Ok(actor) => installed.push(actor),
                Err(error) => {
                    for layer in installed.into_iter().rev() {
                        layer.remove(world);
                    }
                    return Err(error);
                }
            }
        }
        Ok(installed)
    }
}
