//! Submit plant species with screen-space detail selection.
use super::{
    BoneDualQuat, CachedFoliageMeta, DrawKind, MAT_BASE, MAT_PBR, NaniteMaterialDesc,
    NanitePlantInput, NaniteWorldCompiler, PlantBatchSubmission, PlantPlacement, PoolEntry,
    PoolKey, World, build_foliage_clusters, cluster_payload_bytes, wind_bucket_base,
};
use crate::foliage::nanite_foliage::{CachedFoliageMesh, reduced};
use crate::foliage::spatial::BatchKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TreeLevel {
    Full,
    Reduced(usize),
    Impostor,
}

const TREE_KEYS: [u64; 2] = [0x5452_4545_0000_0100, 0x5452_4545_0000_0200];

fn tree_level(
    root: [f32; 3], distance: f32, extent: f32, focal_px: f32, clusters: u32,
) -> TreeLevel {
    let nearest = distance - extent;
    if nearest <= 48. || extent <= 0. || focal_px <= 0. {
        return TreeLevel::Full;
    }
    let seed = root[0].to_bits().rotate_left(13) ^ root[2].to_bits();
    let rank = f32::from(
        u16::try_from(seed.wrapping_mul(0x9e37_79b9) >> 16).unwrap_or_default(),
    ) / 65535.;
    let projected = extent * focal_px;
    if projected < nearest * (7. + 5. * rank) {
        return TreeLevel::Impostor;
    }
    // Keep the nearest possible edge in the finer level. Both eyes and
    // the scope use the highest requested pixel density for this root.
    if clusters >= 12 && projected < nearest * (60. + 16. * rank) {
        TreeLevel::Reduced(1)
    } else if clusters >= 12 && projected < nearest * (180. + 40. * rank) {
        TreeLevel::Reduced(0)
    } else {
        TreeLevel::Full
    }
}

// Keep a real mesh near the player. Test the nearest edge against the
// highest pixel density requested by the camera and scope together.
fn shrub_level(depth: f32, extent: f32, focal: f32) -> TreeLevel {
    let nearest = depth - extent;
    if nearest <= 48. || extent <= 0. || focal <= 0. {
        return TreeLevel::Full;
    }
    let span = extent * focal;
    if span <= 16. * nearest {
        TreeLevel::Impostor
    } else if span <= 18. * nearest {
        TreeLevel::Reduced(2)
    } else if span <= 40. * nearest {
        TreeLevel::Reduced(1)
    } else if span <= 80. * nearest {
        TreeLevel::Reduced(0)
    } else {
        TreeLevel::Full
    }
}

struct TreeSource<'a> {
    wind_focal: f32,
    source: &'a DrawKind,
    first: usize,
    forward: [f32; 3],
}

pub(super) struct TreeJob {
    key: u64,
    handle: std::thread::JoinHandle<CachedFoliageMesh>,
}

impl NaniteWorldCompiler {
    fn request_tree_level(&mut self, key: u64, source: &TreeSource<'_>, count: usize, level: usize) {
        const MAX_TREE_JOBS: usize = 2;
        if self.tree_jobs.len() >= MAX_TREE_JOBS || self.tree_jobs.iter().any(|job| job.key == key) {
            return;
        }
        let DrawKind::Mesh { vertices, normals, colors, .. } = source.source else {
            return;
        };
        let (vertices, normals, colors) = (vertices.clone(), normals.clone(), colors.clone());
        let start = source.first;
        let end = start + count;
        if let Ok(handle) = std::thread::Builder::new().name("nanite-tree".into()).spawn(move || {
            reduced::tree(
                &vertices[start..end],
                &normals[start.min(normals.len())..end.min(normals.len())],
                &colors[start.min(colors.len())..end.min(colors.len())],
                level,
            ).with_visibility()
        }) {
            self.tree_jobs.push(TreeJob { key, handle });
        }
    }

    pub(super) fn accept_tree_level(&mut self) {
        // Limit uploads to one completed level per frame. Until then the
        // full tree preserves gaps, silhouettes and all of its placements.
        if let Some(slot) = self.tree_jobs.iter().position(|job| job.handle.is_finished()) {
            let job = self.tree_jobs.swap_remove(slot);
            if let Ok(built) = job.handle.join() {
                self.install_plant(job.key, built);
            }
        }
    }
}

