use super::{PixelExtent, World};
use crate::world::identity_pose;
use genos_load::{LoadError, ObjectLevels, ObjectTemplate};
use std::collections::{HashMap, HashSet};

struct Panels {
    world: World,
    originals: Vec<usize>,
    medium: usize,
    far: usize,
    pair: usize,
}

fn panels() -> Result<Panels, LoadError> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../load/fixtures/quad.glb");
    let mut source = genos_load::load_gltf_file(path)?;
    source.meshes[0].primitives.truncate(1);
    source.materials[0].emissive = [0.; 3];
    source.instances[0].transform = identity_pose();
    let mut proxies = source.clone();
    proxies.instances.resize(3, source.instances[0].clone());
    let panel = source.instances[0].clone();
    source.instances = [("left", -2.), ("right", -1.), ("left", 0.), ("left", 1.)]
        .into_iter()
        .map(|(name, x)| {
            let mut node = panel.clone();
            node.node_name = Some(name.into());
            node.transform[12] = x;
            node
        })
        .collect();
    let single = |name: &str| ObjectTemplate {
        members: vec![(name.into(), identity_pose())],
        levels: vec![(8., 1), (32., 0)],
    };
    let mut offset = identity_pose();
    offset[12] = 1.;
    let assembly = ObjectTemplate {
        members: vec![("left".into(), identity_pose()), ("right".into(), offset)],
        levels: vec![(16., 2)],
    };
    let levels = ObjectLevels {
        proxies,
        templates: vec![assembly, single("left"), single("right")],
    };
    let mut world = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
        position: genos_math::Vec3::ZERO,
        half_x: 1.,
        half_z: 1.,
        color: [0.; 3],
    }));
    let mapping = world.terrain_parts(&source, true).collect::<Vec<_>>();
    let originals = mapping.iter().map(|&(_, id)| id).collect::<Vec<_>>();
    for &id in &originals {
        world.fix_terrain_placement(id);
    }
    let medium = world.objects.len();
    assert_eq!(world.add_object_levels(&source, &mapping, &levels), 4);
    Ok(Panels {
        world,
        originals,
        medium,
        far: medium + 1,
        pair: medium + 2,
    })
}

impl Panels {
    fn selected(&self, distance: f32, view_tan: f32) -> Vec<usize> {
        let mut camera = genos_scene::Camera::new(0., distance, 0.);
        camera.view_tan = view_tan;
        camera.position.y = 0.5;
        camera.far = 500.;
        let matrix = genos_scene::view_proj(&camera, 1.);
        let planes = crate::world::frustum_planes(&matrix);
        let pixels = PixelExtent::new(&matrix, [1024; 2]);
        let index = self.world.scenery_index();
        let mut visible = Vec::new();
        let mut batches = HashMap::new();
        index.select(
            &self.world,
            &planes,
            pixels.as_ref(),
            [0., 0.5, distance],
            &mut visible,
            &mut batches,
        );
        let mut draws = Vec::new();
        let mut placements = HashSet::new();
        for id in visible {
            if self.world.level_template(id) {
                for &placement in &batches[&id].1 {
                    assert!(placement < index.instances.len() && placements.insert(placement));
                    draws.push(id);
                }
            } else {
                draws.push(id);
            }
        }
        for (id, (_, copies)) in batches {
            if !self.world.level_template(id) {
                draws.extend(copies);
            }
        }
        draws.sort_unstable();
        draws
    }
}

#[test]
fn object_levels_select_parts_then_assembly_and_restore_originals_on_zoom() -> Result<(), LoadError>
{
    let p = panels()?;
    assert_eq!(p.selected(4., 1.), p.originals);
    assert_eq!(p.selected(24., 1.), [p.medium; 4]);
    assert_eq!(p.selected(128., 1.), [p.far, p.far, p.pair]);
    assert_eq!(p.selected(128., 0.0625), p.originals);
    Ok(())
}

#[test]
fn lod_scale_changes_only_the_selected_placements_and_resets_live() -> Result<(), LoadError> {
    let mut p = panels()?;
    let fine = p.originals[2];
    let coarse = p.originals[3];
    assert_eq!(p.selected(24., 1.), [p.medium; 4]);
    p.world.set_lod_scale(fine, 2.).unwrap();
    p.world.set_lod_scale(coarse, 0.25).unwrap();
    assert_eq!(p.selected(24., 1.), [fine, p.medium, p.medium, p.far]);
    assert_eq!(p.selected(24., 0.125), p.originals);
    p.world.set_lod_scale(fine, 1.).unwrap();
    assert_eq!(p.selected(24., 1.), [p.medium, p.medium, p.medium, p.far]);
    p.world.set_lod_scale(coarse, 1.).unwrap();
    assert_eq!(p.selected(24., 1.), [p.medium; 4]);
    Ok(())
}

