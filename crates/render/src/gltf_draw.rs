#![expect(
    clippy::as_conversions,
    reason = "TODO(lint-2026-10-14): pre-existing cast. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_lossless,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_precision_loss,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_sign_loss,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::chunks_exact_to_as_chunks,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::items_after_statements,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::manual_midpoint,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::many_single_char_names,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::missing_errors_doc,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::too_many_lines,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::type_complexity,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::unreadable_literal,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]

//! Place a glTF scene in the world as mesh draws.
//!
//! Each primitive of each instance becomes one `DrawKind::Mesh` with its world pose,
//! object-space normals, texture coordinates, and a shelf in the world's material
//! atlases. The instance colour is the base-colour factor. The colour atlas stores
//! sRGB of the linear base texture. The G-buffer stores that base and the
//! metallic factor; readers scale by `(1 − metallic)` for the Lambert term, so
//! metal is not applied twice. Roughness and metallic ride the material record
//! (and, when present, the metallic-roughness texture) for the direct specular
//! lobe. A mesh with no texture keeps [`surface_mean`], which is the diffuse
//! shade, so an untextured metal stays dark and does not grow a lobe. The
//! world-space cache multiplies the diffuse albedo. The path tracer's Lambert
//! weight is the shade's diffuse albedo.
//!
//! A mesh that `affects_light` stands in as its bounding box for the analytic
//! tracer (`World::light_scene`). `add_gltf_traced` also stores the baked SDF.

mod prepared;
pub use prepared::PreparedSurfaces;

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use genos_load::{shade_sets, shade_uv, AlphaMode, GltfScene, Image, PbrMaterial, Primitive};

use crate::world::{
    transform_pose, AtlasRow, AtlasRows, Bounds, DrawKind, MaterialAtlas, MeshOcclusion, Object, Surface, World,
    MAT_ALPHA_METAL, MAT_BASE, MAT_DETAIL_HEIGHT, MAT_FLAT_NORMAL, MAT_NORMAL_ROUGH, MAT_PBR,
};

/// Materials and objects being added to one world. Atlas keys are final
/// only after [`World::batch_surfaces`] returns, so the atlases stay private.
pub struct SurfaceBatch<'a> {
    pub objects: &'a mut Vec<Object>,
    pub surfaces: &'a mut Vec<Surface>,
    color: &'a mut MaterialAtlas,
    normal: &'a mut MaterialAtlas,
    color_rows: &'a mut AtlasRows,
    normal_rows: &'a mut AtlasRows,
    color_changed: bool,
    normal_changed: bool,
}

impl Drop for SurfaceBatch<'_> {
    fn drop(&mut self) {
        if self.color_changed {
            self.color_rows.finish(self.color);
        }
        if self.normal_changed {
            self.normal_rows.finish(self.normal);
        }
    }
}

type RgbaImage = (u32, u32, Vec<u8>);

fn accepts(atlas: &MaterialAtlas, (w, h, rgba): &RgbaImage) -> bool {
    let pixels = u64::from(*w) * u64::from(*h);
    atlas.block_format == 0 && pixels > 0
        && pixels.checked_mul(4).and_then(|n| usize::try_from(n).ok()) == Some(rgba.len())
}

impl SurfaceBatch<'_> {
    /// Batched form of [`World::add_color_surface`].
    pub fn add_color_surface(&mut self, width: u32, height: u32, rgba: Vec<u8>) -> Option<usize> {
        self.add_pbr_surface((width, height, rgba), None, 0.9, 0.0, MAT_BASE)
    }

    /// Batched form of [`World::add_pbr_surface`].
    pub fn add_pbr_surface(
        &mut self,
        color: RgbaImage,
        normal_rough: Option<RgbaImage>,
        roughness: f32,
        metallic: f32,
        material_flags: u32,
    ) -> Option<usize> {
        // Validate both images before reserving space in either atlas.
        if !accepts(self.color, &color) || normal_rough.as_ref().is_some_and(|n| !accepts(self.normal, n)) {
            return None;
        }
        let color = Shelf::append(
            self.color, self.color_rows, &mut self.color_changed, color,
            self.surfaces.iter().map(|s| s.packed_tiles().0),
        );
        let normal = normal_rough.map_or([0; 4], |image| {
            Shelf::append(
                self.normal, self.normal_rows, &mut self.normal_changed, image,
                self.surfaces.iter().map(|s| s.packed_tiles().1),
            )
        });
        self.surfaces.push(Surface {
            color,
            normal,
            cutoff: 0.0,
            two_sided: false,
            roughness,
            metallic,
            material_flags,
            ..Surface::default()
        });
        Some(self.surfaces.len() - 1)
    }
}

enum Import {
    Resident,
    ShareTiles,
    Stream,
}

impl World {
    /// Geometry with corner-indexed charts or ordered surfaces must keep its topology.
    #[must_use]
    pub fn can_stream_landscape(&self, index: usize) -> bool {
        if self.terrain_prototypes.get(index).is_some_and(|&i| i != usize::MAX) {
            return false;
        }
        let kind = &self.objects[index].kind;
        let DrawKind::Mesh { surface, .. } = kind else { return false };
        self.mesh_occlusion(kind).is_none() && surface.is_none_or(|id| {
            !self.plants.contains_key(&id) && !self.surfaces[id].mirror && self.surfaces[id].glass.is_none()
        })
    }

