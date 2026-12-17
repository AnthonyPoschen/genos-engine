//! glTF scenes, OBJ triangles, and the import document the cook reads.

use std::path::Path;

use genos_load::{
    sha256, AlphaMode, Clip, FileSource, GltfMesh, GltfScene, Image, ImportDoc, Joint,
    Mesh as ObjMesh, MeshInstance, Note, PbrMaterial, Primitive, Skin, TextureSlot, IDENTITY_BIND,
};

use crate::error::{bad, SourceError};
use crate::model::{
    prepared, KeptJson, MapSlot, SlotRef, SourceAsset, SourceChannel, SourceClip, SourceInstance,
    SourceJoint, SourceMaterial, SourceMesh, SourceNote, SourcePrimitive, SourceRig, SourceTexture,
};

const IDENTITY: [f32; 16] = IDENTITY_BIND;

/// Read a glTF, GLB, or OBJ file into a source asset.
///
/// `flat` is the text material for an OBJ file. A glTF file ignores it and
/// refuses it.
///
/// # Errors
///
/// The file does not load, `flat` is set for a glTF file, or the result fails
/// validation.
pub fn import_path(path: &Path, flat: Option<&Path>) -> Result<SourceAsset, SourceError> {
    let ext = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
    match ext {
        "obj" => {
            let mesh = genos_load::load_mesh(&FileSource::new(path))
                .map_err(|err| bad(err.to_string()))?;
            let material = match flat {
                Some(path) => Some(
                    genos_load::load_material(&FileSource::new(path))
                        .map_err(|err| bad(err.to_string()))?,
                ),
                None => None,
            };
            from_triangles(&mesh, material.as_ref())
        }
        "gltf" | "glb" => {
            if flat.is_some() {
                return Err(bad("--material is for obj"));
            }
            from_import(&genos_load::import_file(path).map_err(|err| bad(err.to_string()))?)
        }
        _ => Err(bad("file")),
    }
}

/// Build a source asset from a decoded scene.
///
/// # Errors
///
/// An index points past its list, or the result fails validation.
pub fn from_scene(scene: &GltfScene) -> Result<SourceAsset, SourceError> {
    let mut asset = SourceAsset {
        name: scene
            .meshes
            .iter()
            .find_map(|mesh| mesh.name.clone())
            .or_else(|| {
                scene
                    .instances
                    .iter()
                    .find_map(|instance| instance.node_name.clone())
            })
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "asset".to_owned()),
        skin_notes: scene.skin_notes.clone(),
        ..SourceAsset::default()
    };
    for (index, image) in scene.images.iter().enumerate() {
        asset.textures.push(SourceTexture {
            id: ident("tex", index)?,
            width: image.width,
            height: image.height,
            rgba: image.pixels.clone(),
        });
    }
    for (index, material) in scene.materials.iter().enumerate() {
        asset.materials.push(SourceMaterial {
            id: ident("mat", index)?,
            name: material.name.clone(),
            albedo: material.base_color,
            metallic: material.metallic,
            roughness: material.roughness,
            emissive: material.emissive,
            emissive_strength: material.emissive_strength,
            alpha: material.alpha_mode,
            double_sided: material.double_sided,
            slots: slots_of(material)?,
        });
    }
    asset.meshes = meshes_of(scene)?;
    asset.rigs = rigs_of(scene)?;
    asset.clips = clips_of(scene)?;
    asset.instances = instances_of(scene)?;
    prepared(&asset)?;
    Ok(asset)
}

fn ident_skin(index: usize) -> Result<String, SourceError> {
    ident("r", index)
}

fn meshes_of(scene: &GltfScene) -> Result<Vec<SourceMesh>, SourceError> {
    let mut meshes = Vec::new();
    for (index, mesh) in scene.meshes.iter().enumerate() {
        let mut primitives = Vec::new();
        for (primitive_index, primitive) in mesh.primitives.iter().enumerate() {
            primitives.push(SourcePrimitive {
                id: ident("p", primitive_index)?,
                material: primitive
                    .material
                    .map(|slot| ident("mat", slot))
                    .transpose()?,
                positions: primitive.positions.clone(),
                normals: primitive.normals.clone(),
                uvs: stored_uvs(primitive),
                tangents: primitive.tangents.clone(),
                indices: primitive.indices.clone(),
                joints: primitive.joints.clone(),
                weights: primitive.weights.clone(),
            });
        }
        meshes.push(SourceMesh {
            id: ident("m", index)?,
            name: mesh.name.clone(),
            primitives,
        });
    }
    Ok(meshes)
}