fn plant_material(input: &NanitePlantInput<'_>, kind: BatchKind) -> NaniteMaterialDesc {
    let mut material = NaniteMaterialDesc::from_world_surface(
        input.color,
        input.emission,
        [0.0; 4],
        [0.0; 4],
        input.roughness,
        input.metallic,
        input.material_flags | MAT_BASE | MAT_PBR,
        true,
        0.0,
    );

    // The two bits select surface detail and thin-sheet lighting independently.
    if kind == BatchKind::Rock {
        material.extra_flags[1] = 4;
    } else if kind != BatchKind::Rigid {
        let detail = crate::gate::guard(crate::gate::LEAF_DETAIL);
        let light = crate::gate::guard(crate::gate::LEAF_LIGHT);
        material.extra_flags[1] = u32::from(detail) | (u32::from(light) << 1);
    }
    material
}

impl NaniteWorldCompiler {
    /// Submit plant meshes or resident directional views of distant crowns.
    /// Returns the number of placements accepted.
    pub(crate) fn push_plant_batch(
        &mut self,
        world: &World,
        input: &NanitePlantInput<'_>,
    ) -> usize {
        if input.placements.is_empty() {
            return 0;
        }
        let Some(source @ DrawKind::Mesh {
            vertices,
            normals,
            colors,
            surface,
            ..
        }) = input
            .obj_index
            .and_then(|i| world.objects.get(i))
            .map(|o| &o.kind)
        else {
            return 0;
        };
        if vertices.is_empty() {
            return 0;
        }

        let batch = surface.and_then(|slot| world.plants.get(&slot));
        let kind = batch.map_or(BatchKind::Plant, |b| b.kind);
        let mut material = plant_material(input, kind);
        let lod_scale = input.obj_index.map_or(1., |i| world.lod_scale(i));
        let focal_px = input.focal_px * lod_scale;
        let is_branched = input.branches.head > 0 || input.branches.tail > 0;
        let total = input.placements.len();
        if !is_branched {
            let albedo = batch.map_or_else(
                || crate::foliage::plants::Albedo::from_faces(vertices, colors),
                |b| b.albedo,
            );
            material.extra_flags[2..].copy_from_slice(&albedo.halves);
            return self.push_plant_slice(
                input.key,
                vertices,
                normals,
                colors,
                input.object_id,
                material,
                input.placements,
                input.eye,
                focal_px,
                kind,
                Some(&TreeSource { wind_focal: input.focal_px, source, first: 0, forward: input.forward }),
            );
        }

        let alt_count = usize::try_from(input.branches.alternate)
            .unwrap_or(0)
            .min(total);
        let orig_count = total.saturating_sub(alt_count);
        let head = usize::try_from(input.branches.head)
            .unwrap_or(0)
            .min(vertices.len());
        let tail = usize::try_from(input.branches.tail)
            .unwrap_or(0)
            .min(vertices.len());
        let orig_end = vertices.len().saturating_sub(tail);
        let [original, alternate] = surface.and_then(|slot| world.plant_branches.get(&slot))
            .map_or_else(
                || crate::foliage::plants::Albedo::forks(vertices, colors, head, tail),
                |branches| branches.voxel_colors,
            );

        let mut accepted = 0_usize;
        if orig_count > 0 && orig_end > 0 {
            material.extra_flags[2..].copy_from_slice(&original);
            accepted += self.push_plant_slice(
                input.key ^ 0x51A0_0001,
                &vertices[..orig_end],
                &normals[..orig_end.min(normals.len())],
                &colors[..orig_end.min(colors.len())],
                input.object_id,
                material,
                &input.placements[..orig_count],
                input.eye,
                focal_px,
                kind,
                Some(&TreeSource { wind_focal: input.focal_px, source, first: 0, forward: input.forward }),
            );
        }
        if alt_count > 0 && head < vertices.len() {
            material.extra_flags[2..].copy_from_slice(&alternate);
            accepted += self.push_plant_slice(
                input.key ^ 0x51A0_0002,
                &vertices[head..],
                &normals[head.min(normals.len())..],
                &colors[head.min(colors.len())..],
                input.object_id,
                material,
                &input.placements[orig_count..],
                input.eye,
                focal_px,
                kind,
                Some(&TreeSource { wind_focal: input.focal_px, source, first: head, forward: input.forward }),
            );
        }
        accepted
    }

    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "internal helper caches a species slice and selects detail for each placement"
    )]
    fn push_plant_slice(
        &mut self,
        cache_key: u64,
        vertices: &[[f32; 3]],
        normals: &[[f32; 3]],
        colors: &[[f32; 3]],
        object_id: u32,
        material: NaniteMaterialDesc,
        placements: &[BoneDualQuat],
        eye: [f32; 3],
        focal_px: f32,
        kind: BatchKind,
        tree_source: Option<&TreeSource<'_>>,
    ) -> usize {
        self.cache_plant(cache_key, || {
            build_foliage_clusters(vertices, normals, colors, 0)
        });
        let Some(meta) = self.foliage_meta_cache.get(&cache_key) else {
            return 0;
        };
        let clusters = meta.tri_slice.cluster_count;
        if clusters == 0 {
            return 0;
        }

        let mut request_views = false;
        let mut tri_placements = Vec::with_capacity(placements.len());
        let mut voxel_placements = Vec::new();
        let mut reduced_placements = [Vec::new(), Vec::new(), Vec::new()];
        for rec in placements {
            let root = [rec.real[0], rec.real[1], rec.real[2]];
            let height = rec.real[3].max(1.0e-3);
            let cos_yaw = rec.dual[0];
            let sin_yaw = rec.dual[1];
            let dx = root[0] - eye[0];
            let dy = root[1] - eye[1];
            let dz = root[2] - eye[2];
            let depth = tree_source.map_or_else(|| (dx * dx + dy * dy + dz * dz).sqrt(), |source| {
                let [x, y, z] = source.forward;
                dx * x + dy * y + dz * z
            });
            let extent = height * meta.voxel_brick.extent;
            let mut tree = match kind {
                BatchKind::Plant if clusters > 1 =>
                    tree_level(root, depth, extent, focal_px, clusters),
                BatchKind::Shrub => shrub_level(depth, extent, focal_px),
                BatchKind::Plant | BatchKind::Grass | BatchKind::Infill | BatchKind::Rigid | BatchKind::Rock => TreeLevel::Full,
            };
            let motion = if matches!(kind, BatchKind::Rigid | BatchKind::Rock) {
                0
            } else {
                super::wind::level(extent, depth,
                    tree_source.map_or(focal_px, |s| s.wind_focal))
            };
            let mut tile = 0;
            if tree == TreeLevel::Impostor {
                if meta.views.is_some() {
                    tile = super::impostors::select([dx, dy, dz], [cos_yaw, sin_yaw], height,
                        &meta.voxel_brick, extent * focal_px / (depth - extent));
                } else {
                    request_views = meta.voxel_cluster_idx.is_some();
                    tree = if kind == BatchKind::Shrub {
                        TreeLevel::Reduced(2)
                    } else if clusters >= 12 {
                        TreeLevel::Reduced(1)
                    } else {
                        TreeLevel::Full
                    };
                }
            }
            let item = PlantPlacement {
                tile,
                root,
                height,
                cos_yaw,
                sin_yaw,
                motion,
                wind_base: if motion == 0 { 0 } else { wind_bucket_base(root, cos_yaw, sin_yaw) },
            };
            // Both views share these placements. The active scope contributes
            // its magnified focal length, promoting the same roots to full detail.
            let projected = height * focal_px;
            let nearest = depth - extent;
            if kind == BatchKind::Infill
                && vertices.len() == 16 * 21
                && projected > 0. && projected < nearest * 26.
            {
                reduced_placements[usize::from(projected < nearest * 10.)].push(item);
            } else {
                match tree {
                    TreeLevel::Impostor => voxel_placements.push(item),
                    TreeLevel::Reduced(level) => reduced_placements[level].push(item),
                    TreeLevel::Full => tri_placements.push(item),
                }
            }
        }
        if let (true, Some(source)) = (request_views, tree_source) {
            self.request_views(cache_key, source.source, source.first, vertices.len());
        }
        let mut accepted = 0;
        for (mut level, group) in reduced_placements.into_iter().enumerate() {
            if group.is_empty() {
                continue;
            }
            let mut key = cache_key
                ^ if kind == BatchKind::Plant {
                    TREE_KEYS[level]
                } else if kind == BatchKind::Shrub {
                    [
                        0x5352_5542_0000_0001,
                        0x5352_5542_0000_0002,
                        0x5352_5542_0000_0003,
                    ][level]
                } else {
                    [0x4752_4153_0000_0001, 0x4752_4153_0000_0002][level]
                };
            if kind == BatchKind::Plant && !self.foliage_meta_cache.contains_key(&key) {
                if let Some(source) = tree_source {
                    self.request_tree_level(key, source, vertices.len(), level);
                }
                let finer = cache_key ^ TREE_KEYS[0];
                if level == 0 || !self.foliage_meta_cache.contains_key(&finer) {
                    tri_placements.extend(group);
                    continue;
                }
                level = 0;
                key = finer;
            }
            self.cache_plant(key, || {
                if kind == BatchKind::Shrub {
                    reduced::shrub(vertices, normals, colors, level)
                } else {
                    reduced::infill(vertices, normals, colors, level == 1)
                }
            });
            if self.foliage_meta_cache.contains_key(&key) {
                accepted += group.len();
                self.frame_plants.push(PlantBatchSubmission {
                    tree_level: (kind == BatchKind::Plant).then_some(level + 1),
                    cache_key: key,
                    object_id,
                    material,
                    tri_placements: group,
                    voxel_placements: Vec::new(),
                });
            } else {
                tri_placements.extend(group);
            }
        }
        if !tri_placements.is_empty() || !voxel_placements.is_empty() {
            accepted += tri_placements.len() + voxel_placements.len();
            self.frame_plants.push(PlantBatchSubmission {
                tree_level: (kind == BatchKind::Plant).then_some(0),
                cache_key,
                object_id,
                material,
                tri_placements,
                voxel_placements,
            });
        }
        accepted
    }

    fn cache_plant(&mut self, cache_key: u64, generate: impl FnOnce() -> CachedFoliageMesh) {
        if self.foliage_meta_cache.contains_key(&cache_key) {
            if let Some(entry) = self.pool_map.get_mut(&PoolKey::FoliageTri(cache_key)) {
                entry.last_used_frame = self.frame_seq;
            }
            if let Some(entry) = self.pool_map.get_mut(&PoolKey::FoliageVoxel(cache_key)) {
                entry.last_used_frame = self.frame_seq;
            }
        } else {
            let built = self
                .precomputed
                .plants
                .remove(&cache_key)
                .unwrap_or_else(|| generate().with_visibility());
            self.install_plant(cache_key, built);
        }
    }

    fn install_plant(&mut self, cache_key: u64, mut built: CachedFoliageMesh) {
        if built.clusters.is_empty() {
            return;
        }
        let mut branches = super::branches::partition(&mut built.clusters);
        let tri_alloc = self.append_clusters_to_pool(
            &built.clusters,
            &built.vertices,
            &built.indices,
            false,
        );
        for branch in &mut branches {
            branch.cluster_base += tri_alloc.slice.cluster_base;
        }
        let voxel_alloc = if built.voxel_brick.occupied_count() > 0 {
            Some(self.append_clusters_to_pool(&[built.voxel_cluster], &[], built.voxel_surface.as_slice(), false))
        } else {
            None
        };
        let tri_bytes = cluster_payload_bytes(
            built.clusters.len(),
            built.vertices.len(),
            built.indices.len(),
        );
        self.pool_map.insert(
            PoolKey::FoliageTri(cache_key),
            PoolEntry {
                slice: tri_alloc.slice,
                vertex_span: tri_alloc.vertex_span,
                index_span: tri_alloc.index_span,
                bytes: tri_bytes,
                last_used_frame: self.frame_seq,
                pinned: false,
            },
        );
        let voxel_cluster_idx = voxel_alloc.map(|va| {
            self.pool_map.insert(
                PoolKey::FoliageVoxel(cache_key),
                PoolEntry {
                    slice: va.slice,
                    vertex_span: va.vertex_span,
                    index_span: va.index_span,
                    bytes: cluster_payload_bytes(1, 0, built.voxel_surface.len()),
                    last_used_frame: self.frame_seq,
                    pinned: false,
                },
            );
            va.slice.cluster_base
        });
        self.foliage_meta_cache.insert(
            cache_key,
            CachedFoliageMeta {
                tri_slice: tri_alloc.slice,
                branches,
                voxel_cluster_idx,
                views: None,
                voxel_brick: built.voxel_brick,
            },
        );
    }
}