    /// Append a set of materials, hashing each changed atlas once at the
    /// end. The rectangles and indices match individual additions. Returns
    /// the closure's result. Completed additions remain on early return.
    pub fn batch_surfaces<T>(&mut self, build: impl FnOnce(&mut SurfaceBatch<'_>) -> T) -> T {
        build(&mut SurfaceBatch {
            objects: &mut self.objects,
            surfaces: &mut self.surfaces,
            color_rows: &mut self.color_rows,
            normal_rows: &mut self.normal_rows,
            color_changed: false,
            normal_changed: false,
            color: &mut self.color_atlas,
            normal: &mut self.normal_atlas,
        })
    }

    /// Put an RGBA8 image (`width * height * 4` bytes, top row first) in the
    /// colour atlas and add a base-colour surface that samples it through a
    /// mesh's texture coordinates. Returns the surface index for
    /// [`DrawKind::Mesh`]'s `surface`, or `None` when the image is empty or
    /// the atlas holds block-compressed pages, which the shelf cannot extend.
    pub fn add_color_surface(&mut self, width: u32, height: u32, rgba: Vec<u8>) -> Option<usize> {
        self.batch_surfaces(|batch| batch.add_color_surface(width, height, rgba))
    }

    /// Put an RGBA8 colour image (`width * height * 4` bytes, top row first) in
    /// `color_atlas` and an optional RGBA8 normal/roughness image in
    /// `normal_atlas`, returning the new [`Surface`] index.
    pub fn add_pbr_surface(
        &mut self,
        color: (u32, u32, Vec<u8>),
        normal_rough: Option<(u32, u32, Vec<u8>)>,
        roughness: f32,
        metallic: f32,
        material_flags: u32,
    ) -> Option<usize> {
        self.batch_surfaces(|batch| batch.add_pbr_surface(color, normal_rough, roughness, metallic, material_flags))
    }

    /// Add every mesh instance of `scene`, placed by `place` (column-major, applied
    /// after the glTF node transforms). Returns the new objects' indices.
    pub fn add_gltf(
        &mut self,
        scene: &GltfScene,
        place: &[f32; 16],
        affects_light: bool,
    ) -> Vec<usize> {
        self.add_gltf_parts(scene, place, affects_light, None)
            .into_iter()
            .map(|part| part.object)
            .collect()
    }

    /// Return (source instance, draw object) for each imported primitive.
    /// Animated nodes keep independent poses and reuse identical resident texture tiles.
    pub fn add_gltf_instances(
        &mut self,
        scene: &GltfScene,
        place: &[f32; 16],
        affects_light: bool,
    ) -> impl Iterator<Item = (usize, usize)> {
        self.import_parts(scene, place, affects_light, None, Some(80.0), Import::ShareTiles)
            .into_iter()
            .map(|part| (part.instance, part.object))
    }

    /// Add the scene as [`World::add_gltf`] does, and give every mesh instance its
    /// baked SDF (`World::fields`) for the GI software tracer. The draws do not
    /// stand in as boxes for the old tracer. Returns the new objects' indices.
    pub fn add_gltf_traced(
        &mut self,
        scene: &GltfScene,
        place: &[f32; 16],
        settings: &genos_bake::BakeSettings,
    ) -> Result<Vec<usize>, genos_bake::BakeError> {
        let parts = self.add_gltf_parts(scene, place, false, None);
        let mut sdfs: Vec<Option<std::sync::Arc<genos_bake::MeshSdf>>> =
            vec![None; scene.meshes.len()];
        let mut instance_at = usize::MAX;
        for (k, part) in parts.iter().enumerate() {
            if part.instance == instance_at {
                continue;
            }
            instance_at = part.instance;
            let mesh = scene.instances[part.instance].mesh;
            if sdfs[mesh].is_none() {
                let baked = genos_bake::load_or_bake(
                    &genos_bake::BakeMesh::from_gltf(scene, mesh),
                    settings,
                )?;
                sdfs[mesh] = Some(std::sync::Arc::new(baked.sdf));
            }
            let mine: Vec<&GltfPart> = parts[k..]
                .iter()
                .take_while(|p| p.instance == part.instance)
                .collect();
            let weight: f32 = mine
                .iter()
                .map(|p| p.triangles as f32)
                .sum::<f32>()
                .max(1.0);
            let albedo = std::array::from_fn(|c| {
                mine.iter()
                    .map(|p| p.color[c] * p.triangles as f32)
                    .sum::<f32>()
                    / weight
            });
            let emission = std::array::from_fn(|c| {
                mine.iter()
                    .map(|p| p.emission[c] * p.triangles as f32)
                    .sum::<f32>()
                    / weight
            });
            if let Some(sdf) = &sdfs[mesh] {
                self.fields.push(crate::mesh_field::FieldInstance {
                    sdf: sdf.clone(),
                    pose: part.pose,
                    albedo,
                    emission,
                    object: Some(part.object),
                });
            }
        }
        Ok(parts.into_iter().map(|p| p.object).collect())
    }

    /// [`World::add_gltf_traced`] for a static level: every mesh instance is
    /// drawn as usual, and the tracer gets one merged field in the scene's
    /// space ([`genos_bake::load_or_bake_level`]) in place of one field per
    /// mesh. A ray then marches one field, at the level voxel, and a hit takes
    /// the albedo of its brick. The field follows the first part's object.
    pub fn add_gltf_level(
        &mut self,
        scene: &GltfScene,
        place: &[f32; 16],
        settings: &genos_bake::BakeSettings,
    ) -> Result<Vec<usize>, genos_bake::BakeError> {
        let parts = self.add_gltf_parts(scene, place, false, None);
        let baked = genos_bake::load_or_bake_level(
            &genos_bake::BakeMesh::from_gltf_scene(scene),
            settings,
        )?;
        let weight: f32 = parts.iter().map(|p| p.triangles as f32).sum::<f32>().max(1.0);
        let mean = |pick: fn(&GltfPart) -> [f32; 3]| -> [f32; 3] {
            std::array::from_fn(|c| {
                parts.iter().map(|p| pick(p)[c] * p.triangles as f32).sum::<f32>() / weight
            })
        };
        if !baked.sdf.bricks.is_empty() {
            self.fields.push(crate::mesh_field::FieldInstance {
                sdf: std::sync::Arc::new(baked.sdf),
                pose: *place,
                albedo: mean(|p| p.color),
                emission: mean(|p| p.emission),
                object: parts.first().map(|p| p.object),
            });
        }
        Ok(parts.into_iter().map(|p| p.object).collect())
    }

    pub(crate) fn add_gltf_cooked(
        &mut self,
        scene: &GltfScene,
        images: &[genos_load::CookedImage],
        place: &[f32; 16],
        affects_light: bool,
    ) -> Vec<usize> {
        self.add_gltf_parts(scene, place, affects_light, Some(images))
            .into_iter()
            .map(|p| p.object)
            .collect()
    }

    /// Place scenery already authored in world metres. The room importer's
    /// 80 m unit check does not apply to a landscape spanning several cells.
    pub fn add_landscape(&mut self, scene: &GltfScene) {
        let _ = self.add_landscape_instances(scene);
    }

    /// Place scenery as [`World::add_landscape`] does and return
    /// (source instance, draw object) for each landscape chunk.
    pub fn add_landscape_instances(
        &mut self,
        scene: &GltfScene,
    ) -> impl Iterator<Item = (usize, usize)> {
        self.landscape_parts(scene, false)
    }

    /// Render-only meshes in landscape coordinates can span many cells.
    /// The full landscape already owns the casters and collision.
    pub(crate) fn terrain_level_draws(&mut self, scene: &GltfScene) -> Vec<(usize, usize)> {
        self.import_parts(scene, &crate::world::identity_pose(), false, None, None, Import::ShareTiles)
            .into_iter()
            .map(|part| (part.instance, part.object))
            .collect()
    }

    /// Keep large draws independently replaceable when the terrain streams detail.
    pub fn landscape_parts(
        &mut self, scene: &GltfScene, stream: bool,
    ) -> impl Iterator<Item = (usize, usize)> {
        self.place_landscape(scene, stream, false)
    }

    /// Import terrain scenery whose placements may move or hide but keep
    /// the same geometry and material. Streamable objects stay independent.
    pub fn terrain_parts(
        &mut self, scene: &GltfScene, stream: bool,
    ) -> impl Iterator<Item = (usize, usize)> {
        self.place_landscape(scene, stream, true)
    }

    fn place_landscape(
        &mut self, scene: &GltfScene, stream: bool, batch: bool,
    ) -> impl Iterator<Item = (usize, usize)> {
        let mode = if stream { Import::Stream } else { Import::Resident };
        let first_surface = self.surfaces.len();
        let parts = self.import_parts(scene, &crate::world::identity_pose(), false, None, None, mode);
        if batch {
            self.dormant = None;
            self.scenery.take();
            self.scenery_revision = std::sync::Arc::default();
            self.fixed_scenery.resize(self.objects.len(), None);
            self.terrain_prototypes.resize(self.objects.len(), usize::MAX);
            for part in &parts {
                let Some(source) = part.source else { continue };
                let prototype = parts[source].object;
                let object = &self.objects[prototype];
                let DrawKind::Mesh { surface, .. } = object.kind else { continue };
                if !crate::nanite_world::object_is_nanite_eligible(self, object)
                    || surface.is_some_and(|slot| self.surfaces[slot].mirror)
                {
                    continue;
                }
                self.terrain_prototypes[prototype] = prototype;
                self.terrain_prototypes[part.object] = prototype;
            }
        }
        // Only use a collision sibling when it supplies opaque geometry
        // in the same placement. Unpaired meshes remain full casters.
        let first = self.landscape.len();
        let mut names = Vec::new();
        let mut casters = Vec::with_capacity(parts.len());
        casters.resize_with(parts.len(), || None);
        let triangles = parts.iter().filter(|part| part.source.is_none()).map(|part| part.triangles).sum::<usize>();
        let workers = std::thread::available_parallelism()
            .map_or(1, std::num::NonZero::get)
            .min(8)
            .min(triangles.div_ceil(32_768))
            .max(1);
        let batch = parts.len().div_ceil(workers).max(1);
        let world = &*self;
        let tile = |s: Surface| (s.color, s.material_flags & MAT_ALPHA_METAL, s.metallic.to_bits());
        let means: HashMap<_, _> = self.surfaces[first_surface..].iter()
            .map(|&s| (tile(s), std::sync::OnceLock::new())).collect();
        let texture_mean = |s| *means[&tile(s)].get_or_init(|| world.color_atlas.diffuse_mean(s));
        // Build independent triangle trees in parallel. Commit in draw order
        // so the caster list still matches the source nodes and poses.
        std::thread::scope(|scope| {
            let build = |(inputs, outputs): (&[GltfPart], &mut [Option<crate::landscape::Caster>])| {
                for (part, output) in inputs.iter().zip(outputs) {
                    if part.source.is_none() {
                        *output = world.landscape_caster_with(part.object, texture_mean);
                    }
                }
            };
            let mut batches = parts.chunks(batch).zip(casters.chunks_mut(batch));
            let first_batch = batches.next();
            for group in batches {
                scope.spawn(move || build(group));
            }
            if let Some(group) = first_batch {
                build(group);
            }
        });
        for (index, part) in parts.iter().enumerate() {
            if let Some(mut caster) = casters[part.source.unwrap_or(index)].clone() {
                caster.object = part.object;
                self.landscape.push(caster);
                let node = &scene.instances[part.instance];
                names.push((node.node_name.as_deref(), node.transform.map(f32::to_bits)));
            }
        }
        let solids: std::collections::HashSet<_> = names.iter().filter_map(|(name, pose)| {
            Some(((*name)?.strip_suffix(".solid")?, *pose))
        }).collect();
        for (caster, (name, pose)) in self.landscape[first..].iter_mut().zip(&names) {
            caster.detail = name.is_some_and(|n| solids.contains(&(n, *pose)));
        }
        parts.into_iter()
            .map(|part| (part.instance, part.object))
    }

    fn add_gltf_parts(
        &mut self,
        scene: &GltfScene,
        place: &[f32; 16],
        affects_light: bool,
        cooked: Option<&[genos_load::CookedImage]>,
    ) -> Vec<GltfPart> {
        self.import_parts(scene, place, affects_light, cooked, Some(80.0), Import::Resident)
    }

    fn import_parts(
        &mut self,
        scene: &GltfScene,
        place: &[f32; 16],
        affects_light: bool,
        cooked: Option<&[genos_load::CookedImage]>,
        max_extent: Option<f32>,
        mode: Import,
    ) -> Vec<GltfPart> {
        let mut color_shelf = Shelf::from_atlas(&mut self.color_atlas);
        let mut normal_shelf = Shelf::from_atlas(&mut self.normal_atlas);
        if matches!(mode, Import::ShareTiles | Import::Stream) {
            color_shelf.tiles.extend(self.surfaces.iter().map(|s| s.color));
            normal_shelf.tiles.extend(self.surfaces.iter().map(|s| s.normal));
            normal_shelf.tiles.extend(self.occlusion.values().map(|map| map.rect.map(u32::from)));
            for shelf in [&mut color_shelf, &mut normal_shelf] {
                shelf.tiles.sort_unstable();
                shelf.tiles.dedup();
            }
        }
        let mut block_color = None;
        let mut block_normal = None;
        let mut ready = HashMap::new();
        let mut surfaces = HashMap::new();
        let mut occlusion_rects = HashMap::new();
        let mut added = Vec::<GltfPart>::new();
        let mut prototypes = HashMap::<(usize, usize, Option<u8>), usize>::new();
        let (mut scene_lo, mut scene_hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for (instance_index, instance) in scene.instances.iter().enumerate() {
            // Character support is a collision proxy, including in mesh previews.
            if instance.node_name.as_deref().is_some_and(|name| name.ends_with(".walk")) {
                continue;
            }
            let pose = mul(place, &instance.transform);
            let Some(mesh) = scene.meshes.get(instance.mesh) else {
                continue;
            };
            for (part, primitive) in mesh.primitives.iter().enumerate() {
                if primitive.indices.is_empty() { continue; }
                let material = primitive.material.and_then(|m| scene.materials.get(m));
                let node = instance.node_name.as_deref();
                let pavement = is_pavement(node, material)
                    .then(|| PbrMaterial::drain_percent(node.unwrap_or_default(), material));
                let reusable = max_extent.is_none() && instance.skin.is_none();
                if reusable {
                    if let Some(&source) = prototypes.get(&(instance.mesh, part, pavement)) {
                        let original = &added[source];
                        let mut object = self.objects[original.object].clone();
                        let DrawKind::Mesh { pose: model, vertices, .. } = &mut object.kind else {
                            unreachable!("glTF landscape primitive")
                        };
                        *model = pose;
                        object.bounds = mesh_bounds(vertices, &pose, &mut scene_lo, &mut scene_hi);
                        let index = self.objects.len();
                        self.objects.push(object);
                        if let Some(dag) = self.cooked_dag(original.object).cloned() {
                            self.attach_cooked_dag(index, dag);
                        }
                        added.push(GltfPart {
                            instance: instance_index, object: index, source: Some(source), pose,
                            ..*original
                        });
                        continue;
                    }
                }
                let surface = primitive.material.and_then(|index| {
                    let m = scene.materials.get(index)?;
                    let mut built = *ready.entry(index).or_insert_with(|| {
                        if let Some(images) = cooked {
                            crate::cooked_load::block_surface(
                                scene,
                                images,
                                index,
                                &mut block_color,
                                &mut block_normal,
                            )
                        } else {
                            build_surface(m, &scene.images, &mut color_shelf, &mut normal_shelf)
                        }
                    });
                    let name = m.name.as_deref().unwrap_or_default();
                    built.mirror = name == "mirror";
                    if matches!(m.alpha_mode, AlphaMode::Blend)
                        && (name == "glass" || name.ends_with("_glass") || name == "lens" || name.ends_with("_lens"))
                    {
                        built.glass = Some(crate::Glass::pane(m.base_color[3]));
                        built.cutoff = 0.0;
                    }
                    let slot = m.occlusion_texture.filter(|s| {
                        cooked.is_none() && s.scale > 0.0 && built.material_flags & WEIGHTED_MOMENTS == 0
                    });
                    let chart = slot.map(|_| (instance.mesh, part));
                    *surfaces.entry((index, chart, pavement)).or_insert_with(|| {
                        if let Some(drain) = pavement {
                            built.drain_percent = drain;
                            built.material_flags |= crate::world::MAT_PAVEMENT;
                        }
                        let at = self.surfaces.len();
                        let map = slot.and_then(|slot| {
                            mesh_occlusion(
                                primitive, slot, &scene.images, &mut normal_shelf, &mut occlusion_rects,
                            )
                        });
                        if pavement.is_some() || built.mirror || built.glass.is_some() || built.color[2] > 0
                            || built.normal[2] > 0
                            || built.cutoff > 0.0
                            || built.two_sided
                        {
                            self.surfaces.push(built);
                        } else if map.is_some() {
                            self.surfaces.push(Surface { roughness: 1.0, ..Surface::default() });
                        } else {
                            return None;
                        }
                        if let Some(map) = map {
                            self.occlusion.insert(at, map);
                        }
                        Some(at)
                    })
                });
                // Only landscape imports omit the extent limit. Keep ordered glass,
                // reflection planes and per-corner occlusion charts intact.
                let spatial = max_extent.is_none() && surface.is_none_or(|id| {
                    !self.occlusion.contains_key(&id) && !self.surfaces[id].mirror
                        && self.surfaces[id].glass.is_none()
                });
                let has_uv = primitive.texcoords.len() == primitive.positions.len();
                let textured = has_uv && surface.is_some_and(|s| self.surfaces[s].color[2] > 0);
                let base = material.map_or([1.0; 3], |m| {
                    [m.base_color[0], m.base_color[1], m.base_color[2]]
                });
                // The landscape import reduces each shared tile once after packing.
                let (mean, glow) = material.map_or((base, [0.0; 3]), |m| {
                    if max_extent.is_none()
                        && textured
                        && m.emissive.iter().all(|&c| c == 0.0)
                    {
                        (base, [0.0; 3])
                    } else {
                        surface_mean(m, &scene.images, primitive)
                    }
                });
                let draw_color = if textured { base } else { mean };
                let opaque_for_dag = instance.skin.is_none()
                    && surface.is_none_or(|id| {
                        !self.occlusion.contains_key(&id)
                            && !self.surfaces[id].mirror
                            && self.surfaces[id].glass.is_none()
                    });
                let uniform_color = primitive_uniform_color(primitive);
                let sidecar_dag = if opaque_for_dag && uniform_color.is_ok() {
                    genos_load::lookup_sidecar_dag(primitive)
                } else {
                    None
                };
                let (effective_color, fold_uniform) = match (sidecar_dag.is_some(), uniform_color) {
                    (true, Ok(Some(rgb))) => (
                        std::array::from_fn(|c| draw_color[c] * rgb[c]),
                        true,
                    ),
                    _ => (draw_color, false),
                };
                let split_spatial = spatial && (sidecar_dag.is_none() || matches!(mode, Import::Stream));
                let chunks = draw_indices(primitive, &pose, split_spatial);
                let attach_dag = sidecar_dag.filter(|_| chunks.len() == 1);
                for indices in chunks {
                    let (vertices, normals, texcoords) = expand(primitive, &indices);
                    if vertices.is_empty() { continue; }
                    // Spatial chunks depend on the node's world transform.
                    if reusable && matches!(indices, std::borrow::Cow::Borrowed(_)) {
                        prototypes.insert((instance.mesh, part, pavement), added.len());
                    }
                    let obj_index = self.objects.len();
                    added.push(GltfPart {
                        source: None,
                        instance: instance_index,
                        object: obj_index,
                        pose,
                        color: mean,
                        emission: glow,
                        triangles: vertices.len() / 3,
                    });
                    self.objects.push(Object {
                        hidden: false,
                        affects_light: affects_light && surface.is_none_or(|i| self.surfaces[i].glass.is_none()),
                        bounds: mesh_bounds(&vertices, &pose, &mut scene_lo, &mut scene_hi),
                        kind: DrawKind::Mesh {
                            vertices: vertices.into(),
                            normals: normals.into(),
                            texcoords: (if has_uv { texcoords } else { Vec::new() }).into(),
                            color: effective_color,
                            colors: (if fold_uniform {
                                Vec::new()
                            } else {
                                vertex_colors(primitive, &indices, draw_color)
                            }).into(),
                            pose,
                            emission: glow,
                            surface,
                        },
                    });
                    if let Some(dag) = &attach_dag {
                        self.attach_cooked_dag(obj_index, std::sync::Arc::clone(dag));
                    }
                }
            }
        }
        if let Some(limit) = max_extent.filter(|_| scene_lo[0].is_finite()) {
            let side = (0..3)
                .map(|a| scene_hi[a] - scene_lo[a])
                .fold(0.0_f32, f32::max);
            assert!(
                side <= limit,
                "glTF world extent {side} m exceeds {limit} m; the mesh is probably still in centimetres"
            );
        }
        if let Some(shelf) = block_color {
            self.color_atlas = shelf.finish();
        } else {
            color_shelf.commit(&mut self.color_atlas);
        }
        if let Some(shelf) = block_normal {
            self.normal_atlas = shelf.finish();
        } else {
            normal_shelf.commit(&mut self.normal_atlas);
        }
        added
    }
}

fn mesh_bounds(
    vertices: &[[f32; 3]], pose: &[f32; 16], scene_lo: &mut [f32; 3], scene_hi: &mut [f32; 3],
) -> Bounds {
    let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for v in vertices {
        let p = transform_pose(pose, *v);
        for a in 0..3 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
            scene_lo[a] = scene_lo[a].min(p[a]);
            scene_hi[a] = scene_hi[a].max(p[a]);
        }
    }
    Bounds {
        center: std::array::from_fn(|a| 0.5 * (lo[a] + hi[a])),
        half: std::array::from_fn(|a| (0.5 * (hi[a] - lo[a])).max(1.0e-3)),
    }
}

fn mesh_occlusion(
    primitive: &Primitive,
    slot: genos_load::TextureSlot,
    images: &[Image],
    normal: &mut Shelf,
    rects: &mut HashMap<usize, [u16; 4]>,
) -> Option<MeshOcclusion> {
    if !crate::gate::guard(crate::GLTF_OCCLUSION) {
        return None;
    }
    let secondary = primitive.texcoord_sets.get(usize::try_from(slot.texcoord).ok()?)
        .filter(|set| slot.texcoord != 0 && set.len() == primitive.positions.len());
    if secondary.is_none() && primitive.texcoords.len() != primitive.positions.len() {
        return None;
    }
    let image = images.get(slot.image)?;
    let pixels = usize::try_from(u64::from(image.width) * u64::from(image.height)).ok()?;
    if pixels == 0 || pixels.checked_mul(4)? > image.pixels.len() {
        return None;
    }
    let rect = *rects.entry(slot.image).or_insert_with(|| {
        let (w, h) = (image.width, image.height);
        let rect = if w <= SHELF_WIDTH && h <= SHELF_WIDTH {
            normal.tile(w, h, &image.pixels)
        } else {
            place_image(normal, Some((w, h, image.pixels.clone())))
        };
        rect.map(|value| u16::try_from(value).unwrap_or(u16::MAX))
    });
    let mut key = DefaultHasher::new();
    rect.hash(&mut key);
    let texcoords = if let Some(set) = secondary {
        primitive.indices.iter()
            .filter_map(|&i| set.get(usize::try_from(i).ok()?).copied())
            .inspect(|uv| uv.map(f32::to_bits).hash(&mut key))
            .collect()
    } else {
        Vec::new()
    };
    Some(MeshOcclusion {
        rect,
        texcoords,
        strength: quantize_u8(slot.scale),
        vertex_key: key.finish(),
    })
}

/// Keep whole triangles together. A long road should enter the view a few
/// cells at a time, even when the asset uses one primitive for the whole road.
fn draw_indices<'a>(
    primitive: &'a Primitive,
    pose: &[f32; 16],
    spatial: bool,
) -> Vec<std::borrow::Cow<'a, [u32]>> {
    use std::borrow::Cow;
    const CORNERS: usize = 3 * 43_690; // Just under 8 MiB of expanded vertices.
    if !spatial || primitive.indices.len() <= CORNERS {
        return vec![Cow::Borrowed(&primitive.indices)];
    }
    let mut cells = std::collections::BTreeMap::new();
    for triangle in primitive.indices.as_chunks::<3>().0 {
        let Some(point) = primitive.positions.get(triangle[0] as usize) else { continue };
        let [x, _, z] = transform_pose(pose, *point);
        let cell = [x, z].map(|axis| genos_math::floor_i32(f64::from(axis / 256.)));
        cells.entry(cell).or_insert_with(Vec::new).extend_from_slice(triangle);
    }
    let mut draws = Vec::new();
    for indices in cells.into_values() {
        if indices.len() <= CORNERS {
            draws.push(Cow::Owned(indices));
        } else {
            draws.extend(indices.chunks(CORNERS).map(|batch| Cow::Owned(batch.to_vec())));
        }
    }
    draws
}