#[test]
fn lod_scale_keeps_the_most_detailed_member_out_of_a_coarse_assembly() -> Result<(), LoadError> {
    let mut p = panels()?;
    let (left, right) = (p.originals[0], p.originals[1]);
    for (fine, coarse) in [(left, right), (right, left)] {
        p.world.set_lod_scale(coarse, 0.25).unwrap();
        p.world.set_lod_scale(fine, 16.).unwrap();
        assert_eq!(p.selected(128., 1.), [fine, p.far, p.far, p.far]);
        p.world.set_lod_scale(fine, 1.).unwrap();
        assert_eq!(p.selected(128., 1.), [p.far, p.far, p.pair]);
    }
    Ok(())
}

#[test]
fn invalid_lod_scales_leave_the_previous_detail_intact() -> Result<(), LoadError> {
    let mut p = panels()?;
    let draw = p.originals[2];
    p.world.set_lod_scale(draw, 2.).unwrap();
    for scale in [0., -1., f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(p.world.set_lod_scale(draw, scale).is_err());
    }
    assert!(p.world.set_lod_scale(p.world.objects.len(), 2.).is_err());
    assert_eq!(p.selected(24., 1.), [draw, p.medium, p.medium, p.medium]);
    Ok(())
}

#[test]
fn releasing_one_member_retires_the_assembly_and_keeps_unrelated_copies() -> Result<(), LoadError> {
    let mut p = panels()?;
    assert_eq!(p.selected(128., 1.), [p.far, p.far, p.pair]);
    let released = p.originals[1];
    p.world.release_terrain_placements([released]);
    assert!(p.world.loose_objects(true).any(|id| id == released));
    assert_eq!(p.selected(128., 1.), [p.originals[0], p.far, p.far]);
    Ok(())
}

#[test]
fn visible_copies_request_their_own_normal_tiles_only_while_selected() -> Result<(), LoadError> {
    use crate::pack::{pack_frame_with_lens, PlantRaster};
    let mut p = panels()?;
    let world = &mut p.world;
    let slot = world.surfaces.len();
    world.normal_atlas = crate::MaterialAtlas::from_rgba(256, 64, vec![128; 256 * 64 * 4]);
    world.surfaces.push(crate::Surface {
        normal: [64, 0, 64, 64],
        ..Default::default()
    });
    let crate::DrawKind::Mesh { surface, .. } = &mut world.objects[p.medium].kind else {
        unreachable!();
    };
    *surface = Some(slot);
    assert!(world.objects[p.medium].hidden);
    let size = [1024; 2];
    for (distance, visible) in [(4., false), (24., true), (128., false)] {
        let mut camera = genos_scene::Camera::new(0., distance, 0.);
        camera.view_tan = 1.;
        camera.position.y = 0.5;
        camera.far = 500.;
        let matrix = genos_scene::view_proj(&camera, 1.);
        let (pack, _, _) = pack_frame_with_lens(
            world,
            &matrix,
            [0., 0.5, distance],
            &mut crate::FrameMemory::default(),
            None,
            None,
            PlantRaster {
                viewport: size,
                batch_terrain: true,
                ..Default::default()
            },
        );
        for mode in ["reference", "estimate"] {
            let mut cache = crate::material_stream::DemandCache::new(&["--mip-mode", mode], None);
            let demand = cache.views(
                world,
                &camera,
                (size, &matrix),
                None,
                (&pack, true),
                &genos_load::Streamer::new(0, 0., 0),
            );
            let view = demand.views.last().unwrap();
            assert_eq!(view.visible, visible);
            if visible {
                let rho = genos_load::texel_rho(256, 64, view.derivatives.unwrap());
                assert!(rho > 0. && rho < 2., "unexpected footprint {rho}");
                assert_eq!(
                    demand
                        .parts
                        .iter()
                        .filter(|d| d.visible && d.texture == view.index)
                        .count(),
                    1
                );
            }
        }
    }
    Ok(())
}

#[test]
fn terrain_templates_can_span_multiple_cells() -> Result<(), LoadError> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../load/fixtures/quad.glb");
    let mut source = genos_load::load_gltf_file(path)?;
    source.instances.resize(2, source.instances[0].clone());
    source.instances[1].transform[12] += 500.;
    let mut p = panels()?;
    let draws = p.world.terrain_level_draws(&source);
    assert!(draws.iter().any(|&(instance, _)| instance == 0));
    assert!(draws.iter().any(|&(instance, _)| instance == 1));
    Ok(())
}
