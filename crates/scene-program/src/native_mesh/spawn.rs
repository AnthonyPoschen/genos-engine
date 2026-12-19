//! World-local native mesh residency. Build the scene on a loading worker.
//! Spawning from a prepared entry does no file access, validation or atlas work.
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use genos_render::{BoneDualQuat, Bounds, DrawKind, Object, World};
use genos_scene::{Model, PreviewMaterial, SceneHandle, ViewChannel};

use super::{append, set_keys, MeshDraw, Transform};

struct Prefab {
    parts: Vec<Object>,
    palette: Option<Vec<BoneDualQuat>>,
    model: Model,
    low: [f32; 3],
    high: [f32; 3],
}

/// The model row, draws and optional independent skin palette of a spawned mesh.
pub struct Instance {
    pub handle: SceneHandle,
    pub objects: Range<usize>,
    pub skin: Option<usize>,
}

/// A game world and the native meshes prepared for it. Material indices belong
/// to this world. Dropping it releases the prefabs. A fresh world reads new files.
pub struct NativeScene {
    world: World,
    meshes: BTreeMap<PathBuf, Prefab>,
}

impl NativeScene {
    #[must_use]
    pub fn new(world: World) -> Self {
        Self {
            world,
            meshes: BTreeMap::new(),
        }
    }

    #[must_use]
    pub fn world(&self) -> &World {
        &self.world
    }

    /// Update an instance's palette without rebuilding its geometry.
    pub fn palette_mut(&mut self, instance: &Instance) -> Option<&mut [BoneDualQuat]> {
        self.world.skins.get_mut(instance.skin?).map(Vec::as_mut_slice)
    }

    /// Hand the populated world to the renderer when no further spawns are needed.
    #[must_use]
    pub fn into_world(self) -> World {
        self.world
    }

    /// Load a native file once during scene preparation, before a gameplay tick.
    /// The path is the resident key and the default outfit is resolved once.
    ///
    /// # Errors
    /// The file cannot be read, is invalid or has no drawable geometry.
    pub fn preload(&mut self, path: &Path) -> Result<(), String> {
        if self.meshes.contains_key(path) {
            return Ok(());
        }
        let name = path.file_stem().and_then(|s| s.to_str()).ok_or("mesh needs a file name")?;
        let full = genos_scene_lib::repo_root().join(path);
        let mesh = genos_meshkernel::Mesh::load_file(&full)?;
        let snapshot = crate::mesh_snapshot::native_snapshot(&mesh, name, 0, Some(&full), false);
        let (shown, rest) = snapshot.outfit(&BTreeMap::new(), &std::collections::BTreeSet::new(), None);
        let draw = MeshDraw {
            snapshot: &shown,
            rest_positions: &rest,
            material: PreviewMaterial::default(),
            channel: ViewChannel::Lit,
        };
        let start = self.world.objects.len();
        let skin = self.world.skins.len();
        let surfaces = append(&mut self.world, &draw, &set_keys(&shown));
        if surfaces.is_empty() {
            return Err(format!("{} has no triangles to draw", path.display()));
        }
        let parts = self.world.objects.split_off(start);
        let palette = (self.world.skins.len() > skin).then(|| self.world.skins.pop()).flatten();
        let mut low = [f32::MAX; 3];
        let mut high = [f32::MIN; 3];
        let mut vertices = 0;
        for part in &parts {
            let (min, max) = extents(part.bounds);
            for axis in 0..3 {
                low[axis] = low[axis].min(min[axis]);
                high[axis] = high[axis].max(max[axis]);
            }
            let count = match &part.kind {
                DrawKind::Mesh { vertices, .. } => vertices.len(),
                DrawKind::SkinnedMesh { vertices, .. } => vertices.len(),
                _ => 0,
            };
            vertices += u64::try_from(count).unwrap_or_default();
        }
        let model = Model {
            name: name.to_owned(),
            asset: mesh.links.key.as_ref().map(|k| k.as_str().to_owned()).unwrap_or_default(),
            source: path.to_string_lossy().into_owned(),
            translation: Transform::IDENTITY.translation,
            rotation: Transform::IDENTITY.rotation,
            scale: Transform::IDENTITY.scale,
            vertices,
            submeshes: u64::try_from(parts.len()).unwrap_or_default(),
            triangles: vertices / 3,
            materials: Vec::new(),
            clips: shown
                .clips
                .iter()
                .map(|c| genos_scene::ModelClip {
                    name: c.name.clone(),
                    duration: c.duration,
                    skin: palette.as_ref().map(|_| 0),
                })
                .collect(),
            joints: shown
                .bones
                .iter()
                .map(|b| genos_scene::ModelJoint {
                    name: b.name.clone(),
                    parent: b.parent,
                })
                .collect(),
            skeleton: mesh.links.skeleton.as_ref().map(|s| s.path.clone()).unwrap_or_default(),
            center: [0.0; 3],
            half: [0.0; 3],
        };
        self.meshes.insert(
            path.to_owned(),
            Prefab {
                parts,
                palette,
                model,
                low,
                high,
            },
        );
        Ok(())
    }

    /// Instantiate an already prepared mesh. The renderer owns per-object vertex
    /// vectors, so each draw copies those arrays but reuses resident materials.
    ///
    /// # Errors
    /// No preload for this path, an invalid transform, or no scene capacity.
    pub fn spawn(&mut self, path: &Path, transform: Transform) -> Result<Instance, String> {
        let asset = self.meshes.get(path).ok_or_else(|| format!("{} is not resident", path.display()))?;
        let pose = transform.pose();
        if !pose.iter().all(|x| x.is_finite()) {
            return Err("non-finite mesh transform".into());
        }
        let bounds = crate::placed::world_bounds(&pose, asset.low, asset.high);
        let model = Model {
            translation: transform.translation,
            rotation: transform.rotation,
            scale: transform.scale,
            center: bounds.center,
            half: bounds.half,
            ..asset.model.clone()
        };
        let handle = self
            .world
            .scene
            .spawn_model(model)
            .map_err(|e| format!("cannot spawn {}: {e:?}", path.display()))?;
        let skin = asset.palette.as_ref().map(|palette| {
            let index = self.world.skins.len();
            self.world.skins.push(palette.clone());
            index
        });
        let start = self.world.objects.len();
        for mut part in asset.parts.iter().cloned() {
            let (min, max) = extents(part.bounds);
            part.bounds = crate::placed::world_bounds(&pose, min, max);
            match &mut part.kind {
                DrawKind::Mesh { pose: p, .. } => *p = pose,
                DrawKind::SkinnedMesh { pose: p, skin: i, .. } => {
                    *p = pose;
                    if let Some(index) = skin {
                        *i = index;
                    }
                }
                _ => {}
            }
            self.world.objects.push(part);
        }
        Ok(Instance {
            handle,
            objects: start..self.world.objects.len(),
            skin,
        })
    }
}

pub(super) fn extents(b: Bounds) -> ([f32; 3], [f32; 3]) {
    (
        std::array::from_fn(|i| b.center[i] - b.half[i]),
        std::array::from_fn(|i| b.center[i] + b.half[i]),
    )
}