fn primitive_uniform_color(primitive: &Primitive) -> Result<Option<[f32; 3]>, ()> {
    if primitive.colors.is_empty() || primitive.colors.len() != primitive.positions.len() {
        return Ok(None);
    }
    let first = primitive.colors[0];
    if primitive.colors.iter().all(|&c| {
        (c[0] - first[0]).abs() <= 1.0e-4
            && (c[1] - first[1]).abs() <= 1.0e-4
            && (c[2] - first[2]).abs() <= 1.0e-4
    }) {
        Ok(Some(first))
    } else {
        Err(())
    }
}

fn vertex_colors(primitive: &Primitive, indices: &[u32], factor: [f32; 3]) -> Vec<[f32; 3]> {
    if primitive.colors.is_empty() || primitive.colors.len() != primitive.positions.len() {
        return Vec::new();
    }
    indices
        .iter()
        .filter_map(|&index| primitive.colors.get(usize::try_from(index).ok()?))
        .map(|rgb| std::array::from_fn(|channel| rgb[channel] * factor[channel]))
        .collect()
}

fn expand(primitive: &Primitive, indices: &[u32]) -> (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 2]>) {
    let count = indices.len();
    let have_normals = primitive.normals.len() == primitive.positions.len();
    let have_uv = primitive.texcoords.len() == primitive.positions.len();
    let mut vertices = Vec::with_capacity(count);
    let mut normals = Vec::with_capacity(if have_normals { count } else { 0 });
    let mut texcoords = Vec::with_capacity(if have_uv { count } else { 0 });
    for &index in indices {
        let i = index as usize;
        if i >= primitive.positions.len() {
            continue;
        }
        vertices.push(primitive.positions[i]);
        if have_normals {
            normals.push(primitive.normals[i]);
        }
        if have_uv {
            texcoords.push(primitive.texcoords[i]);
        }
    }
    // The shaders read a negative u as "this vertex has no uv" and shade the
    // vertex colour. A tiled glTF has real negative coordinates: Sponza's
    // floor ran to u = -1.89, drew untextured, and with metallic factor 1 and
    // no metallic texel its diffuse albedo was black. The atlas fetch wraps,
    // so a whole-number shift per triangle reads the same texels.
    for corners in texcoords.chunks_exact_mut(3) {
        let least = corners.iter().fold(f32::INFINITY, |m, uv| m.min(uv[0]));
        if least < 0.0 && least.is_finite() {
            let shift = (-least).ceil();
            for uv in corners {
                uv[0] += shift;
            }
        }
    }
    (vertices, normals, texcoords)
}

/// Shelf width for material atlases. Images wider than this are scaled down.
const SHELF_WIDTH: u32 = 4096;

struct Shelf {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    x: u32,
    y: u32,
    row_h: u32,
    tiles: Vec<[u32; 4]>,
}

impl Shelf {
    fn new() -> Self {
        Self {
            width: SHELF_WIDTH,
            height: 0,
            rgba: Vec::new(),
            x: 0,
            y: 0,
            row_h: 0,
            tiles: Vec::new(),
        }
    }

    fn append(
        atlas: &mut MaterialAtlas,
        rows: &mut AtlasRows,
        changed: &mut bool,
        (width, height, rgba): RgbaImage,
        tiles: impl Iterator<Item = [u32; 4]>,
    ) -> [u32; 4] {
        let (w, h, pixels) = fit_shelf(width, height, rgba);
        // Check before widening a compact atlas. Reuse leaves its stride and content key intact.
        if let Some(rect) = Self::resident(atlas.width, &atlas.rgba, tiles, w, h, &pixels) {
            return rect;
        }
        if rows.key != atlas.key {
            *rows = AtlasRows::default();
            rows.key = atlas.key;
        }
        *changed = true;
        let mut shelf = Self::from_atlas(atlas);
        // Reuse only padding we allocated. Equal power-of-two widths keep
        // every horizontal mip boundary aligned with the original tile.
        let (x, y) = if let Some(i) = rows.open.iter().position(|r| r.width == w && r.height == h) {
            let row = &mut rows.open[i];
            let at = (row.next_x, row.y);
            row.next_x += w;
            if row.next_x == shelf.width {
                rows.open.swap_remove(i);
            }
            at
        } else {
            let at = shelf.place(w, h);
            if w.is_power_of_two() && w < shelf.width && shelf.width.is_multiple_of(w) {
                rows.open.push(AtlasRow { next_x: w, y: at.1, width: w, height: h });
            }
            at
        };
        shelf.blit(x, y, w, h, &pixels);
        rows.invalidate(atlas, shelf.width, y, h);
        atlas.width = shelf.width;
        atlas.height = shelf.height;
        atlas.rgba = shelf.rgba.into();
        [x, y, w, h]
    }

    fn from_atlas(atlas: &mut MaterialAtlas) -> Self {
        let mut shelf = Self::new();
        if atlas.width >= SHELF_WIDTH && atlas.block_format == 0 {
            shelf.width = atlas.width;
            shelf.height = atlas.height;
            shelf.rgba = std::mem::take(&mut atlas.rgba).into_vec();
        } else if !atlas.rgba.is_empty() {
            shelf.place(atlas.width, atlas.height);
            shelf.blit(0, 0, atlas.width, atlas.height, &atlas.rgba);
            shelf.x = 0;
            shelf.row_h = 0;
        }
        shelf.y = atlas.height;
        shelf
    }