fn stored_uvs(primitive: &Primitive) -> Vec<Vec<[f32; 2]>> {
    if primitive.texcoord_sets.is_empty() && !primitive.texcoords.is_empty() {
        vec![primitive.texcoords.clone()]
    } else {
        primitive.texcoord_sets.clone()
    }
}

fn rigs_of(scene: &GltfScene) -> Result<Vec<SourceRig>, SourceError> {
    let mut rigs = Vec::new();
    for (index, skin) in scene.skins.iter().enumerate() {
        rigs.push(SourceRig {
            id: ident("r", index)?,
            name: skin.name.clone(),
            joints: skin.joints.iter().map(joint_of).collect(),
            notes: skin.notes.clone(),
        });
    }
    Ok(rigs)
}

fn joint_of(joint: &genos_load::Joint) -> SourceJoint {
    SourceJoint {
        name: joint.name.clone(),
        parent: joint.parent,
        translation: joint.translation,
        rotation: joint.rotation,
        scale: joint.scale,
        inverse_bind: joint.inverse_bind,
        ancestor: joint.ancestor,
        node: joint.node,
    }
}

fn clips_of(scene: &GltfScene) -> Result<Vec<SourceClip>, SourceError> {
    let mut clips = Vec::new();
    for (index, clip) in scene.clips.iter().enumerate() {
        clips.push(SourceClip {
            id: ident("c", index)?,
            name: clip.name.clone(),
            rig: ident("r", clip.skin)?,
            duration: clip.duration,
            animation: clip.animation,
            channels: clip.channels.iter().map(channel_of).collect(),
        });
    }
    Ok(clips)
}

fn channel_of(channel: &genos_load::Channel) -> SourceChannel {
    SourceChannel {
        joint: channel.joint,
        path: channel.path,
        interpolation: channel.interpolation,
        times: channel.times.clone(),
        values: channel.values.clone(),
    }
}

fn instances_of(scene: &GltfScene) -> Result<Vec<SourceInstance>, SourceError> {
    let mut instances = Vec::new();
    for instance in &scene.instances {
        instances.push(SourceInstance {
            mesh: ident("m", instance.mesh)?,
            rig: instance.skin.map(ident_skin).transpose()?,
            node: instance.node_name.clone(),
            transform: instance.transform,
        });
    }
    Ok(instances)
}

/// Build a source asset from an import, keeping its notes and dropped JSON.
///
/// # Errors
///
/// The import has no scene, or [`from_scene`] failed.
pub fn from_import(doc: &ImportDoc) -> Result<SourceAsset, SourceError> {
    let scene = doc
        .scene
        .as_ref()
        .ok_or_else(|| bad("import has no scene"))?;
    let mut asset = from_scene(scene)?;
    asset.notes = doc
        .notes
        .iter()
        .map(|note| SourceNote {
            support: note.support,
            path: note.path.clone(),
            feature: note.feature.clone(),
        })
        .collect();
    asset.kept = doc
        .kept
        .iter()
        .map(|(path, json)| KeptJson {
            path: path.clone(),
            json: json.clone(),
        })
        .collect();
    prepared(&asset)?;
    Ok(asset)
}

