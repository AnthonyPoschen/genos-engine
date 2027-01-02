use super::{DrawKind, World};
use crate::{foliage::plants::Albedo, mesh_field::pack_rgb9e5};
use genos_foliage::tree::Segment;
use genos_math::{Mat4, Quat, Vec3};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) enum Branch {
    Attached,
    Detached(u16),
}

impl Branch {
    pub(super) fn pose(self, world: &World, kind: &DrawKind) -> Option<[f32; 16]> {
        let DrawKind::SkinnedMesh { pose, skin, .. } = kind else {
            return None;
        };
        // Wind moves the drawn tips. Only a broken limb needs a new ray transform.
        let Self::Detached(joint) = self else {
            return Some(*pose);
        };
        let bone = world.skins.get(*skin)?.get(usize::from(joint))?;
        let [rx, ry, rz, rw] = bone.real;
        let [dx, dy, dz, dw] = bone.dual;
        let real = Vec3::new(rx, ry, rz);
        let dual = Vec3::new(dx, dy, dz);
        let shift = (dual * rw - real * dw + real.cross(dual)) * 2.;
        let transform = Mat4::from_translation(shift) * Mat4::from_quat(Quat::new(rx, ry, rz, rw));
        Some((Mat4::from_cols(*pose) * transform).cols)
    }
}

#[derive(Default)]
struct Faces {
    vertices: Vec<[f32; 3]>,
    colors: Vec<[f32; 3]>,
}

impl World {
    pub(crate) fn remove_branch_shadows(&mut self, object: usize) {
        let previous = self.landscape.len();
        self.landscape
            .retain(|part| part.object != object || part.branch.is_none());
        if previous != self.landscape.len() {
            self.scenery_revision = std::sync::Arc::default();
        }
    }