#[cfg(test)]
fn await_views(
    roots: usize, mut draw: impl FnMut() -> super::NaniteFrameUpload,
) -> super::NaniteFrameUpload {
    let timeout = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let frame = draw();
        assert_eq!(frame.instances.len(), roots);
        for brick in &frame.voxel_bricks {
            let instance = frame.instances[usize::try_from(brick.mask_and_ids[2]).unwrap()];
            assert!(matches!(instance.meta[3] >> 8, 4 | 8 | 16), "untextured crown");
        }
        if frame.voxel_bricks.len() == roots {
            assert_eq!(frame.candidates.len(), 0);
            return frame;
        }
        assert!(std::time::Instant::now() < timeout, "directional bake stalled");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn distant_forks_use_only_their_own_brick_bounds_and_colors() {
    use crate::{cache_probe::unpack_rgb9e5, foliage::{Plant, PlantLods}, pack::CopyRanges};
    use genos_foliage::procedural::PlantGeometry;
    use genos_math::Vec3;
    let mut world = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
        position: Vec3::ZERO, half_x: 1., half_z: 1., color: [0.; 3],
    }));
    let layer = |y, color| PlantGeometry {
        vertices: [[0., y, 0.], [0.25, y, 0.], [0., y, 0.25]].repeat(128),
        normals: vec![[0., 1., 0.]; 384],
        colors: vec![color; 384],
    };
    let base = [0.25, 0., 0.];
    let green = [0., 1., 0.];
    let blue = [0., 0., 1.];
    let levels = std::array::from_fn(|_| {
        [layer(0., base), layer(0.25, green), layer(1., blue)]
    });
    let roots = [0., 1.].map(|x| Plant {
        root: Vec3::new(x, 0., 1000.), height: 1., yaw: 0.,
    });
    let lods = PlantLods::add_branched(
        &mut world, levels, &roots, &[false, true], [0., 1., 2., 3.],
    ).unwrap();
    let index = lods.objects()[0];
    let DrawKind::Mesh { surface: Some(slot), .. } = world.objects[index].kind else {
        panic!("missing planted mesh");
    };
    let placements = world.plants[&slot].iter().map(|p| p.record).collect::<Vec<_>>();
    let mut compiler = NaniteWorldCompiler::default();
    let mut draw = |focal_px| {
        compiler.begin_frame();
        compiler.push_plant_batch(&world, &NanitePlantInput {
            forward: [0., 0., 1.], focal_px, key: 1, object_id: 1,
            color: [1.; 3], emission: [0.; 3], roughness: 0.9, metallic: 0.,
            material_flags: 0, obj_index: Some(index), placements: &placements,
            branches: CopyRanges { head: 384, tail: 384, alternate: 1, ..Default::default() },
            eye: [0.; 3],
        });
        compiler.finish_frame(&world, [0.; 3], 0., 0., [0., 0., 1.], None)
    };
    let cold = draw(500.);
    assert_eq!(cold.instances.len(), roots.len());
    assert!(cold.voxel_bricks.is_empty());
    assert!(cold.candidates.len() > 0);
    let frame = await_views(roots.len(), || draw(500.));
    assert_ne!(frame.instances[0].meta[2], frame.instances[1].meta[2]);
    let zoom = draw(80000.);
    assert_eq!(zoom.instances.len(), roots.len());
    assert!(zoom.voxel_bricks.is_empty());
    assert_eq!(zoom.candidates.len(), cold.candidates.len());
    let colors = frame.voxel_bricks.iter().map(|brick| {
        let mat = &frame.materials[usize::try_from(brick.meta[1]).unwrap()];
        [mat.extra_flags[2], mat.extra_flags[3]].map(unpack_rgb9e5)
    }).collect::<Vec<_>>();
    assert_eq!(colors, [[base, green], [base, blue]]);
}

