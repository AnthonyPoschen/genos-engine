//! A rigid native `.gmesh` prop attached to an existing [`World`] and updated by transform.
use std::{collections::{BTreeMap, BTreeSet}, ops::Range, path::Path};

use genos_meshkernel::Mesh;
use genos_render::{Bounds, DrawKind, SurfaceMark, World};
use genos_scene::{MeshSnapshot, PreviewMaterial, ViewChannel};

use super::{append, set_keys, MeshDraw, Transform};
use crate::mesh_snapshot::native_snapshot;

/// Loaded rigid `.gmesh` geometry and material snapshot, ready to attach into a [`World`].
pub struct StaticMesh {
    shown: MeshSnapshot,
    positions: Vec<[f32; 3]>,
}

/// Geometry and texture tiles independent of the destination world.
pub struct PreparedStaticMesh {
    objects: Vec<genos_render::Object>,
    surfaces: genos_render::PreparedSurfaces,
    palette: Option<Vec<genos_render::BoneDualQuat>>,
}

impl PreparedStaticMesh {
    /// Reserve the maps before the first draw. Instances never repack them.
    ///
    /// # Errors
    /// Returns an error if the color or normal tiles are invalid or
    /// incompatible with the world's atlases.
    pub fn reserve(mut self, world: &mut World) -> Result<ResidentStaticMesh, String> {
        let base = world.surfaces.len();
        self.surfaces.append(world)?;
        let palette = world.skins.len();
        for object in &mut self.objects {
            let surface = match &mut object.kind {
                DrawKind::Mesh { surface, .. } => surface,
                DrawKind::SkinnedMesh { surface, skin, .. } => {
                    *skin = palette;
                    surface
                }
                _ => continue,
            };
            if let Some(index) = surface {
                *index += base;
            }
        }
        let skin = self.palette.map(|bones| {
            world.skins.push(bones);
            palette
        });
        Ok(ResidentStaticMesh {
            objects: self.objects,
            surface_end: world.surfaces.len(),
            skin,
        })
    }
}

/// World-local template. Its textures and bind palette outlive individual draws.
/// Keep the template only as long as its world and the reserved surfaces.
pub struct ResidentStaticMesh {
    objects: Vec<genos_render::Object>,
    surface_end: usize,
    skin: Option<usize>,
}

impl ResidentStaticMesh {
    /// Instantiate in the world passed to [`PreparedStaticMesh::reserve`]. Instances
    /// share materials but own their vertices, transform and visibility.
    ///
    /// # Errors
    /// Returns an error if the world lacks the reserved surface slots or skin.
    pub fn attach(&self, world: &mut World) -> Result<StaticInstance, String> {
        if world.surfaces.len() < self.surface_end || self.skin.is_some_and(|i| i >= world.skins.len()) {
            return Err("resident mesh resources have been removed".into());
        }
        let start = world.objects.len();
        world.objects.extend_from_slice(&self.objects);
        Ok(StaticInstance {
            objects: start..world.objects.len(),
            bounds: self.objects.iter().map(|o| o.bounds).collect(),
            surfaces: world.mark_surfaces(),
            surface_end: world.surfaces.len(),
            skin: None,
        })
    }
}

/// A rigid `.gmesh` instance attached to a [`World`].
pub struct StaticInstance {
    objects: Range<usize>,
    bounds: Vec<Bounds>,
    surfaces: SurfaceMark,
    surface_end: usize,
    skin: Option<usize>,
}

impl StaticMesh {
    /// Load a rigid `.gmesh` asset with its default material maps.
    ///
    /// # Errors
    /// Returns a diagnostic if the file cannot be read or has no geometry.
    pub fn load(path: &Path) -> Result<Self, String> {
        let full = path
            .canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let name = full
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("mesh needs a file name")?;
        let mesh = Mesh::load_file(&full)?;
        let snapshot = native_snapshot(&mesh, name, 0, Some(&full), false);
        let (shown, positions) = snapshot.outfit(&BTreeMap::new(), &BTreeSet::new(), None);
        if positions.is_empty() {
            return Err(format!("{} has no vertices", path.display()));
        }
        Ok(Self { shown, positions })
    }

    #[must_use]
    pub fn snapshot(&self) -> &MeshSnapshot {
        &self.shown
    }

    #[must_use]
    pub fn rest_positions(&self) -> &[[f32; 3]] {
        &self.positions
    }

    /// Resolve maps and triangulate on the asset loader thread.
    ///
    /// # Errors
    /// Returns an error if the mesh produces no drawable triangles.
    pub fn prepare(&self) -> Result<PreparedStaticMesh, String> {
        let mut stage = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
            position: genos_math::Vec3::ZERO,
            half_x: 1.,
            half_z: 1.,
            color: [0.; 3],
        }));
        self.attach(&mut stage)?;
        Ok(PreparedStaticMesh {
            surfaces: genos_render::PreparedSurfaces::from_world(&stage),
            objects: stage.objects,
            palette: stage.skins.pop(),
        })
    }

    /// Append this rigid mesh into `world` as initially hidden draw objects.
    ///
    /// # Errors
    /// Returns an error if the mesh produced no drawable geometry.
    pub fn attach(&self, world: &mut World) -> Result<StaticInstance, String> {
        let draw = MeshDraw {
            snapshot: &self.shown,
            rest_positions: &self.positions,
            material: PreviewMaterial::default(),
            channel: ViewChannel::Lit,
        };
        let start = world.objects.len();
        let surfaces = world.mark_surfaces();
        let skin = world.skins.len();
        let added = append(world, &draw, &set_keys(&self.shown));
        if added.is_empty() {
            return Err("static mesh produced no triangles".into());
        }
        let end = world.objects.len();
        let bounds = world.objects[start..end].iter().map(|o| o.bounds).collect();
        for obj in &mut world.objects[start..end] {
            obj.hidden = true;
        }
        Ok(StaticInstance {
            objects: start..end,
            bounds,
            surfaces,
            surface_end: world.surfaces.len(),
            skin: (world.skins.len() > skin).then_some(skin),
        })
    }
}

impl StaticInstance {
    /// Update world-space transform and visibility for every submesh draw.
    pub fn set_transform(&self, world: &mut World, transform: Transform, visible: bool) {
        let Some(parts) = world.objects.get_mut(self.objects.clone()) else {
            return;
        };
        let matrix = transform.pose();
        for (obj, base) in parts.iter_mut().zip(self.bounds.iter()) {
            obj.hidden = !visible;
            if let DrawKind::Mesh { pose, .. } | DrawKind::SkinnedMesh { pose, .. } = &mut obj.kind {
                *pose = matrix;
            }
            let (low, high) = super::spawn::extents(*base);
            obj.bounds = crate::placed::world_bounds(&matrix, low, high);
        }
    }

    /// Release this instance's append-only world resources.
    pub fn remove(self, world: &mut World) {
        let Some(parts) = world.objects.get_mut(self.objects.clone()) else {
            return;
        };
        for part in parts {
            part.hidden = true;
        }
        world.clear_texture_group(self.objects.clone());
        if world.objects.len() != self.objects.end {
            return;
        }
        world.objects.truncate(self.objects.start);
        if self.skin.is_some_and(|i| i + 1 == world.skins.len()) {
            world.skins.pop();
        }
        if world.surfaces.len() == self.surface_end {
            world.restore_surfaces(self.surfaces);
        }
    }
}