    fn resident(
        stride: u32,
        rgba: &[u8],
        mut tiles: impl Iterator<Item = [u32; 4]>,
        w: u32,
        h: u32,
        pixels: &[u8],
    ) -> Option<[u32; 4]> {
        let last_x = stride.checked_sub(w)?;
        let pitch = stride as usize * 4;
        let last_y = rgba.len().checked_div(pitch)?.checked_sub(h as usize)?;
        let row = w as usize * 4;
        tiles.find(|&[x, y, width, height]| {
            width == w && height == h && x <= last_x && y as usize <= last_y
                && (0..h as usize).all(|i| {
                    let start = (y as usize + i) * pitch + x as usize * 4;
                    rgba[start..start + row] == pixels[i * row..(i + 1) * row]
                })
        })
    }

    fn tile(&mut self, w: u32, h: u32, pixels: &[u8]) -> [u32; 4] {
        if let Some(rect) = Self::resident(self.width, &self.rgba, self.tiles.iter().copied(), w, h, pixels) {
            return rect;
        }
        let (x, y) = self.place(w, h);
        self.blit(x, y, w, h, pixels);
        [x, y, w, h]
    }

    fn place(&mut self, w: u32, h: u32) -> (u32, u32) {
        if self.x + w > self.width {
            self.y += self.row_h;
            self.x = 0;
            self.row_h = 0;
        }
        let at = (self.x, self.y);
        self.x += w;
        self.row_h = self.row_h.max(h);
        let need = self.y + self.row_h;
        if need > self.height {
            self.rgba.resize((self.width * need) as usize * 4, 0);
            self.height = need;
        }
        at
    }

    fn blit(&mut self, x: u32, y: u32, w: u32, h: u32, src: &[u8]) {
        for row in 0..h {
            let dst = ((y + row) * self.width + x) as usize * 4;
            let start = (row * w) as usize * 4;
            let n = w as usize * 4;
            self.rgba[dst..dst + n].copy_from_slice(&src[start..start + n]);
        }
    }

    fn commit(self, atlas: &mut MaterialAtlas) {
        if self.height > atlas.height {
            *atlas = MaterialAtlas::from_rgba(self.width, self.height, self.rgba);
        } else if atlas.width == self.width && atlas.block_format == 0 {
            atlas.rgba = self.rgba.into();
        }
    }
}

// Match terrain contact labels even when the shared texture has a
// different name. A single mesh may have paved and unpaved instances.
fn is_pavement(node: Option<&str>, material: Option<&PbrMaterial>) -> bool {
    let name = node.unwrap_or_default();
    let base = name.strip_suffix(".ground").or_else(|| name.strip_suffix(".deck")).unwrap_or(name);
    let label = base.rsplit_once('.').map(|(_, tag)| tag);
    let paved = |s: &str| s.eq_ignore_ascii_case("asphalt") || s.eq_ignore_ascii_case("pavement");
    if let Some(tag) = label {
        if paved(tag) {
            return true;
        }
        if matches!(tag, "grass" | "gravel" | "loose_gravel" | "mud" | "dirt" | "metal") {
            return false;
        }
    }
    material.and_then(|m| m.name.as_deref()).and_then(|s| s.split_whitespace().next()).is_some_and(paved)
}

// The occlusion-strength byte is free on surfaces without a separate chart.
const NORMAL_MOMENTS: u32 = 1 << 8;
const WEIGHTED_MOMENTS: u32 = 1 << 9;
/// The base colour already includes visibility. Use it only to weight normal directions.
pub const MAT_BAKED_VISIBILITY: u32 = NORMAL_MOMENTS | WEIGHTED_MOMENTS | (1 << 10);

/// Encode a normal-atlas texel for a surface with [`MAT_BAKED_VISIBILITY`].
#[must_use]
#[inline]
pub fn pack_visible_normal(xy: [u8; 2], visibility: u8, roughness: u8) -> [u8; 4] {
    const VARIATION: f32 = 0.125;
    let [x, y] = xy.map(|v| f32::from(v) * (2.0 / 255.0) - 1.0);
    let second = (x * x + y * y).min(1.0);
    let weight = 0.5 + 0.5 * f32::from(visibility) / 255.0;
    let roughness = f32::from(roughness) / 255.0;
    [
        quantize_u8(0.5 + 0.5 * x * weight),
        quantize_u8(0.5 + 0.5 * y * weight),
        255 - visibility,
        quantize_u8((roughness + VARIATION * weight * second) / (1.0 + VARIATION)),
    ]
}

fn normal_moments(material: &PbrMaterial, images: &[Image], image: &mut RgbaImage) -> u32 {
    let (w, h, pixels) = image;
    let Some(normal) = material.normal_texture else { return 0 };
    let occlusion = material.occlusion_texture.filter(|s| s.scale > 0.0 && crate::gate::guard(crate::GLTF_OCCLUSION));
    let aligned = if let Some(slot) = occlusion {
        let Some(map) = images.get(slot.image) else { return 0 };
        if normal.texcoord != 0 || slot.texcoord != 0 || normal.sampler != slot.sampler
            || (map.width, map.height) != (*w, *h) || map.pixels.len() < pixels.len()
        {
            return 0;
        }
        Some((map.pixels.as_chunks::<4>().0, slot.scale.clamp(0.0, 1.0)))
    } else {
        None
    };
    let factor = quantize_u8(material.roughness);
    for (i, texel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if material.metallic_roughness_texture.is_none() {
            texel[3] = factor;
        }
        if let Some((ao, strength)) = aligned {
            let blocked = (1.0 - f32::from(ao[i][0]) / 255.0) * strength;
            *texel = pack_visible_normal([texel[0], texel[1]], quantize_u8(1.0 - blocked), texel[3]);
        } else {
            let x = f32::from(texel[0]) * (2.0 / 255.0) - 1.0;
            let y = f32::from(texel[1]) * (2.0 / 255.0) - 1.0;
            texel[2] = quantize_u8(x * x + y * y);
        }
    }
    NORMAL_MOMENTS | MAT_NORMAL_ROUGH | if aligned.is_some() { WEIGHTED_MOMENTS } else { 0 }
}

fn build_surface(
    m: &PbrMaterial,
    images: &[Image],
    color: &mut Shelf,
    normal: &mut Shelf,
) -> Surface {
    let opaque = matches!(m.alpha_mode, AlphaMode::Opaque);
    let store_height = opaque && m.height_in_base_alpha && m.metallic == 0.0;
    let store_metal = opaque && !store_height && m.metallic_roughness_texture.is_some();
    let color_rect = place_image(color, bake_diffuse(m, images, store_metal));
    let (mut normal_image, flat_normal, rough_in_alpha) = bake_normal_rough(m, images);
    // Cutouts keep their own visibility chart. Transparent neighbours
    // cannot vote on the coverage of an opaque texel at a coarser mip.
    let moments = normal_image.as_mut().filter(|_| opaque && !flat_normal && color_rect[2] > 0)
        .map_or(0, |image| normal_moments(m, images, image));
    let normal_rect = place_image(normal, normal_image);
    let mut flags = MAT_PBR | moments;
    if color_rect[2] > 0 {
        flags |= MAT_BASE;
        if store_height {
            flags |= MAT_DETAIL_HEIGHT;
        }
    }
    if store_metal {
        flags |= MAT_ALPHA_METAL;
    }
    if rough_in_alpha {
        flags |= MAT_NORMAL_ROUGH;
    }
    if flat_normal {
        flags |= MAT_FLAT_NORMAL;
    }
    let mut surface = Surface {
        color: color_rect,
        normal: normal_rect,
        cutoff: alpha_cutoff(m.alpha_mode),
        two_sided: m.double_sided,
        roughness: m.roughness,
        metallic: if flags & MAT_BASE == 0 || store_height {
            0.0
        } else if !store_metal && m.metallic_roughness_texture.is_some() {
            mean_metallic(m, images)
        } else {
            m.metallic
        },
        material_flags: flags,
        ..Surface::default()
    };
    if flags & MAT_DETAIL_HEIGHT != 0 {
        surface.set_height_span_mm(m.height_span_mm);
    }
    surface
}

/// The metallic a masked or blended material shades with. Its atlas alpha is
/// the cutoff test, so the metallic texture has no channel there. The factor
/// alone is wrong when a texture scales it: Sponza's leaves have factor 1 and
/// a texture of 0, and shaded black. This is the texture's mean over a 32 by
/// 32 grid, times the factor.
fn mean_metallic(m: &PbrMaterial, images: &[Image]) -> f32 {
    const SIDE: u16 = 32;
    let mut sum = 0.0f32;
    for y in 0..SIDE {
        for x in 0..SIDE {
            let uv = [
                (f32::from(x) + 0.5) / f32::from(SIDE),
                (f32::from(y) + 0.5) / f32::from(SIDE),
            ];
            sum += shade_uv(m, images, uv).metallic;
        }
    }
    sum / f32::from(SIDE * SIDE)
}

fn alpha_cutoff(mode: AlphaMode) -> f32 {
    match mode {
        AlphaMode::Opaque => 0.0,
        AlphaMode::Mask(cutoff) => cutoff,
        AlphaMode::Blend => 0.5,
    }
}

fn place_image(shelf: &mut Shelf, image: Option<(u32, u32, Vec<u8>)>) -> [u32; 4] {
    let Some((w, h, rgba)) = image else {
        return [0; 4];
    };
    let (w, h, rgba) = fit_shelf(w, h, rgba);
    shelf.tile(w, h, &rgba)
}

fn fit_shelf(w: u32, h: u32, rgba: Vec<u8>) -> (u32, u32, Vec<u8>) {
    if w <= SHELF_WIDTH && h <= SHELF_WIDTH && w > 0 && h > 0 {
        return (w, h, rgba);
    }
    let scale = (SHELF_WIDTH as f32 / w.max(h).max(1) as f32).min(1.0);
    let nw = ((w as f32 * scale).round() as u32).clamp(1, SHELF_WIDTH);
    let nh = ((h as f32 * scale).round() as u32).clamp(1, SHELF_WIDTH);
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        for x in 0..nw {
            let sx = (x * w / nw).min(w.saturating_sub(1));
            let sy = (y * h / nh).min(h.saturating_sub(1));
            let s = ((sy * w + sx) * 4) as usize;
            let d = ((y * nw + x) * 4) as usize;
            out[d..d + 4].copy_from_slice(&rgba[s..s + 4]);
        }
    }
    (nw, nh, out)
}

/// sRGB bytes of linear base colour. The base-colour factor is the instance
/// colour, not baked here. Preserve source alpha for height or cutoff tests.
/// Other opaque materials can use that channel for per-texel metallic.
fn bake_diffuse(
    m: &PbrMaterial,
    images: &[Image],
    store_metal: bool,
) -> Option<(u32, u32, Vec<u8>)> {
    let slot = m.base_color_texture?;
    let img = images.get(slot.image)?;
    let pixels = (img.width as usize)
        .saturating_mul(img.height as usize)
        .saturating_mul(4);
    if img.width == 0 || img.height == 0 || img.pixels.len() < pixels {
        return None;
    }
    // At matching texel centres, decoding and encoding sRGB returns the source bytes.
    if exact_centres(img.width, img.height) {
        let mut out = img.pixels[..pixels].to_vec();
        if !store_metal || pack_channel(m, images, img.width, img.height, &mut out, 2, m.metallic) {
            return Some((img.width, img.height, out));
        }
    }
    let mut unfactored = m.clone();
    unfactored.base_color = [1.0, 1.0, 1.0, m.base_color[3]];
    let mut out = vec![0u8; pixels];
    for y in 0..img.height {
        for x in 0..img.width {
            let u = (x as f32 + 0.5) / img.width as f32;
            let v = (y as f32 + 0.5) / img.height as f32;
            let i = ((y * img.width + x) * 4) as usize;
            let sample = shade_uv(&unfactored, images, [u, v]);
            for c in 0..3 {
                out[i + c] = linear_to_srgb_u8(sample.base[c]);
            }
            out[i + 3] = if store_metal {
                quantize_u8(sample.metallic)
            } else {
                img.pixels[i + 3]
            };
        }
    }
    Some((img.width, img.height, out))
}