#[test]
fn tiny_crowns_stay_still_and_keep_sky_gaps_in_the_lighting_upload() {
    use crate::foliage::nanite_foliage::WIND_BONE_TABLE_LEN;
    use genos_math::Vec3;

    let mut world = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
        position: Vec3::ZERO, half_x: 1., half_z: 1., color: [0.; 3],
    }));
    let leaves = [
        [0., 0., 0.], [0.24, 0., 0.], [0., 0., 0.24],
        [0., 1., 0.], [0.24, 1., 0.], [0., 1., 0.24],
    ].repeat(128);
    let green = vec![[0., 1., 0.]; leaves.len()];
    let roots = [BoneDualQuat { real: [0., 0., 1000., 2.], dual: [1., 0., 0., 0.] }; 80];
    let mut compiler = NaniteWorldCompiler::default();
    let index = world.add_plants(
        leaves.clone(), green.clone(), green.clone(),
        &[crate::foliage::Plant { root: Vec3::new(0., 0., 1000.), height: 2., yaw: 0. }],
    ).unwrap();
    let mut draw = |strength| {
        world.set_plant_wind(0., strength);
        compiler.begin_frame();
        compiler.push_plant_slice(
            1, &leaves, &green, &green, 1, NaniteMaterialDesc::default(), &roots,
            [0.; 3], 500., BatchKind::Plant, Some(&TreeSource {
                source: &world.objects[index].kind, first: 0, wind_focal: 500., forward: [0., 0., 1.],
            }),
        );
        compiler.finish_frame(&world, [0.; 3], 0., 0., [0., 0., 1.], None)
    };
    let cold = draw(0.);
    assert_eq!(cold.instances.len(), roots.len());
    assert!(cold.voxel_bricks.is_empty());
    let calm = await_views(roots.len(), || draw(0.));
    let gust = draw(1.);
    assert_eq!(gust.voxel_bricks.len(), roots.len());
    assert_eq!(gust.bone_matrices.len(), WIND_BONE_TABLE_LEN);
    let brick = gust.voxel_bricks[0];
    assert_eq!(brick.meta[2], super::INVALID_GPU_ID);
    let instance = &gust.instances[usize::try_from(brick.mask_and_ids[2]).unwrap()];
    let tip = usize::try_from(instance.col0[3].to_bits()).unwrap();
    assert_eq!(gust.bone_matrices[tip], crate::identity_pose());
    assert_eq!(calm.bone_matrices[tip], gust.bone_matrices[tip]);
    assert!(gust.pool_delta.is_none(), "wind must reuse the species geometry");

    let pool = cold.pool_delta.unwrap();
    let rec = pool.clusters[usize::try_from(brick.mask_and_ids[3]).unwrap()];
    let start = usize::try_from(rec.index_offset).unwrap();
    let cells = &pool.indices[start..start + 64];
    let sky = cells.iter().map(|v| v.to_le_bytes()[3]).collect::<Vec<_>>();
    assert_eq!(&cells[0].to_le_bytes()[..3], &[0, 255, 0]);
    assert_eq!(&brick.mask_and_ids[..2], &[0x1001, 0]);
    assert!(sky[0] > 0 && sky[0] < sky[12], "lower leaves need overhead shade");
    assert_eq!(sky[12], 255);
    assert_eq!(sky.iter().filter(|&&v| v != 0).count(), 2);
}