/// Build a source asset from OBJ triangles.
///
/// One primitive per distinct `usemtl` name and attribute combination, in
/// first-seen order. Corners are not welded. With no `flat` colour the albedo
/// is white, metallic is 0 and roughness is 1, because an OBJ file has no
/// metalness and a metallic factor of 1 would shade black under Lambert.
/// `flat`, when present, sets that albedo on every material. A texture file
/// name is kept as an unsupported note: this path has no pixels to store.
///
/// # Errors
///
/// The mesh has no triangles, or the result fails validation.
pub fn from_triangles(
    mesh: &ObjMesh,
    flat: Option<&genos_load::Material>,
) -> Result<SourceAsset, SourceError> {
    if mesh.triangles.is_empty() {
        return Err(bad("no triangles"));
    }
    let groups = group_triangles(mesh)?;
    let albedo = flat.map_or([1.0, 1.0, 1.0, 1.0], |material| {
        [material.color[0], material.color[1], material.color[2], 1.0]
    });
    let (materials, primitives) = primitives_of(&groups, albedo)?;
    let mut notes = Vec::new();
    if let Some(name) = flat.and_then(|material| material.texture.clone()) {
        notes.push(SourceNote {
            support: genos_load::Support::LoadedUnsupported,
            path: "texture".to_owned(),
            feature: name,
        });
    }
    let asset = SourceAsset {
        name: "mesh".to_owned(),
        meshes: vec![SourceMesh {
            id: ident("m", 0)?,
            name: None,
            primitives,
        }],
        materials,
        instances: vec![SourceInstance {
            mesh: ident("m", 0)?,
            rig: None,
            node: None,
            transform: IDENTITY,
        }],
        notes,
        ..SourceAsset::default()
    };
    prepared(&asset)?;
    Ok(asset)
}

fn group_triangles(mesh: &ObjMesh) -> Result<Vec<Group>, SourceError> {
    let mut groups: Vec<Group> = Vec::new();
    for triangle in &mesh.triangles {
        let key = (
            triangle.material.clone(),
            triangle.normals.is_some(),
            triangle.texcoords.is_some(),
        );
        if !groups.iter().any(|group| group.key == key) {
            groups.push(Group {
                key: key.clone(),
                positions: Vec::new(),
                normals: Vec::new(),
                uvs: Vec::new(),
                indices: Vec::new(),
            });
        }
        let group = groups
            .iter_mut()
            .find(|group| group.key == key)
            .ok_or_else(|| bad("group"))?;
        let base = u32::try_from(group.positions.len()).map_err(|_| bad("vertices"))?;
        push_corner(group, triangle, 0);
        push_corner(group, triangle, 1);
        push_corner(group, triangle, 2);
        group.indices.extend([base, base + 1, base + 2]);
    }
    Ok(groups)
}

fn push_corner(group: &mut Group, triangle: &genos_load::Triangle, corner: usize) {
    let Some(position) = triangle.positions.get(corner) else {
        return;
    };
    group.positions.push(*position);
    if let Some(normals) = triangle.normals {
        if let Some(normal) = normals.get(corner) {
            group.normals.push(*normal);
        }
    }
    if let Some(uvs) = triangle.texcoords {
        if let Some(uv) = uvs.get(corner) {
            group.uvs.push(*uv);
        }
    }
}

fn primitives_of(
    groups: &[Group],
    albedo: [f32; 4],
) -> Result<(Vec<SourceMaterial>, Vec<SourcePrimitive>), SourceError> {
    let mut materials = Vec::new();
    let mut primitives = Vec::new();
    let mut material_of: Vec<(Option<String>, String)> = Vec::new();
    for (index, group) in groups.iter().enumerate() {
        let material_id = if let Some(id) = material_of
            .iter()
            .find(|(name, _)| name == &group.key.0)
            .map(|(_, id)| id.clone())
        {
            id
        } else {
            let id = ident("mat", material_of.len())?;
            material_of.push((group.key.0.clone(), id.clone()));
            materials.push(flat_material(id.clone(), group.key.0.clone(), albedo));
            id
        };
        primitives.push(SourcePrimitive {
            id: ident("p", index)?,
            material: Some(material_id),
            positions: group.positions.clone(),
            normals: group.normals.clone(),
            uvs: if group.uvs.is_empty() {
                Vec::new()
            } else {
                vec![group.uvs.clone()]
            },
            tangents: Vec::new(),
            indices: group.indices.clone(),
            joints: Vec::new(),
            weights: Vec::new(),
        });
    }
    Ok((materials, primitives))
}

fn flat_material(id: String, name: Option<String>, albedo: [f32; 4]) -> SourceMaterial {
    SourceMaterial {
        id,
        name,
        albedo,
        metallic: 0.0,
        roughness: 1.0,
        emissive: [0.0; 3],
        emissive_strength: 1.0,
        alpha: AlphaMode::Opaque,
        double_sided: false,
        slots: Vec::new(),
    }
}

