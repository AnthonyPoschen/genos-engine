use super::{DrawKind, FrameMemory, PackedDraw, StagedDraw, World};
use std::collections::HashSet;

/// Only shape draws consume instance records. Preserve draw order even under pressure.
pub(super) fn select(
    world: &World,
    eye: [f32; 3],
    memory: &mut FrameMemory,
    staged: &mut Vec<StagedDraw>,
    shapes: &[(u64, u64)],
) {
    let mut remaining = memory.limit();
    if shapes.len() <= memory.instance_limit
        && shapes.iter().map(|&(_, bytes)| bytes).sum::<u64>() <= remaining
    {
        memory.admit_shapes(shapes);
        return;
    }

    let mut keep = vec![true; staged.len()];
    let mut ranked = Vec::with_capacity(shapes.len());
    for (index, item) in staged.iter().enumerate() {
        let StagedDraw::Ready {
            draw: PackedDraw::Shape { .. },
            object_index,
            ..
        } = item
        else {
            continue;
        };
        let object = &world.objects[*object_index];
        let bounds = object.live_bounds(&world.scene);
        let distance = eye
            .iter()
            .enumerate()
            .map(|(i, x)| {
                let gap = ((x - bounds.center[i]).abs() - bounds.half[i]).max(0.);
                gap * gap
            })
            .sum::<f32>();
        let scenery = !matches!(object.kind, DrawKind::Terrain { .. });
        keep[index] = false;
        ranked.push((scenery, distance, index, shapes[ranked.len()]));
    }
    // Keep ground coverage, then choose scenery by distance to its nearest edge.
    ranked.sort_unstable_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.total_cmp(&b.1))
            .then(a.2.cmp(&b.2))
    });
    let mut charged = HashSet::new();
    let mut selected = Vec::new();
    for (_, _, index, (key, bytes)) in ranked {
        if selected.len() == memory.instance_limit {
            break;
        }
        if bytes == 0 || (bytes > remaining && !charged.contains(&key)) {
            continue;
        }
        if charged.insert(key) {
            remaining -= bytes;
        }
        selected.push((key, bytes));
        keep[index] = true;
    }
    let mut flags = keep.into_iter();
    staged.retain(|_| flags.next().unwrap_or(false));
    memory.admit_shapes(&selected);
}

#[cfg(test)]
mod tests {
    use crate::{identity_pose, pack_frame, Bounds, DrawKind, FrameMemory, Object, World};
    use genos_scene::{Floor, Scene, Vec3};

    fn prop(z: f32) -> Object {
        Object {
            hidden: false,
            affects_light: false,
            bounds: Bounds {
                center: [0., 0., z],
                half: [0.1, 0.1, 0.01],
            },
            kind: DrawKind::Mesh {
                vertices: vec![[-0.1, 0., z], [0.1, 0., z], [0., 0.1, z]].into(),
                normals: Default::default(),
                texcoords: Default::default(),
                color: [1.; 3],
                colors: Default::default(),
                pose: identity_pose(),
                emission: [0.; 3],
                surface: None,
            },
        }
    }

    #[test]
    fn lens_visibility_tracks_zoom_and_remote_cameras_independently() {
        use crate::pack::{pack_frame_with_lens, PlantRaster};

        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 1.,
            half_z: 1.,
            color: [1.; 3],
        }));
        world.objects = [0., 0.8, 2., 2.].map(|x| {
            let mut item = prop(0.5);
            item.bounds.center[0] = x;
            if let DrawKind::Mesh { pose, .. } = &mut item.kind {
                pose[12] = x;
            }
            item
        }).into();
        world.objects[3].hidden = true;
        let mut memory = FrameMemory::default();
        let mut draw = |x: f32, remote| {
            let mut lens = identity_pose();
            lens[0] = 4.;
            lens[12] = -4. * x;
            memory.begin_frame();
            let (pack, ranges, _) = pack_frame_with_lens(
                &world, &identity_pose(), [0.; 3], &mut memory, Some(&lens), None,
                PlantRaster { remote, ..Default::default() },
            );
            memory.finish_frame();
            pack.draw_object.into_iter().zip(ranges)
                .map(|(index, copies)| (index, copies.lens != 0))
                .collect::<Vec<_>>()
        };
        assert_eq!(draw(0., false), [(0, true), (1, false)]);
        assert_eq!(draw(0.8, false), [(0, false), (1, true)]);
        assert_eq!(draw(2., true), [(0, false), (1, false), (2, true)]);
    }

    #[test]
    fn a_large_camera_turn_keeps_scene_order_across_batches() {
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 1.,
            half_z: 1.,
            color: [1.; 3],
        }));
        world.objects = (0..6400).map(|i| prop(if i % 2 == 0 { 0.2 } else { 0.8 })).collect();
        let mut memory = FrameMemory::default();
        for stride in [2, 7, 1, 3, 2] {
            for (i, object) in world.objects.iter_mut().enumerate() {
                object.hidden = i % stride == 0;
            }
            memory.begin_frame();
            let pack = pack_frame(&world, &identity_pose(), [0.; 3], &mut memory);
            let expected: Vec<_> = (0..6400).filter(|i| i % stride != 0).collect();
            assert_eq!(pack.draw_object, expected);
            memory.finish_frame();
        }
    }

    #[test]
    fn nearer_props_replace_residents_and_share_geometry_but_use_separate_slots() {
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 1.,
            half_z: 1.,
            color: [1.; 3],
        }));
        world.objects = vec![prop(0.9)];
        let mut memory = FrameMemory::default();
        let draw = |world: &World, memory: &mut FrameMemory| {
            memory.begin_frame();
            let pack = pack_frame(world, &identity_pose(), [0.; 3], memory);
            memory.finish_frame();
            pack.draw_object
        };
        assert_eq!(draw(&world, &mut memory), [0]);
        let one = memory.accounted();
        assert!(one > 0);
        memory.set_limit(one);
        world.objects.extend([prop(0.2), prop(0.2)]);
        assert_eq!(draw(&world, &mut memory), [1, 2]);
        memory.instance_limit = 1;
        assert_eq!(draw(&world, &mut memory), [1]);
        memory.instance_limit = 3;
        memory.set_limit(one * 2);
        assert_eq!(draw(&world, &mut memory), [0, 1, 2]);
    }
}