#[test]
fn cold_crowns_and_distant_grass_keep_meshes_when_views_are_unavailable() {
    let mut compiler = NaniteWorldCompiler::default();
    let vertices = [[0., 0., 0.], [1., 0., 0.], [0., 1., 1.]].repeat(256);
    let normals = vec![[0., 1., 0.]; vertices.len()];
    let placements = [BoneDualQuat {
        real: [0., 0., 0., 8.],
        dual: [1., 0., 0., 0.],
    }];
    let mut submit = |focal, kind| {
        let material = NaniteMaterialDesc::from_world_surface(
            [1.; 3],
            [0.; 3],
            [0.; 4],
            [0.; 4],
            1.,
            0.,
            MAT_BASE | MAT_PBR,
            true,
            0.,
        );
        assert_eq!(
            compiler.push_plant_slice(
                99,
                &vertices,
                &normals,
                &normals,
                1,
                material,
                &placements,
                [0., 0., 900.],
                focal,
                kind,
                None,
            ),
            1
        );
        let batch = compiler.frame_plants.pop().unwrap();
        (batch.tri_placements.len(), batch.voxel_placements.len())
    };
    assert_eq!(submit(480., BatchKind::Plant), (1, 0));
    assert_eq!(submit(2500., BatchKind::Plant), (1, 0));
    assert_eq!(submit(480., BatchKind::Grass), (1, 0));
}