/// Normal atlas plus roughness in alpha when a metallic-roughness texture exists.
/// `flat` is a generated normal (rgb 0.5, 0.5, 1) used only to carry roughness.
fn bake_normal_rough(
    m: &PbrMaterial,
    images: &[Image],
) -> (Option<(u32, u32, Vec<u8>)>, bool, bool) {
    let rough = m.metallic_roughness_texture.is_some();
    let Some((w, h, mut rgba)) = copy_normal(m, images) else {
        if !rough {
            return (None, false, false);
        }
        let Some(slot) = m.metallic_roughness_texture else {
            return (None, false, false);
        };
        let Some(img) = images.get(slot.image) else {
            return (None, false, false);
        };
        if img.width == 0 || img.height == 0 {
            return (None, false, false);
        }
        let mut rgba = vec![0u8; (img.width as usize) * (img.height as usize) * 4];
        fill_roughness(m, images, img.width, img.height, &mut rgba);
        for px in rgba.chunks_exact_mut(4) {
            px[0] = 128;
            px[1] = 128;
            px[2] = 255;
        }
        return (Some((img.width, img.height, rgba)), true, true);
    };
    if rough {
        fill_roughness(m, images, w, h, &mut rgba);
    }
    (Some((w, h, rgba)), false, rough)
}

// A half-texel offset is exactly representable at these dimensions.
fn exact_centres(w: u32, h: u32) -> bool {
    w.is_power_of_two() && h.is_power_of_two() && w.max(h) <= 1 << 23
}

fn pack_channel(
    m: &PbrMaterial, images: &[Image], w: u32, h: u32, rgba: &mut [u8],
    channel: usize, factor: f32,
) -> bool {
    let Some(map) = m.metallic_roughness_texture.and_then(|slot| images.get(slot.image)) else {
        return false;
    };
    if (map.width, map.height) != (w, h) || !exact_centres(w, h) || map.pixels.len() < rgba.len() {
        return false;
    }
    for (dst, src) in rgba.chunks_exact_mut(4).zip(map.pixels.chunks_exact(4)) {
        dst[3] = quantize_u8(factor * (f32::from(src[channel]) / 255.0));
    }
    true
}

fn fill_roughness(m: &PbrMaterial, images: &[Image], w: u32, h: u32, rgba: &mut [u8]) {
    if pack_channel(m, images, w, h, rgba, 1, m.roughness) {
        return;
    }
    let mut unfactored = m.clone();
    unfactored.base_color = [1.0, 1.0, 1.0, m.base_color[3]];
    for y in 0..h {
        for x in 0..w {
            let u = (x as f32 + 0.5) / w as f32;
            let v = (y as f32 + 0.5) / h as f32;
            let sample = shade_uv(&unfactored, images, [u, v]);
            let i = ((y * w + x) * 4) as usize;
            rgba[i + 3] = quantize_u8(sample.roughness);
        }
    }
}

fn copy_normal(m: &PbrMaterial, images: &[Image]) -> Option<(u32, u32, Vec<u8>)> {
    let slot = m.normal_texture?;
    let img = images.get(slot.image)?;
    let pixels = (img.width as usize)
        .saturating_mul(img.height as usize)
        .saturating_mul(4);
    if img.width == 0 || img.height == 0 || img.pixels.len() < pixels {
        return None;
    }
    let mut out = img.pixels[..pixels].to_vec();
    for px in out.chunks_exact_mut(4) {
        px[3] = 255;
    }
    Some((img.width, img.height, out))
}

fn linear_to_srgb_u8(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    quantize_u8(s)
}

pub(crate) fn quantize_u8(s: f32) -> u8 {
    (s.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// One primitive draw of one glTF instance.
struct GltfPart {
    source: Option<usize>,
    instance: usize,
    object: usize,
    pose: [f32; 16],
    color: [f32; 3],
    emission: [f32; 3],
    triangles: usize,
}

/// Mean diffuse albedo and emitted light of one primitive (linear).
///
/// Each sample is [`genos_load::shade_sets`]: base colour times (1 - metallic),
/// and emission with strength, at that slot's `texCoord`. A metal's Lambert
/// picture is darker than a specular reference until that lobe exists.
/// Painting the metal with its base colour fails `metal_diffuse`. The raster
/// fetches colour and normals with `TEXCOORD_0`. Occlusion uses its own set.
pub fn surface_mean(m: &PbrMaterial, images: &[Image], prim: &Primitive) -> ([f32; 3], [f32; 3]) {
    let textured = m.base_color_texture.is_some()
        || m.metallic_roughness_texture.is_some()
        || m.emissive_texture.is_some();
    if !textured || prim.texcoords.len() < prim.positions.len() {
        return (diffuse(m, images), emission(m, images));
    }
    let tris: Vec<[usize; 3]> = prim
        .indices
        .chunks_exact(3)
        .map(|t| [t[0] as usize, t[1] as usize, t[2] as usize])
        .filter(|t| t.iter().all(|&i| i < prim.positions.len()))
        .collect();
    let areas: Vec<f64> = tris
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| prim.positions[i]);
            let u: [f32; 3] = std::array::from_fn(|k| b[k] - a[k]);
            let v: [f32; 3] = std::array::from_fn(|k| c[k] - a[k]);
            let x = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            0.5 * ((x[0] * x[0] + x[1] * x[1] + x[2] * x[2]) as f64).sqrt()
        })
        .collect();
    let total: f64 = areas.iter().sum();
    if tris.is_empty() || total <= 0.0 {
        return (diffuse(m, images), emission(m, images));
    }
    // Points inside each triangle (barycentric), weighted by its share of the area.
    const POINTS: [[f32; 3]; 4] = [
        [1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0],
        [2.0 / 3.0, 1.0 / 6.0, 1.0 / 6.0],
        [1.0 / 6.0, 2.0 / 3.0, 1.0 / 6.0],
        [1.0 / 6.0, 1.0 / 6.0, 2.0 / 3.0],
    ];
    let (mut dsum, mut esum) = ([0.0f64; 3], [0.0f64; 3]);
    for (t, area) in tris.iter().zip(&areas) {
        let w = area / total / POINTS.len() as f64;
        for b in POINTS {
            let uvs = texcoord_sample(prim, t, b);
            let sample = shade_sets(m, images, &uvs);
            let d = sample.diffuse_albedo();
            let e = sample.emissive;
            for c in 0..3 {
                dsum[c] += w * d[c] as f64;
                esum[c] += w * e[c] as f64;
            }
        }
    }
    (dsum.map(|v| v as f32), esum.map(|v| v as f32))
}

/// Interpolate each TEXCOORD set at barycentric `b` (weights of the three corners).
///
/// A primitive that only filled `texcoords` is set 0. An empty set is `None`,
/// so the shade falls back to set 0.
fn texcoord_sample(prim: &Primitive, corners: &[usize; 3], b: [f32; 3]) -> Vec<Option<[f32; 2]>> {
    let interp = |set: &[[f32; 2]]| -> Option<[f32; 2]> {
        if set.len() != prim.positions.len() {
            return None;
        }
        Some(std::array::from_fn(|axis| {
            b[0] * set[corners[0]][axis]
                + b[1] * set[corners[1]][axis]
                + b[2] * set[corners[2]][axis]
        }))
    };
    if prim.texcoord_sets.is_empty() {
        return vec![interp(&prim.texcoords)];
    }
    prim.texcoord_sets.iter().map(|set| interp(set)).collect()
}

/// Diffuse albedo and emitted light of a material at one texture coordinate.
fn texel_light(m: &PbrMaterial, images: &[Image], u: f32, v: f32) -> ([f32; 3], [f32; 3]) {
    let sample = shade_uv(m, images, [u, v]);
    (sample.diffuse_albedo(), sample.emissive)
}

/// Mean diffuse albedo of a material over its whole texture space (see
/// [`surface_mean`], used when a primitive has no texture coordinates).
pub fn diffuse(m: &PbrMaterial, images: &[Image]) -> [f32; 3] {
    // Only base colour and metallic can vary the diffuse albedo across UVs.
    if m.base_color_texture.is_none() && m.metallic_roughness_texture.is_none() {
        return shade_uv(m, images, [0.5; 2]).diffuse_albedo();
    }
    // A grid over texture space, fine enough for a mean and cheap on 4k textures.
    const GRID: u32 = 256;
    let mut sum = [0.0f64; 3];
    for gy in 0..GRID {
        for gx in 0..GRID {
            let u = (gx as f32 + 0.5) / GRID as f32;
            let v = (gy as f32 + 0.5) / GRID as f32;
            let (d, _) = texel_light(m, images, u, v);
            for c in 0..3 {
                sum[c] += d[c] as f64;
            }
        }
    }
    let n = (GRID * GRID) as f64;
    sum.map(|v| (v / n) as f32)
}

/// Mean emitted light of a material (linear): factor, whole texture and strength.
pub fn emission(m: &PbrMaterial, images: &[Image]) -> [f32; 3] {
    let tex = m
        .emissive_texture
        .and_then(|t| images.get(t.image))
        .map_or([1.0; 3], mean_linear);
    std::array::from_fn(|c| m.emissive[c] * tex[c] * m.emissive_strength)
}

pub(crate) fn srgb_lut() -> Vec<f32> {
    (0..256)
        .map(|v| {
            let v = v as f32 / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        })
        .collect()
}

/// Mean linear colour of an sRGB image.
pub fn mean_linear(img: &Image) -> [f32; 3] {
    let lut = srgb_lut();
    let mut sum = [0.0f64; 3];
    for p in img.pixels.chunks_exact(4) {
        for c in 0..3 {
            sum[c] += lut[p[c] as usize] as f64;
        }
    }
    let n = (img.pixels.len() / 4).max(1) as f64;
    sum.map(|s| (s / n) as f32)
}