    pub(crate) fn bind_branch_shadows(&mut self, object: usize, segments: &[Segment]) {
        let DrawKind::SkinnedMesh {
            vertices,
            joints,
            colors,
            ..
        } = &self.objects[object].kind
        else {
            unreachable!("tree draw requires a skin");
        };
        let mut groups = BTreeMap::<Branch, Faces>::new();
        for start in (0..vertices.len()).step_by(3) {
            let joint = joints[start][0];
            let part = if segments[usize::from(joint)].detached {
                Branch::Detached(joint)
            } else {
                Branch::Attached
            };
            let group = groups.entry(part).or_default();
            group
                .vertices
                .extend_from_slice(&vertices[start..start + 3]);
            group.colors.extend_from_slice(&colors[start..start + 3]);
        }
        for (branch, group) in groups {
            let tint = Albedo::from_faces(&group.vertices, &group.colors);
            let mut caster = self.triangle_caster(
                object,
                &group.vertices,
                &[],
                &group.colors,
                pack_rgb9e5(tint.mean),
            );
            caster.branch = Some(branch);
            self.landscape.push(caster.compact());
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        World,
        foliage::{PlantMesh, TreeDraw},
        landscape::{InstanceTrees, Landscape},
    };
    use genos_foliage::{Wind, tree::Tree};
    use genos_math::Vec3;
    use genos_mesh::{Bvh, MeshTriangle};
    use std::{collections::BTreeSet, sync::Arc};

    fn world() -> World {
        let mut world = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
            position: Vec3::ZERO,
            half_x: 80.,
            half_z: 80.,
            color: [0.; 3],
        }));
        world.scene.lighting.cone.enabled = true;
        world.scene.lighting.cone.bounce = true;
        world
    }

    fn software_origins(words: &[u32], root: Vec3) -> BTreeSet<[u32; 3]> {
        use crate::landscape::{INSTANCE_WORDS, NODE_WORDS};
        let mut origins = BTreeSet::new();
        let mut at = 2;
        while at < words.len() {
            let count = words[at + 7];
            at += NODE_WORDS;
            for _ in 0..count {
                if words[at] != 0 {
                    let [x, y, z] = [4, 8, 12].map(|i| f32::from_bits(words[at + i]));
                    origins.insert([x - root.x, y - root.y, z - root.z].map(f32::to_bits));
                }
                at += INSTANCE_WORDS;
            }
        }
        origins
    }

    fn upload(world: &World, trees: &mut InstanceTrees, root: Vec3) -> Vec<MeshTriangle> {
        let scene = Landscape::new(world);
        let (_, geometry) = trees.keys(scene, 1);
        let mut packed = Vec::new();
        trees.update(scene, geometry, true, |start, words| {
            packed.resize(packed.len().max(start + words.len()), 0);
            packed[start..start + words.len()].copy_from_slice(words);
        });
        let software = software_origins(&packed, root);
        let mut result = Vec::new();
        let Some(rays) = trees.ray_input([root.x, root.y, root.z], None)() else {
            assert!(software.is_empty());
            return result;
        };
        let mut hardware = BTreeSet::new();
        for (rows, mesh, mask, owner) in rays.placements {
            hardware.insert([rows[3], rows[7], rows[11]].map(f32::to_bits));
            assert_eq!((mask, owner), (1, 0));
            let range = &rays.meshes[mesh];
            let index =
                |value| usize::try_from(value).unwrap_or_else(|_| unreachable!("32-bit address"));
            let vertices = &rays.vertices[index(range.start)..index(range.end)];
            for tri in vertices.as_chunks::<3>().0 {
                let positions = tri.map(|[x, y, z]| {
                    std::array::from_fn(|axis| {
                        let at = axis * 4;
                        x * rows[at] + y * rows[at + 1] + z * rows[at + 2] + rows[at + 3]
                    })
                });
                result.push(MeshTriangle::flat(positions, 0, true));
            }
        }
        assert_eq!(software, hardware);
        result
    }

    fn blocked(faces: &[MeshTriangle], height: f32) -> bool {
        Bvh::build(faces).occluded(faces, [0., height, -1.], [0., 0., 1.], 2.)
    }

    #[test]
    fn tree_shadows_preserve_gaps_and_follow_detached_crowns() {
        let mut world = world();
        let mut trees = InstanceTrees::default();
        let root = Vec3::new(-80_000., 37., 74_000.);
        let mut tree = Tree::new(root, 10., 123);
        let mesh = Arc::new(PlantMesh {
            vertices: vec![
                [-0.02, 0., 0.],
                [0.02, 0., 0.],
                [0., 0.35, 0.],
                [-0.03, 0.93, 0.],
                [0.03, 0.93, 0.],
                [0., 1., 0.],
            ],
            colors: [[0.5, 0.25, 0.125]; 3]
                .into_iter()
                .chain([[0.125, 0.5, 0.25]; 3])
                .collect(),
            normals: vec![[0., 0., 1.]; 6],
        });
        let mut draw = TreeDraw::new_plant(&mut world, &tree, mesh.clone(), 0., 10.);
        let standing = upload(&world, &mut trees, root);
        assert!(blocked(&standing, 9.5));
        assert!(!blocked(&standing, 6.));
        let revision = trees.ray_revision();
        tree.step(0.25, 0., &Wind::new(Vec3::X * 9., 0., 0), &[]);
        draw.sync(&mut world, &tree);
        upload(&world, &mut trees, root);
        assert_eq!(revision, trees.ray_revision());

        let strike = tree.segments()[0].start.lerp(tree.segments()[0].end, 0.3);
        assert_eq!(tree.hit(strike, Vec3::X * 10000.), Some(0));
        tree.step(0.5, 0.25, &Wind::default(), &[]);
        draw.sync(&mut world, &tree);
        let fallen = upload(&world, &mut trees, root);
        assert!(blocked(&fallen, 0.6));
        assert!(!blocked(&fallen, 9.5));
        let tip = tree.segments()[3].end - root;
        assert!(
            Bvh::build(&fallen)
                .closest(&fallen, [tip.x, tip.y, tip.z], 0.02)
                .is_some()
        );
        assert!(
            trees
                .changes
                .colors
                .iter()
                .any(|&rgb| rgb == crate::mesh_field::pack_rgb9e5([0.125, 0.5, 0.25]))
        );

        draw.set_hidden(&mut world, true);
        assert!(upload(&world, &mut trees, root).is_empty());
        draw.set_hidden(&mut world, false);
        assert!(blocked(&upload(&world, &mut trees, root), 0.6));
        draw.release(&mut world);
        assert!(upload(&world, &mut trees, root).is_empty());
        draw.replant_plant(&mut world, &Tree::new(root, 10., 123), mesh, 0., 10.);
        assert!(blocked(&upload(&world, &mut trees, root), 9.5));
    }

    #[test]
    fn tree_shadows_replace_a_single_caster_and_follow_a_base_cut() {
        let mut world = world();
        let mut trees = InstanceTrees::default();
        let mut tree = Tree::new(Vec3::ZERO, 10., 123);
        let stem = |top| {
            Arc::new(PlantMesh {
                vertices: vec![[-0.02, 0., 0.], [0.02, 0., 0.], [0., top, 0.]],
                colors: vec![[0.5, 0.25, 0.125]; 3],
                normals: vec![[0., 0., 1.]; 3],
            })
        };
        let mut draw = TreeDraw::new_plant(&mut world, &tree, stem(0.3), 0., 10.);
        assert!(blocked(&upload(&world, &mut trees, Vec3::ZERO), 2.5));
        draw.replant_plant(&mut world, &tree, stem(0.2), 0., 10.);
        let replacement = upload(&world, &mut trees, Vec3::ZERO);
        assert!(!blocked(&replacement, 2.5));
        assert!(blocked(&replacement, 1.));
        assert_eq!(tree.hit(Vec3::ZERO, Vec3::X * 10000.), Some(0));
        tree.step(0.25, 0., &Wind::default(), &[]);
        draw.sync(&mut world, &tree);
        let moved = upload(&world, &mut trees, Vec3::ZERO);
        assert!(!blocked(&moved, 1.));
        let base = tree.segments()[0].start;
        assert!(
            Bvh::build(&moved)
                .closest(&moved, [base.x, base.y, base.z], 0.002)
                .is_some()
        );
    }

    #[test]
    fn tree_shadows_move_with_ground_and_release_direct_trees() {
        let mut world = world();
        let mut trees = InstanceTrees::default();
        let mut tree = Tree::new(Vec3::ZERO, 10., 123);
        let mut draw = TreeDraw::new(&mut world, &tree);
        assert!(blocked(&upload(&world, &mut trees, Vec3::ZERO), 0.6));
        tree.set_root_height(3.);
        draw.sync(&mut world, &tree);
        let shifted = upload(&world, &mut trees, Vec3::ZERO);
        assert!(!blocked(&shifted, 0.6));
        assert!(blocked(&shifted, 3.6));
        draw.release(&mut world);
        assert!(upload(&world, &mut trees, Vec3::ZERO).is_empty());
    }
}