#[test]
fn zoom_changes_triangle_cost_without_removing_painted_roots() {
    let mut compiler = NaniteWorldCompiler::default();
    let material = NaniteMaterialDesc::from_world_surface(
        [1.; 3],
        [0.; 3],
        [0.; 4],
        [0.; 4],
        1.,
        0.,
        MAT_BASE | MAT_PBR,
        true,
        0.,
    );
    let mut shrub = Vec::new();
    for i in 0..50u16 {
        let x = f32::from(i) / 50.;
        let y = f32::from(i + 1) / 50.;
        shrub.extend([
            [x, 0., 0.],
            [x, 1., 0.],
            [y, 0., 0.],
            [y, 0., 0.],
            [x, 1., 0.],
            [y, 1., 0.],
        ]);
    }
    let turf = [[-0.1, 0., 0.], [0.1, 0., 0.], [0., 1., 0.]].repeat(112);
    let root = |z| BoneDualQuat {
        real: [0., 0., z, 1.],
        dual: [1., 0., 0., 0.],
    };
    let mut clusters = Vec::new();
    let mut submit = |key, kind, vertices: &[[f32; 3]], focal| {
        let roots = if kind == BatchKind::Shrub {
            vec![30., 80., 150., 300., 600.]
        } else {
            vec![10., 30., 100.]
        }
        .into_iter()
        .map(root)
        .collect::<Vec<_>>();
        let normals = vec![[0., 1., 0.]; vertices.len()];
        assert_eq!(
            compiler.push_plant_slice(
                key, vertices, &normals, &normals, 1, material, &roots, [0.; 3], focal, kind, None,
            ),
            roots.len()
        );
        if let Some(delta) = compiler.pending_writes.take_delta(0, 0, 0) {
            clusters.extend(delta.clusters);
        }
        let mut result = Vec::new();
        for batch in compiler.frame_plants.drain(..) {
            let slice = compiler.pool_map[&PoolKey::FoliageTri(batch.cache_key)].slice;
            let start = usize::try_from(slice.cluster_base).unwrap_or(0);
            let count = usize::try_from(slice.cluster_count).unwrap_or(0);
            let triangles: u32 = clusters[start..start + count]
                .iter()
                .map(crate::nanite_vis::GpuClusterRecord::triangle_count)
                .sum();
            for placement in batch.tri_placements {
                result.push((placement.root[2], triangles));
            }
            for placement in batch.voxel_placements {
                result.push((placement.root[2], 0));
            }
        }
        result.sort_by(|a, b| a.0.total_cmp(&b.0));
        result
    };
    assert_eq!(
        submit(1, BatchKind::Shrub, &shrub, 4000.),
        [(30., 100), (80., 70), (150., 30), (300., 10), (600., 10)]
    );
    assert_eq!(
        submit(1, BatchKind::Shrub, &shrub, 64000.),
        [(30., 100), (80., 100), (150., 100), (300., 100), (600., 100)]
    );
    assert_eq!(
        submit(2, BatchKind::Infill, &turf, 600.),
        [(10., 112), (30., 48), (100., 16)]
    );
    assert_eq!(
        submit(2, BatchKind::Infill, &turf, 4000.),
        [(10., 112), (30., 112), (100., 112)]
    );
}

#[cfg(test)]
mod tree_levels;