fn mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            out[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::identity_pose;

    fn fixture(name: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../load/fixtures")
            .join(name)
    }

    #[test]
    fn a_gltf_cube_becomes_a_mesh_draw_with_its_pose_and_colour() {
        let scene = genos_load::load_gltf_file(fixture("cube.gltf")).unwrap();
        let mut world = World::from_scene({
            let mut __scene = genos_scene::Scene::from_lists(
                genos_scene::Floor {
                    position: genos_scene::Vec3::ZERO,
                    half_x: 5.0,
                    half_z: 5.0,
                    color: [1.0; 3],
                },
                Vec::new(),
                Vec::new(),
                Vec::new(),
            );
            __scene.ceiling = None;
            __scene.sky = None;
            __scene.lighting = genos_scene::LightingSettings::default();
            __scene.debug = genos_scene::DebugSettings::default();
            __scene.fps_counter = genos_scene::FpsCounterSettings::default();
            __scene.event_loop = genos_scene::EventLoopSettings::default();
            __scene.reflections = genos_scene::ReflectionSettings::default();
            __scene.hdr = genos_scene::HdrSettings::legacy_bytes();
            __scene.fog = genos_scene::FogSettings::default();
            __scene.menu = genos_scene::MenuSettings::default();
            __scene.particles = genos_scene::ParticleSettings::default();
            __scene
            });
        let before = world.objects.len();
        let mut place = identity_pose();
        place[13] = 1.0; // lift 1 m
        let added = world.add_gltf(&scene, &place, true);
        assert_eq!(added, vec![before]);
        let o = &world.objects[before];
        let DrawKind::Mesh {
            vertices,
            color,
            pose,
            ..
        } = &o.kind
        else {
            panic!("not a mesh");
        };
        assert_eq!(vertices.len(), 36);
        // base 0.8, 0.1, 0.1 times (1 - metallic 0.25). The shade darkens the metal.
        assert!((color[0] - 0.6).abs() < 1e-5 && (color[1] - 0.075).abs() < 1e-5);
        // parent T(10,0,0), child R90 S2, then lifted: the cube spans x 8..12, y -1..3.
        assert!(
            (o.bounds.center[0] - 10.0).abs() < 1e-4 && (o.bounds.center[1] - 1.0).abs() < 1e-4
        );
        assert!((o.bounds.half[0] - 2.0).abs() < 1e-4 && (o.bounds.half[1] - 2.0).abs() < 1e-4);
        assert!((pose[13] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn diffuse_averages_metallic_even_with_a_constant_base_colour() {
        let mut material = PbrMaterial {
            base_color: [1.0, 0.5, 0.25, 1.0],
            metallic: 0.5,
            ..PbrMaterial::default()
        };
        assert_eq!(diffuse(&material, &[]), [0.5, 0.25, 0.125]);
        material.metallic_roughness_texture = Some(genos_load::TextureSlot {
            image: 0,
            texcoord: 0,
            sampler: genos_load::Sampler::default(),
            scale: 1.0,
        });
        let image = Image {
            width: 4,
            height: 1,
            pixels: vec![0, 0, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255],
        };
        assert_eq!(diffuse(&material, &[image]), [0.875, 0.4375, 0.21875]);
    }

    #[test]
    fn the_mean_reads_emissive_from_its_texcoord() {
        use genos_load::{Sampler, TextureSlot};
        let base = Image {
            width: 2,
            height: 2,
            pixels: vec![255, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255],
        };
        let emissive = Image {
            width: 2,
            height: 2,
            pixels: vec![0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 0, 0, 255],
        };
        let slot = |image, texcoord| TextureSlot {
            image,
            texcoord,
            sampler: Sampler::default(),
            scale: 1.0,
        };
        let material = genos_load::PbrMaterial {
            base_color_texture: Some(slot(0, 0)),
            metallic: 0.0,
            emissive: [1.0, 0.0, 0.0],
            emissive_texture: Some(slot(1, 1)),
            ..genos_load::PbrMaterial::default()
        };
        let set0 = vec![[0.25, 0.25]; 3];
        let set1 = vec![[0.75, 0.75]; 3];
        let primitive = genos_load::Primitive {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            texcoords: set0.clone(),
            texcoord_sets: vec![set0, set1],
            indices: vec![0, 1, 2],
            ..genos_load::Primitive::default()
        };
        let (_albedo, glow) = surface_mean(&material, &[base, emissive], &primitive);
        assert!((glow[0] - 1.0).abs() < 1.0e-5, "emissive mean {}", glow[0]);
    }

    #[test]
    fn a_masked_material_takes_its_metallic_from_the_texture() {
        // Sponza's leaves: metallic factor 1, a metallic texel of 0, alpha
        // mask. The atlas alpha is the cutoff test, so the factor alone was
        // used and the leaves shaded black.
        use genos_load::{Sampler, TextureSlot};
        let slot = |image| {
            Some(TextureSlot {
                image,
                texcoord: 0,
                sampler: Sampler::default(),
                scale: 1.0,
            })
        };
        let texel = |blue: u8| Image {
            width: 1,
            height: 1,
            pixels: vec![0, 128, blue, 255],
        };
        let images = [texel(0), texel(255)];
        let leaf = |image| genos_load::PbrMaterial {
            metallic: 1.0,
            metallic_roughness_texture: slot(image),
            alpha_mode: genos_load::AlphaMode::Mask(0.5),
            ..genos_load::PbrMaterial::default()
        };
        assert!(mean_metallic(&leaf(0), &images) < 1.0e-6, "a texel of 0 is not metal");
        assert!((mean_metallic(&leaf(1), &images) - 1.0).abs() < 1.0e-6, "a texel of 1 is metal");
    }

    #[test]
    fn a_negative_u_is_shifted_by_a_whole_number() {
        // A negative u reads as "no uv" in the shaders. Sponza's floor has them.
        let primitive = genos_load::Primitive {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            texcoords: vec![[-1.89, 0.25], [0.5, -4.95], [2.62, 0.0]],
            indices: vec![0, 1, 2],
            ..genos_load::Primitive::default()
        };
        let (_, _, uv) = expand(&primitive, &primitive.indices);
        assert_eq!(uv.len(), 3);
        for (was, now) in primitive.texcoords.iter().zip(&uv) {
            assert!(now[0] >= 0.0, "u {} is still negative", now[0]);
            let shift = now[0] - was[0];
            assert!((shift - 2.0).abs() < 1.0e-5, "shift {shift} is not the whole number 2");
            assert!((now[1] - was[1]).abs() < 1.0e-6, "v changed");
        }
    }

    #[test]
    fn textured_colour_is_the_mean_linear_texel() {
        let img = Image {
            width: 2,
            height: 1,
            pixels: vec![255, 0, 0, 255, 0, 0, 0, 255],
        };
        assert_eq!(mean_linear(&img), [0.5, 0.0, 0.0]);
    }

    fn empty_world() -> World {
        World::from_scene({
            let mut __scene = genos_scene::Scene::from_lists(
                genos_scene::Floor {
                    position: genos_scene::Vec3::ZERO,
                    half_x: 5.0,
                    half_z: 5.0,
                    color: [1.0; 3],
                },
                Vec::new(),
                Vec::new(),
                Vec::new(),
            );
            __scene.ceiling = None;
            __scene.sky = None;
            __scene.lighting = genos_scene::LightingSettings::default();
            __scene.debug = genos_scene::DebugSettings::default();
            __scene.fps_counter = genos_scene::FpsCounterSettings::default();
            __scene.event_loop = genos_scene::EventLoopSettings::default();
            __scene.reflections = genos_scene::ReflectionSettings::default();
            __scene.hdr = genos_scene::HdrSettings::legacy_bytes();
            __scene.fog = genos_scene::FogSettings::default();
            __scene.menu = genos_scene::MenuSettings::default();
            __scene.particles = genos_scene::ParticleSettings::default();
            __scene
            })
    }

    fn textured_quad(metallic: f32, alpha_mode: genos_load::AlphaMode) -> genos_load::GltfScene {
        use genos_load::{GltfMesh, MeshInstance, Sampler, TextureSlot};
        let mut scene = genos_load::GltfScene::default();
        scene.images.push(Image {
            width: 2,
            height: 1,
            pixels: vec![255, 0, 0, 255, 0, 0, 255, 128],
        });
        scene.materials.push(genos_load::PbrMaterial {
            base_color: [0.5, 0.5, 0.5, 1.0],
            base_color_texture: Some(TextureSlot {
                image: 0,
                texcoord: 0,
                sampler: Sampler::default(),
                scale: 1.0,
            }),
            metallic,
            alpha_mode,
            double_sided: true,
            ..genos_load::PbrMaterial::default()
        });
        scene.meshes.push(GltfMesh {
            name: Some("quad".into()),
            primitives: vec![genos_load::Primitive {
                positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                normals: vec![[0.0, 0.0, 1.0]; 3],
                texcoords: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
                indices: vec![0, 1, 2],
                material: Some(0),
                ..genos_load::Primitive::default()
            }],
        });
        scene.instances.push(MeshInstance {
            mesh: 0,
            node_name: None,
            transform: identity_pose(),
            skin: None,
        });
        scene
    }

    #[test]
    fn aligned_visibility_survives_minification_and_biases_the_normal_toward_the_open_texel() {
        let mut scene = textured_quad(0.0, AlphaMode::Opaque);
        let slot = scene.materials[0].base_color_texture.unwrap();
        scene.images.extend([
            Image { width: 2, height: 1, pixels: vec![51, 128, 230, 255, 204, 128, 230, 255] },
            Image { width: 2, height: 1, pixels: vec![0, 102, 0, 255, 255, 102, 0, 255] },
        ]);
        scene.materials[0].normal_texture = Some(genos_load::TextureSlot { image: 1, ..slot });
        let orm = genos_load::TextureSlot { image: 2, ..slot };
        scene.materials[0].metallic_roughness_texture = Some(orm);
        scene.materials[0].occlusion_texture = Some(orm);
        let mut world = empty_world();
        let id = world.add_gltf(&scene, &identity_pose(), false)[0];
        assert!(world.mesh_occlusion(&world.objects[id].kind).is_none(), "no second AO lookup");
        assert_eq!(&world.color_atlas.rgba[..3], &[255, 0, 0], "direct red stays open");
        let mip = crate::material_stream::downsample(2, 1, &world.normal_atlas.rgba[..8]);
        let [x, _, blocked, rough] = mip.rgba.as_chunks::<4>().0[0].map(|v| f32::from(v) / 255.0);
        assert!((blocked - 0.5).abs() < 0.01);
        let tilt = (2.0 * x - 1.0) / 0.75;
        assert!((tilt - 0.2).abs() < 0.01, "{tilt}");
        let filtered = 1.125 * rough - 0.125 * tilt * tilt * 0.75;
        assert!((filtered - 0.43).abs() < 0.005, "{filtered}");

        scene.materials[0].alpha_mode = AlphaMode::Mask(0.5);
        let mut leaves = empty_world();
        let id = leaves.add_gltf(&scene, &identity_pose(), false)[0];
        assert!(leaves.mesh_occlusion(&leaves.objects[id].kind).is_some(), "cutout chart");

        scene.materials[0].alpha_mode = AlphaMode::Opaque;
        scene.materials[0].occlusion_texture = Some(genos_load::TextureSlot { texcoord: 1, ..orm });
        let mut chart = empty_world();
        let id = chart.add_gltf(&scene, &identity_pose(), false)[0];
        assert!(chart.mesh_occlusion(&chart.objects[id].kind).is_some(), "independent UV chart");
    }

    #[test]
    fn opposite_normals_retain_more_variation_than_a_flat_surface_at_the_same_mean() {
        let mut scene = textured_quad(0.0, AlphaMode::Opaque);
        let slot = scene.materials[0].base_color_texture.unwrap();
        scene.materials[0].normal_texture = Some(genos_load::TextureSlot { image: 1, ..slot });
        scene.materials[0].roughness = 0.4;
        scene.images.push(Image {
            width: 4,
            height: 1,
            pixels: vec![51, 128, 230, 255, 204, 128, 230, 255, 127, 128, 255, 255, 128, 128, 255, 255],
        });
        let mut world = empty_world();
        world.add_gltf(&scene, &identity_pose(), false);
        let mip = crate::material_stream::downsample(4, 1, &world.normal_atlas.rgba[..16]);
        assert_eq!(&mip.rgba[..2], &mip.rgba[4..6]);
        assert_eq!([mip.rgba[2], mip.rgba[6]], [92, 0]);
        assert_eq!([mip.rgba[3], mip.rgba[7]], [102, 102]);
    }

    #[test]
    fn packed_atlas_matches_shading_at_texel_centres() {
        let mut scene = textured_quad(0.7, AlphaMode::Opaque);
        let m = &mut scene.materials[0];
        m.roughness = 0.6;
        m.metallic_roughness_texture = m.base_color_texture;
        m.base_color = [1.0; 4];
        let image = &mut scene.images[0];
        image.width = 256;
        image.pixels = (0..=255u8).flat_map(|c| [c, 255 - c, c, 79]).collect();
        let (_, _, base) = bake_diffuse(m, &scene.images, true).unwrap();
        let (_, _, normal) = bake_normal_rough(m, &scene.images).0.unwrap();
        for (i, (color, n)) in base.chunks_exact(4).zip(normal.chunks_exact(4)).enumerate() {
            let sample = shade_uv(m, &scene.images, [(i as f32 + 0.5) / 256.0, 0.5]);
            assert_eq!(color[..3], sample.base.map(linear_to_srgb_u8));
            assert_eq!(color[3], quantize_u8(sample.metallic));
            assert_eq!(n[3], quantize_u8(sample.roughness));
        }
    }

    #[test]
    fn walk_proxies_never_draw_or_replace_the_treads() {
        let mut scene = textured_quad(0., AlphaMode::Opaque);
        scene.instances.resize(2, scene.instances[0].clone());
        scene.instances[0].node_name = Some("steps.walk".into());
        scene.instances[1].node_name = Some("steps.deck".into());
        for stream in [false, true] {
            let mut world = empty_world();
            let parts: Vec<_> = world.terrain_parts(&scene, stream).collect();
            assert_eq!(parts.len(), 1);
            assert_eq!(parts[0].0, 1);
        }
    }

    #[test]
    fn repeated_terrain_uses_one_cpu_payload() {
        let mut scene = textured_quad(0., AlphaMode::Opaque);
        scene.meshes[0].primitives[0].colors = vec![[0.; 3], [1.; 3], [0.; 3]];
        scene.instances.resize(10_000, scene.instances[0].clone());
        let mut world = empty_world();
        let objects: Vec<_> = world.terrain_parts(&scene, true).collect();
        assert_eq!(objects.len(), scene.instances.len());
        let mut allocations = std::collections::HashMap::new();
        for &(_, index) in &objects {
            let DrawKind::Mesh { vertices, normals, texcoords, colors, .. } = &world.objects[index].kind else {
                panic!("expected a terrain mesh")
            };
            for data in [vertices, normals, colors] {
                allocations.insert(data.as_ptr().cast::<u8>(), std::mem::size_of_val(data.as_slice()));
            }
            allocations.insert(texcoords.as_ptr().cast::<u8>(), std::mem::size_of_val(texcoords.as_slice()));
        }
        let bytes = allocations.values().sum::<usize>();
        eprintln!("terrain placements={} unique_corner_bytes={bytes}", objects.len());
        assert_eq!(bytes, 3 * (3 + 3 + 2 + 3) * std::mem::size_of::<f32>());
    }

    #[test]
    fn distant_road_sections_have_independent_draw_bounds() {
        let mut scene = textured_quad(0.0, AlphaMode::Opaque);
        let road = &mut scene.meshes[0].primitives[0];
        road.material = None;
        road.positions.extend([[4096., 0., 0.], [4097., 0., 0.], [4096., 1., 0.]]);
        road.colors = vec![[1., 0., 0.]; 3];
        road.colors.extend([[0., 1., 0.]; 3]);
        road.indices = [0, 1, 2, 3, 4, 5].repeat(24000);
        let mut world = empty_world();
        let mut corners = 0;
        for (instance, index) in world.add_landscape_instances(&scene).collect::<Vec<_>>() {
            assert_eq!(instance, 0);
            let section = &world.objects[index];
            assert!(section.bounds.half[0] <= 1.);
            let DrawKind::Mesh { vertices, colors, .. } = &section.kind else { panic!("missing road") };
            corners += vertices.len();
            let expected = if section.bounds.center[0] < 1. { [1., 0., 0.] } else { [0., 1., 0.] };
            assert_eq!(colors.len(), vertices.len());
            assert!(colors.iter().all(|&color| color.map(f32::to_bits) == expected.map(f32::to_bits)));
        }
        assert_eq!(corners, 144000);
    }

    #[test]
    fn landscape_vertex_color_modulates_the_material_in_corner_order() -> Result<(), genos_load::LoadError> {
        let doc = br#"{
            "asset":{"version":"2.0"},"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],
            "buffers":[{"uri":"yard.bin","byteLength":51}],
            "bufferViews":[{"buffer":0,"byteLength":36},
                {"buffer":0,"byteOffset":36,"byteLength":12},
                {"buffer":0,"byteOffset":48,"byteLength":3}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"},
                {"bufferView":1,"componentType":5121,"normalized":true,"count":3,"type":"VEC4"},
                {"bufferView":2,"componentType":5121,"count":3,"type":"SCALAR"}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0,"COLOR_0":1},"indices":2,"material":0}]}],
            "materials":[{"pbrMetallicRoughness":{"baseColorFactor":[0.5,0.25,1,1],"metallicFactor":0}}]
        }"#;
        let mut bytes: Vec<_> = [0_f32, 0., 0., 1., 0., 0., 0., 1., 0.]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        bytes.extend([255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 51, 255, 2, 0, 1]);
        let scene = genos_load::load_gltf(&genos_load::MemorySource::new(doc), &|_| Ok(bytes.clone()))?;
        let mut world = empty_world();
        world.add_landscape(&scene);
        let Some(DrawKind::Mesh { colors, .. }) = world.objects.last().map(|object| &object.kind) else {
            panic!("not a mesh");
        };
        assert_eq!(colors.as_slice(), [[0., 0., 0.2], [0.5, 0., 0.], [0., 0.25, 0.]]);
        Ok(())
    }

    #[test]
    fn landscape_streams_one_occlusion_image_at_each_primitives_uv_scale() {
        let mut scene = textured_quad(0.0, AlphaMode::Opaque);
        scene.images.push(Image {
            width: 2,
            height: 1,
            pixels: vec![73, 0, 0, 255, 157, 0, 0, 255],
        });
        let slot = genos_load::TextureSlot {
            image: 1,
            texcoord: 1,
            sampler: genos_load::Sampler::default(),
            scale: 0.5,
        };
        scene.materials[0].occlusion_texture = Some(slot);
        scene.materials.push(PbrMaterial {
            metallic: 0.0,
            base_color: [0.625, 0.25, 0.5, 1.0],
            occlusion_texture: Some(genos_load::TextureSlot { texcoord: 0, scale: 1.0, ..slot }),
            ..PbrMaterial::default()
        });
        let primitives = &mut scene.meshes[0].primitives;
        let mut plain = primitives[0].clone();
        plain.material = Some(1);
        primitives[0].texcoord_sets = vec![
            plain.texcoords.clone(),
            vec![[0.0, 0.0], [0.25, 0.0], [0.0, 0.25]],
        ];
        primitives.push(plain);
        let mut next = primitives[0].clone();
        next.texcoord_sets[1] = vec![[0.0, 0.0], [0.5, 0.0], [0.0, 0.5]];
        primitives.push(next);
        let mut world = empty_world();
        let objects: Vec<_> = world.add_landscape_instances(&scene).map(|(_, i)| i).collect();
        let red: Vec<_> = world.normal_atlas.rgba.chunks_exact(4)
            .map(|pixel| pixel[0]).filter(|&r| r != 0).collect();
        assert_eq!(red, [73, 157], "one linear page shared across both draws");
        let camera = genos_scene::Camera::new(0.0, 0.0, 0.0);
        let demand = crate::material_stream::frame_views(&world, &camera, 8, 4, &identity_pose(), None);
        let step = |texture, object| demand.parts.iter()
            .find(|part| part.texture == texture && part.object == object)
            .and_then(|part| part.derivatives).map(|d| d.dvdy);
        assert_eq!(step(0, objects[0]), Some(0.5));
        assert_eq!(step(1, objects[0]), Some(0.125));
        assert_eq!(step(1, objects[1]), Some(0.5));
        assert_eq!(step(1, objects[2]), Some(0.25));
        let DrawKind::Mesh { color, .. } = world.objects[objects[1]].kind else {
            panic!("expected a mesh");
        };
        assert_eq!(color, [0.625, 0.25, 0.5]);
    }

    #[test]
    fn direct_gltf_preserves_height_in_base_alpha_only_when_requested() {
        let mut scene = textured_quad(0.0, AlphaMode::Opaque);
        scene.images.push(Image {
            width: 1,
            height: 1,
            pixels: vec![255, 93, 191, 255],
        });
        let rough = genos_load::TextureSlot { image: 1, ..scene.materials[0].base_color_texture.unwrap() };
        for (height, with_roughness, expected_flag, expected_alpha) in [
            (false, true, MAT_ALPHA_METAL, [0, 0]),
            (true, true, MAT_DETAIL_HEIGHT, [255, 128]),
            (true, false, MAT_DETAIL_HEIGHT, [255, 128]),
        ] {
            scene.materials[0].height_in_base_alpha = height;
            scene.materials[0].metallic_roughness_texture = with_roughness.then_some(rough);
            let mut world = empty_world();
            let added = world.add_gltf(&scene, &identity_pose(), false);
            let DrawKind::Mesh { surface: Some(id), .. } = world.objects[added[0]].kind else {
                panic!("missing textured surface");
            };
            let surface = world.surfaces[id];
            let rgba = &world.color_atlas.rgba;
            assert_eq!([rgba[3], rgba[7]], expected_alpha);
            assert_eq!(surface.material_flags & (MAT_DETAIL_HEIGHT | MAT_ALPHA_METAL), expected_flag);
            assert_eq!(surface.metallic, 0.0);
            if with_roughness {
                assert_ne!(surface.material_flags & MAT_NORMAL_ROUGH, 0);
                assert_eq!(world.normal_atlas.rgba[3], 93);
            }
        }
    }

    #[test]
    fn a_textured_mesh_keeps_texcoords_and_bakes_metal_into_the_atlas() {
        let scene = textured_quad(0.0, genos_load::AlphaMode::Mask(0.5));
        let mut world = empty_world();
        let added = world.add_gltf(&scene, &identity_pose(), false);
        let DrawKind::Mesh {
            texcoords,
            normals,
            color,
            surface,
            ..
        } = &world.objects[added[0]].kind
        else {
            panic!("not a mesh");
        };
        assert_eq!(texcoords.len(), 3);
        assert_eq!(normals.len(), 3);
        assert!(
            (color[0] - 0.5).abs() < 1e-6,
            "instance colour is the factor"
        );
        let surface = world.surfaces[surface.unwrap()];
        assert!(surface.two_sided);
        assert!((surface.cutoff - 0.5).abs() < 1e-6);
        assert_eq!(surface.color, [0, 0, 2, 1]);
        let px = |x: u32| {
            let i = (x * 4) as usize;
            [
                world.color_atlas.rgba[i],
                world.color_atlas.rgba[i + 1],
                world.color_atlas.rgba[i + 2],
                world.color_atlas.rgba[i + 3],
            ]
        };
        assert_eq!(px(0), [255, 0, 0, 255]);
        assert_eq!(px(1), [0, 0, 255, 128]);
        assert_ne!(world.color_atlas.key, 0);
    }

    #[test]
    fn surface_batch_reuses_animated_textures_across_loads_and_restores() {
        let mut world = empty_world();
        let append = |batch: &mut SurfaceBatch<'_>, last, flags| {
            let mut pixels = vec![23; 16];
            pixels[15] = last;
            batch.add_pbr_surface(
                (2, 2, pixels), Some((2, 2, vec![71; 16])), 0.7, 0.0, flags,
            ).unwrap()
        };
        let original = world.batch_surfaces(|batch| append(batch, 23, MAT_BASE));
        let first = world.surfaces[original];
        let stamp = |atlas: &MaterialAtlas| (atlas.width, atlas.height, atlas.key);
        let old = (stamp(&world.color_atlas), stamp(&world.normal_atlas));
        let mark = world.mark_surfaces();
        world.batch_surfaces(|batch| {
            for _ in 0..64 {
                let copy = append(batch, 23, MAT_PBR);
                assert_ne!(copy, original);
                assert_eq!(batch.surfaces[copy].color, first.color);
                assert_eq!(batch.surfaces[copy].normal, first.normal);
                assert_eq!(batch.surfaces[copy].material_flags, MAT_PBR);
            }
        });
        assert_eq!(world.surfaces[original].material_flags, MAT_BASE);
        assert_eq!((stamp(&world.color_atlas), stamp(&world.normal_atlas)), old);
        let changed = world.batch_surfaces(|batch| append(batch, 24, MAT_BASE));
        assert_ne!(world.surfaces[changed].color, first.color);
        assert_eq!(world.surfaces[changed].normal, first.normal);
        world.restore_surfaces(mark);
        assert_eq!(world.surfaces.len(), 1);
        assert_eq!((stamp(&world.color_atlas), stamp(&world.normal_atlas)), old);
    }

    #[test]
    fn prepared_slots_relocate_share_and_check_all_finish_layers() {
        let mut source = empty_world();
        let mut texel = crate::FinishTexel { worn: [29; 4], ..crate::FinishTexel::default() };
        source.add_finish_surface(1, 1, &[texel]).unwrap();
        source.add_color_surface(1, 1, vec![33; 4]).unwrap();
        let prepared = PreparedSurfaces::from_world(&source);
        let mut world = empty_world();
        world.add_color_surface(1, 1, vec![7; 4]).unwrap();
        prepared.clone().append(&mut world).unwrap();
        let key = world.color_atlas.key;
        assert!(prepared.matches(&world, 1..3));
        assert!(!prepared.matches(&world, 0..2));
        prepared.clone().append(&mut world).unwrap();
        assert!(prepared.matches(&world, 3..5));
        assert_eq!(world.color_atlas.key, key);
        world.surfaces[3].two_sided = !world.surfaces[3].two_sided;
        assert!(!prepared.matches(&world, 3..5));
        texel.worn = [30; 4];
        let mut changed = empty_world();
        changed.add_finish_surface(1, 1, &[texel]).unwrap();
        changed.add_color_surface(1, 1, vec![33; 4]).unwrap();
        assert!(!PreparedSurfaces::from_world(&changed).matches(&world, 1..3));
    }

    #[test]
    fn surface_batch_compares_every_finish_layer() {
        let mut world = empty_world();
        let mut texel = crate::FinishTexel::default();
        let first = world.add_finish_surface(1, 1, &[texel]).unwrap();
        let copy = world.add_finish_surface(1, 1, &[texel]).unwrap();
        assert_eq!(world.surfaces[copy].color, world.surfaces[first].color);
        assert_eq!(world.surfaces[copy].normal, world.surfaces[first].normal);
        texel.dirt[3] = 1;
        texel.params[3] = 2;
        let changed = world.add_finish_surface(1, 1, &[texel]).unwrap();
        assert_ne!(world.surfaces[changed].color, world.surfaces[first].color);
        assert_ne!(world.surfaces[changed].normal, world.surfaces[first].normal);
    }

    #[test]
    fn surface_batch_packs_across_loads_and_restores_pixels_and_free_space() {
        let mut world = empty_world();
        let add = |world: &mut World, value| {
            let index = world.add_color_surface(2048, 8, vec![value; 2048 * 8 * 4]).unwrap();
            world.surfaces[index].color
        };
        let first = add(&mut world, 30);
        world.add_color_surface(512, 4, vec![11; 512 * 4 * 4]).unwrap();
        let mark = world.mark_surfaces();
        let original = world.color_atlas.clone();
        let second = add(&mut world, 180);
        assert_eq!(second, [2048, 0, 2048, 8]);
        assert_eq!(add(&mut world, 30), first);
        assert_eq!(add(&mut world, 180), second);
        let atlas = &world.color_atlas;
        assert_eq!(atlas.height, 12);
        assert_ne!(atlas.key, original.key);
        let mip = crate::material_stream::downsample(atlas.width, atlas.height, &atlas.rgba);
        for row in mip.rgba.chunks_exact(2048 * 4).take(4) {
            assert!(row[..1024 * 4].iter().all(|&v| v == 30));
            assert!(row[1024 * 4..].iter().all(|&v| v == 180));
        }
        assert_eq!(add(&mut world, 90), [0, 12, 2048, 8]);
        world.restore_surfaces(mark);
        assert_eq!(world.color_atlas.key, original.key);
        assert!(world.color_atlas.rgba == original.rgba);
        assert_eq!(add(&mut world, 77), second);
    }

    #[test]
    fn edited_shelves_match_the_full_atlas_after_restoring_and_replacing_gear() {
        let mut world = empty_world();
        let add = |world: &mut World, w, h, byte| {
            let len = usize::try_from(w * h * 4).unwrap();
            world.add_color_surface(w, h, vec![byte; len]).unwrap();
            let atlas = &world.color_atlas;
            let full = MaterialAtlas::from_rgba(atlas.width, atlas.height, atlas.rgba.to_vec());
            assert_eq!(atlas.key, full.key);
        };
        add(&mut world, 32, 17, 43);
        add(&mut world, 64, 97, 125);
        let mark = world.mark_surfaces();
        add(&mut world, 32, 17, 177);
        let previous = world.color_atlas.key;
        world.restore_surfaces(mark);
        add(&mut world, 32, 17, 178);
        assert_ne!(world.color_atlas.key, previous);
    }

    #[test]
    fn surface_batch_does_not_reuse_padding_after_atlas_replacement() {
        let mut world = empty_world();
        world.add_color_surface(1, 1, vec![23; 4]).unwrap();
        let row = usize::try_from(SHELF_WIDTH).unwrap() * 4;
        world.color_atlas = MaterialAtlas::from_rgba(SHELF_WIDTH, 1, vec![71; row]);
        let i = world.add_color_surface(1, 1, vec![35; 4]).unwrap();
        assert_eq!(world.surfaces[i].color, [0, 1, 1, 1]);
        assert!(world.color_atlas.rgba[..row].iter().all(|&v| v == 71));
    }

    #[test]
    fn surface_batch_reuses_rows_and_hashes_the_final_pixels() {
        let mut world = empty_world();
        let row = usize::try_from(SHELF_WIDTH).unwrap() * 4;
        let _ = world.add_color_surface(1, 1, vec![41; 4]);
        world.color_atlas.rgba.make_mut().reserve(row * 2);
        let storage = world.color_atlas.rgba.as_ptr();
        let previous_key = world.color_atlas.key;
        let texel = crate::FinishTexel {
            baked: [5; 4],
            clean: [6; 4],
            worn: [7; 4],
            dirt: [8; 4],
            normal: [9; 4],
            params: [10; 4],
        };
        let index = world.batch_surfaces(|batch| {
            assert_eq!(batch.add_pbr_surface(
                (2, 1, vec![3; 8]), Some((1, 1, vec![4; 4])), 0.8, 0.2, MAT_PBR
            ), Some(1));
            let last = batch.add_finish_surface(1, 1, &[texel]);
            assert_eq!(batch.color.key, previous_key);
            assert_eq!(batch.normal.key, 0);
            last
        });
        assert_eq!(index, Some(2));
        assert_eq!(world.color_atlas.rgba.as_ptr(), storage);
        assert_eq!(world.surfaces[1].color, [0, 1, 2, 1]);
        assert_eq!(world.surfaces[1].material_flags, MAT_PBR);
        assert_eq!(world.surfaces[2].color, [0, 2, 1, 1]);
        assert_eq!(world.surfaces[2].normal, [0, 1, 1, 1]);
        assert!(world.surfaces[2].set_finish(Some([0.25, 0.75])));
        let mut color = vec![0; row * 3];
        color[..4].fill(41);
        color[row..row + 8].fill(3);
        color[2 * row..2 * row + 16].copy_from_slice(&[[5; 4], [6; 4], [7; 4], [8; 4]].concat());
        let mut normal = vec![0; row * 2];
        normal[..4].fill(4);
        normal[row..row + 8].copy_from_slice(&[[9; 4], [10; 4]].concat());
        for (atlas, height, bytes) in [(&world.color_atlas, 3, color), (&world.normal_atlas, 2, normal)] {
            assert!(atlas.rgba.as_slice() == bytes);
            assert_eq!(atlas.key, MaterialAtlas::from_rgba(SHELF_WIDTH, height, bytes).key);
        }
    }

    #[test]
    fn surface_batch_keeps_prior_rows_when_widening_a_compact_atlas() {
        let mut world = empty_world();
        world.color_atlas = MaterialAtlas::from_rgba(1, 2, vec![101, 102, 103, 104, 5, 6, 7, 8]);
        let index = world.add_color_surface(1, 1, vec![9; 4]).unwrap();
        let stride = usize::try_from(SHELF_WIDTH).unwrap() * 4;
        assert_eq!(world.surfaces[index].color, [0, 2, 1, 1]);
        assert_eq!(&world.color_atlas.rgba[stride..stride + 4], &[5, 6, 7, 8]);
        assert_eq!(&world.color_atlas.rgba[2 * stride..2 * stride + 4], &[9; 4]);
    }

    #[test]
    fn surface_batch_rejects_a_bad_normal_before_appending_colour() {
        let mut world = empty_world();
        world.batch_surfaces(|batch| {
            assert_eq!(batch.add_color_surface(1, 1, vec![13; 4]), Some(0));
            assert_eq!(batch.add_pbr_surface(
                (1, 1, vec![17; 4]), Some((2, 1, vec![0; 4])), 0.8, 0.2, MAT_PBR
            ), None);
        });
        assert_eq!(world.surfaces.len(), 1);
        assert_eq!(world.color_atlas.height, 1);
        assert_ne!(world.color_atlas.key, 0);
        assert_eq!(world.normal_atlas.key, 0);
    }

    #[test]
    fn a_textured_metal_keeps_its_base_colour_in_the_atlas() {
        let scene = textured_quad(1.0, genos_load::AlphaMode::Opaque);
        let mut world = empty_world();
        world.add_gltf(&scene, &identity_pose(), false);
        assert_eq!(
            world.color_atlas.rgba[0], 255,
            "base colour stays in the atlas"
        );
        assert_eq!(world.color_atlas.rgba[1], 0);
        assert_eq!(world.color_atlas.rgba[2], 0);
        let surface = world.objects.iter().find_map(|object| {
            if let DrawKind::Mesh { surface, .. } = &object.kind {
                *surface
            } else {
                None
            }
        });
        let Some(surface) = surface else {
            panic!("not a mesh");
        };
        let surface = world.surfaces[surface];
        assert_eq!(surface.metallic, 1.0);
        assert_ne!(surface.material_flags & crate::world::MAT_BASE, 0);
    }

    #[test]
    fn pavement_follows_the_instance_when_meshes_share_one_material() {
        let mut scene = textured_quad(0., AlphaMode::Opaque);
        scene.instances.resize(3, scene.instances[0].clone());
        scene.materials[0].name = Some("Pavement grey drained".into());
        for (instance, name) in scene.instances.iter_mut().zip(["trail.dirt.ground", "road.drain=70.asphalt.ground", "path"]) {
            instance.node_name = Some(name.into());
        }
        for stream in [false, true] {
            let mut world = empty_world();
            let parts: Vec<_> = world.terrain_parts(&scene, stream).collect();
            assert_eq!(parts.len(), 3);
            for (instance, id) in parts {
                let DrawKind::Mesh { surface: Some(slot), .. } = world.objects[id].kind else {
                    panic!("missing surface");
                };
                let flags = world.surfaces[slot].material_flags;
                assert_eq!(flags & crate::world::MAT_PAVEMENT != 0, instance != 0);
                assert_eq!(world.surfaces[slot].drain_percent, [0, 70, 100][instance]);
            }
        }
    }

    #[test]
    fn repeated_instances_share_only_identical_material_pixels() {
        let mut scene = textured_quad(0., AlphaMode::Opaque);
        let mut world = empty_world();
        let mut add = |scene: &GltfScene| {
            let (_, id) = world.add_gltf_instances(scene, &identity_pose(), false).next().unwrap();
            let DrawKind::Mesh { surface: Some(slot), .. } = world.objects[id].kind else {
                panic!("missing material");
            };
            (world.color_atlas.height, world.surfaces[slot].color)
        };
        let first = add(&scene);
        assert_eq!(add(&scene), first);
        scene.images[0].pixels[4] = 255;
        let changed = add(&scene);
        assert_ne!(changed.1, first.1);
        assert_eq!(add(&scene), changed);
    }

    #[test]
    fn a_second_gltf_appends_a_shelf_under_the_first() {
        let scene = textured_quad(0.0, genos_load::AlphaMode::Opaque);
        let mut world = empty_world();
        world.add_gltf(&scene, &identity_pose(), false);
        let first = world.color_atlas.height;
        world.add_gltf(&scene, &identity_pose(), false);
        let DrawKind::Mesh { surface, .. } = &world.objects.last().unwrap().kind else {
            panic!("not a mesh");
        };
        assert!(world.surfaces[surface.unwrap()].color[1] >= first);
    }

    #[test]
    #[should_panic(expected = "80 m")]
    fn a_centimetre_scale_mesh_is_refused() {
        use genos_load::{GltfMesh, MeshInstance};
        let mut scene = genos_load::GltfScene::default();
        scene.meshes.push(GltfMesh {
            name: None,
            primitives: vec![genos_load::Primitive {
                positions: vec![[0.0, 0.0, 0.0], [100.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                indices: vec![0, 1, 2],
                ..genos_load::Primitive::default()
            }],
        });
        scene.instances.push(MeshInstance {
            mesh: 0,
            node_name: None,
            transform: identity_pose(),
            skin: None,
        });
        empty_world().add_gltf(&scene, &identity_pose(), false);
    }
}