struct Group {
    key: (Option<String>, bool, bool),
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

/// The scene a cook reads. Mips and residency are left empty; the cook builds them.
///
/// # Errors
///
/// The asset fails validation, or an id does not resolve.
pub fn to_scene(asset: &SourceAsset) -> Result<GltfScene, SourceError> {
    let asset = prepared(asset)?;
    let mut scene = GltfScene::default();
    for texture in &asset.textures {
        scene.images.push(Image {
            width: texture.width,
            height: texture.height,
            pixels: texture.rgba.clone(),
        });
    }
    for material in &asset.materials {
        scene.materials.push(material_to_pbr(material, &asset)?);
    }
    for mesh in &asset.meshes {
        let mut primitives = Vec::new();
        for primitive in &mesh.primitives {
            let texcoords = primitive
                .uvs
                .first()
                .filter(|set| !set.is_empty())
                .cloned()
                .unwrap_or_default();
            primitives.push(Primitive {
                positions: primitive.positions.clone(),
                normals: primitive.normals.clone(),
                texcoords,
                texcoord_sets: primitive.uvs.clone(),
                colors: Vec::new(),
                tangents: primitive.tangents.clone(),
                indices: primitive.indices.clone(),
                material: match &primitive.material {
                    Some(id) => Some(index_of(
                        asset.materials.iter().map(|item| item.id.as_str()),
                        id,
                    )?),
                    None => None,
                },
                joints: primitive.joints.clone(),
                weights: primitive.weights.clone(),
            });
        }
        scene.meshes.push(GltfMesh {
            name: mesh.name.clone(),
            primitives,
        });
    }
    for rig in &asset.rigs {
        scene.skins.push(Skin {
            name: rig.name.clone(),
            joints: rig
                .joints
                .iter()
                .map(|joint| Joint {
                    name: joint.name.clone(),
                    parent: joint.parent,
                    inverse_bind: joint.inverse_bind,
                    translation: joint.translation,
                    rotation: joint.rotation,
                    scale: joint.scale,
                    ancestor: joint.ancestor,
                    node: joint.node,
                })
                .collect(),
            notes: rig.notes.clone(),
        });
    }
    for clip in &asset.clips {
        scene.clips.push(Clip {
            name: clip.name.clone(),
            duration: clip.duration,
            skin: index_of(asset.rigs.iter().map(|rig| rig.id.as_str()), &clip.rig)?,
            animation: clip.animation,
            channels: clip
                .channels
                .iter()
                .map(|channel| genos_load::Channel {
                    joint: channel.joint,
                    path: channel.path,
                    interpolation: channel.interpolation,
                    times: channel.times.clone(),
                    values: channel.values.clone(),
                })
                .collect(),
        });
    }
    for instance in &asset.instances {
        scene.instances.push(MeshInstance {
            mesh: index_of(
                asset.meshes.iter().map(|mesh| mesh.id.as_str()),
                &instance.mesh,
            )?,
            node_name: instance.node.clone(),
            transform: instance.transform,
            skin: match &instance.rig {
                Some(id) => Some(index_of(asset.rigs.iter().map(|rig| rig.id.as_str()), id)?),
                None => None,
            },
        });
    }
    scene.skin_notes = asset.skin_notes;
    Ok(scene)
}

/// The import document `genos_cook::cook` already accepts.
///
/// The manifest bytes are the source, and every sidecar is an external.
/// `asset_id` is the SHA-256 of the manifest, which names every sidecar hash,
/// so a texel change changes the id.
///
/// # Errors
///
/// Encoding failed.
pub fn to_import(asset: &SourceAsset) -> Result<ImportDoc, SourceError> {
    let files = crate::encode::encode_files(asset)?;
    let scene = to_scene(asset)?;
    let source = files
        .iter()
        .find(|(path, _)| path == "asset.gsrc")
        .map(|(_, bytes)| bytes.clone())
        .ok_or_else(|| bad("manifest"))?;
    let externals = files
        .into_iter()
        .filter(|(path, _)| path != "asset.gsrc")
        .collect();
    let notes = asset
        .notes
        .iter()
        .map(|note| Note {
            path: note.path.clone(),
            feature: note.feature.clone(),
            support: note.support,
        })
        .collect();
    let kept = asset
        .kept
        .iter()
        .map(|kept| (kept.path.clone(), kept.json.clone()))
        .collect();
    Ok(ImportDoc {
        asset_id: sha256(&source),
        source,
        externals,
        scene: Some(scene),
        notes,
        kept,
    })
}

fn material_to_pbr(
    material: &SourceMaterial,
    asset: &SourceAsset,
) -> Result<PbrMaterial, SourceError> {
    let mut out = PbrMaterial {
        name: material.name.clone(),
        base_color: material.albedo,
        metallic: material.metallic,
        roughness: material.roughness,
        emissive: material.emissive,
        emissive_strength: material.emissive_strength,
        alpha_mode: material.alpha,
        double_sided: material.double_sided,
        ..PbrMaterial::default()
    };
    for slot in &material.slots {
        let Some(texture_id) = &slot.texture else {
            continue;
        };
        let image = index_of(
            asset.textures.iter().map(|texture| texture.id.as_str()),
            texture_id,
        )?;
        let tex = TextureSlot {
            image,
            texcoord: slot.set,
            sampler: slot.sampler,
            scale: slot.scale,
        };
        match slot.slot {
            MapSlot::Albedo => out.base_color_texture = Some(tex),
            MapSlot::Normal => out.normal_texture = Some(tex),
            MapSlot::Orm => {
                let mut packed = tex;
                packed.scale = 1.0;
                out.metallic_roughness_texture = Some(packed);
                out.occlusion_texture = Some(packed);
            }
            MapSlot::MetallicRoughness => out.metallic_roughness_texture = Some(tex),
            MapSlot::Occlusion => out.occlusion_texture = Some(tex),
            MapSlot::Emissive => out.emissive_texture = Some(tex),
        }
    }
    Ok(out)
}

fn slots_of(material: &PbrMaterial) -> Result<Vec<SlotRef>, SourceError> {
    let mut slots = Vec::new();
    if let Some(tex) = material.base_color_texture {
        slots.push(slot_ref(MapSlot::Albedo, tex)?);
    }
    if let Some(tex) = material.normal_texture {
        slots.push(slot_ref(MapSlot::Normal, tex)?);
    }
    match (
        material.metallic_roughness_texture,
        material.occlusion_texture,
    ) {
        (Some(roughness), Some(occlusion)) if same_orm(roughness, occlusion) => {
            slots.push(slot_ref(MapSlot::Orm, roughness)?);
        }
        (roughness, occlusion) => {
            if let Some(tex) = roughness {
                slots.push(slot_ref(MapSlot::MetallicRoughness, tex)?);
            }
            if let Some(tex) = occlusion {
                slots.push(slot_ref(MapSlot::Occlusion, tex)?);
            }
        }
    }
    if let Some(tex) = material.emissive_texture {
        slots.push(slot_ref(MapSlot::Emissive, tex)?);
    }
    Ok(slots)
}

fn same_orm(roughness: TextureSlot, occlusion: TextureSlot) -> bool {
    roughness.image == occlusion.image
        && roughness.texcoord == occlusion.texcoord
        && roughness.sampler == occlusion.sampler
        && roughness.scale.to_bits() == 1.0f32.to_bits()
        && occlusion.scale.to_bits() == 1.0f32.to_bits()
}

fn slot_ref(slot: MapSlot, tex: TextureSlot) -> Result<SlotRef, SourceError> {
    Ok(SlotRef {
        slot,
        texture: Some(ident("tex", tex.image)?),
        set: tex.texcoord,
        scale: tex.scale,
        sampler: tex.sampler,
    })
}

fn ident(prefix: &str, index: usize) -> Result<String, SourceError> {
    let number = u32::try_from(index).map_err(|_| bad("index"))?;
    Ok(format!("{prefix}{number}"))
}

fn index_of<'a>(ids: impl Iterator<Item = &'a str>, id: &str) -> Result<usize, SourceError> {
    ids.enumerate()
        .find(|(_, have)| *have == id)
        .map(|(index, _)| index)
        .ok_or_else(|| bad(format!("unknown id {id}")))
}
