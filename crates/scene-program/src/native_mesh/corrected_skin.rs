//! Post-skin corrective shapes for a resident native mesh.
use std::{collections::BTreeMap, sync::Arc};

use genos_math::{Quat, Vec3};
use genos_render::{BoneDualQuat, CorrectiveTable};
use genos_scene::{MeshSnapshot, SnapshotCorrective};

/// All corners of a corrected vertex share a synthetic joint. It addresses
/// either an expanded CPU palette entry or a static GPU binding.
#[derive(Clone)]
pub struct CorrectedSkin {
    bones: usize,
    gpu: bool,
    enabled: bool,
    shapes: Arc<[SnapshotCorrective]>,
    vertices: Arc<[Binding]>,
    offsets: Vec<[f32; 3]>,
    groups: Arc<[[u16; 4]]>,
    signed: Vec<[[Quat; 2]; 4]>,
}

struct Binding {
    group: usize,
    weights: [f32; 4],
}

impl CorrectedSkin {
    /// Transfer the outfit's bone correctives to its palette before [`super::append`].
    /// Call [`Self::update`] before drawing the first pose.
    ///
    /// # Errors
    /// Reject missing vertices, bones or weights and palettes beyond the GPU joint index range.
    pub fn prepare(snapshot: &mut MeshSnapshot) -> Result<Self, String> {
        let bones = snapshot.bones.len();
        let count = snapshot.positions.len();
        if bones == 0 || count == 0 || snapshot.skin_influences.len() != count {
            return Err("a skinned mesh needs bones and one binding per vertex".into());
        }
        if bones > usize::from(u16::MAX) + 1 {
            return Err(format!("{bones} bones exceed the 16-bit joint index range"));
        }
        let mut slots = vec![None; count];
        let mut vertices = Vec::new();
        let mut groups = Vec::new();
        let mut ids = BTreeMap::new();
        for shape in &snapshot.bone_correctives {
            for joint in [Some(shape.bone), shape.parent].into_iter().flatten() {
                if usize::try_from(joint).map_or(true, |i| i >= bones) {
                    return Err(format!("corrective refers to missing bone {joint}"));
                }
            }
            for &(id, _) in &shape.deltas {
                let vertex = usize::try_from(id).map_err(|_| "corrective vertex index overflow")?;
                let slot = slots
                    .get_mut(vertex)
                    .ok_or_else(|| format!("corrective refers to missing vertex {id}"))?;
                if slot.is_none() {
                    *slot = Some(u16::try_from(bones + vertices.len())
                        .map_err(|_| format!("{bones} bones plus corrected vertices exceed the 16-bit joint index range"))?);
                    let (joints, weights) = snapshot.skin_influences[vertex];
                    let group = *ids.entry(joints).or_insert_with(|| {
                        groups.push(joints);
                        groups.len() - 1
                    });
                    vertices.push(Binding {
                        group,
                        weights: weights.map(|w| if w > 0.0 { w } else { 0.0 }),
                    });
                }
            }
        }
        if snapshot
            .skin_influences
            .iter()
            .any(|(joints, _)| joints.iter().any(|&i| usize::from(i) >= bones))
        {
            return Err("skin binding refers to a missing bone".into());
        }
        // The deltas now address only corrected vertices, in palette order.
        // Keep both the accumulation and the final writes dense in every pose.
        for shape in &mut snapshot.bone_correctives {
            for (id, _) in &mut shape.deltas {
                let index = usize::try_from(*id).map_err(|_| "corrective vertex index overflow")?;
                let slot = slots[index].ok_or("missing corrective palette entry")?;
                *id = u32::try_from(usize::from(slot) - bones).map_err(|_| "palette overflow")?;
            }
        }
        for (binding, slot) in snapshot.skin_influences.iter_mut().zip(slots) {
            if let Some(index) = slot {
                *binding = ([index, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]);
            }
        }
        snapshot.has_correctives = false;
        Ok(Self {
            bones,
            gpu: false,
            enabled: true,
            groups: groups.into(),
            signed: Vec::new(),
            shapes: std::mem::take(&mut snapshot.bone_correctives).into(),
            offsets: vec![[0.0; 3]; vertices.len()],
            vertices: vertices.into(),
        })
    }

    /// Convert once, before the first pose or any instance copies. The render
    /// table owns the static deltas. Workers need only the driver parameters.
    pub(super) fn prepare_gpu(&mut self) -> Result<Option<CorrectiveTable>, String> {
        if self.vertices.is_empty() {
            return Ok(None);
        }
        let bindings: Vec<_> = self
            .vertices
            .iter()
            .map(|v| (self.groups[v.group], v.weights))
            .collect();
        let table = CorrectiveTable::new(self.bones, &bindings, &self.shapes)?;
        for shape in Arc::make_mut(&mut self.shapes) {
            shape.deltas = Vec::new();
        }
        self.vertices = Arc::default();
        self.groups = Arc::default();
        self.offsets = Vec::new();
        self.gpu = true;
        Ok(Some(table))
    }

    pub(super) fn set_enabled(&mut self, enabled: bool) -> bool {
        let changed = self.enabled != enabled;
        self.enabled = enabled;
        changed
    }

    /// Write the rig and its corrected transforms to the instance's skin palette.
    ///
    /// # Errors
    /// The pose must contain one dual quaternion per original bone.
    pub fn update(
        &mut self,
        dqs: &[[[f32; 4]; 2]],
        dest: &mut Vec<BoneDualQuat>,
    ) -> Result<(), String> {
        if dqs.len() != self.bones {
            return Err(format!(
                "expected {} skin bones, got {}",
                self.bones,
                dqs.len()
            ));
        }
        dest.clear();
        dest.reserve(
            self.bones
                + if self.gpu {
                    self.shapes.len()
                } else {
                    self.vertices.len()
                },
        );
        dest.extend(dqs.iter().map(|&[real, dual]| BoneDualQuat { real, dual }));
        if self.gpu {
            // A bones-only palette keeps the original skin blend at lower LOD.
            if self.enabled {
                dest.extend(self.shapes.iter().map(|shape| {
                    let (real, weight) = shape.driver(dqs);
                    BoneDualQuat {
                        real,
                        dual: [weight, 0.0, 0.0, 0.0],
                    }
                }));
            }
            return Ok(());
        }
        self.offsets.fill([0.0; 3]);
        if self.enabled {
            MeshSnapshot::apply_bone_correctives(&self.shapes, dqs, &mut self.offsets);
        }
        // Neighbouring vertices often share all four joint indices but have
        // different weights. Align each tuple to its first quaternion once per
        // pose. Keep the original influence order and the per-vertex weights.
        self.signed.clear();
        self.signed.extend(self.groups.iter().map(|joints| {
            let reference = quat(dqs[usize::from(joints[0])][0]);
            joints.map(|joint| {
                let [rotation, translation] = dqs[usize::from(joint)].map(quat);
                if reference.dot(rotation) < 0.0 {
                    [-rotation, -translation]
                } else {
                    [rotation, translation]
                }
            })
        }));
        dest.extend(
            self.vertices
                .iter()
                .zip(&self.offsets)
                .map(|(binding, &offset)| binding.transform(&self.signed[binding.group], offset)),
        );
        Ok(())
    }
}

fn quat([x, y, z, w]: [f32; 4]) -> Quat {
    Quat::new(x, y, z, w)
}

impl Binding {
    #[inline]
    fn transform(&self, bones: &[[Quat; 2]; 4], [x, y, z]: [f32; 3]) -> BoneDualQuat {
        let mut real = quat([0.0; 4]);
        let mut dual = quat([0.0; 4]);
        for (&[rotation, translation], weight) in bones.iter().zip(self.weights) {
            real = real + rotation * weight;
            dual = dual + translation * weight;
        }
        let length = real.length();
        if length > 1e-6 {
            real = real * length.recip();
            dual = dual * length.recip();
        } else {
            real = Quat::IDENTITY;
        }
        // A translation after skinning adds 0.5 * (offset, 0) * real to the dual part.
        let half = Vec3::new(x, y, z) * 0.5;
        let axis = Vec3::new(real.x, real.y, real.z);
        let delta = half * real.w + half.cross(axis);
        dual = dual + Quat::new(delta.x, delta.y, delta.z, -half.dot(axis));
        BoneDualQuat {
            real: [real.x, real.y, real.z, real.w],
            dual: [dual.x, dual.y, dual.z, dual.w],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_mesh::{append, set_keys, MeshDraw};
    use genos_render::{DrawKind, World};
    use genos_scene::{Floor, Scene, SnapshotBone, ViewChannel};

    fn triangle() -> MeshSnapshot {
        let root = SnapshotBone {
            name: "root".into(),
            head: [0.0; 3],
            tail: None,
            parent: None,
        };
        let child = SnapshotBone {
            name: "hinge".into(),
            parent: Some(0),
            ..root.clone()
        };
        let fold = SnapshotCorrective {
            bone: 1,
            parent: Some(0),
            axis: [1.0, 0.0, 0.0],
            trigger_deg: 90.0,
            falloff_deg: 45.0,
            deltas: vec![(0, [0.1, 0.05, 0.0]), (1, [-0.1, 0.0, 0.02])],
        };
        let lift = SnapshotCorrective {
            bone: 0,
            parent: None,
            axis: [0.0, 1.0, 0.0],
            deltas: vec![(0, [0.0, 0.2, 0.0])],
            ..fold.clone()
        };
        MeshSnapshot {
            positions: vec![[1.0, 0.2, 0.3], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            faces: vec![vec![0, 1, 2]],
            bones: vec![root, child],
            skin_influences: vec![
                ([0, 1, 0, 0], [0.7, 0.3, 0.0, 0.0]),
                ([0; 4], [0.0; 4]),
                ([1, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]),
            ],
            has_correctives: true,
            bone_correctives: vec![fold, lift],
            ..MeshSnapshot::default()
        }
    }

    #[test]
    fn resident_draw_matches_cpu_corrections_through_a_bend_and_release() -> Result<(), String> {
        let original = triangle();
        let mut shown = original.clone();
        let mut skin = CorrectedSkin::prepare(&mut shown)?;
        let draw = MeshDraw {
            snapshot: &shown,
            rest_positions: &shown.positions,
            material: genos_scene::PreviewMaterial::default(),
            channel: ViewChannel::Lit,
        };
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 1.0,
            half_z: 1.0,
            color: [0.5; 3],
        }));
        let _ = append(&mut world, &draw, &set_keys(&shown));
        let object = world.objects.last().ok_or("missing draw")?;
        let DrawKind::SkinnedMesh {
            vertices,
            joints,
            weights,
            skin: index,
            ..
        } = &object.kind
        else {
            return Err("the corrected mesh lost its GPU skin".into());
        };
        let bindings: Vec<_> = joints
            .iter()
            .copied()
            .zip(weights.iter().copied())
            .collect();
        // The hinge's opposite quaternion sign exercises the short-arc blend.
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let bend = [
            [[0.0, h, 0.0, h], [h * 0.2, 0.0, h * 0.2, 0.0]],
            [[-0.5, -0.5, 0.5, -0.5], [0.0; 4]],
        ];
        let rest = [[[0.0, 0.0, 0.0, 1.0], [0.0; 4]]; 2];
        for (pose, lift) in [(bend, 0.25), (rest, 0.0)] {
            let mut expected = Vec::new();
            MeshSnapshot::skin_positions_cpu(
                &original.positions,
                &original.skin_influences,
                &pose,
                &mut expected,
            );
            let initial_y = expected[0][1];
            MeshSnapshot::apply_bone_correctives(&original.bone_correctives, &pose, &mut expected);
            assert!((expected[0][1] - initial_y - lift).abs() < 1e-6);
            skin.update(&pose, &mut world.skins[*index])?;
            let palette: Vec<_> = world.skins[*index]
                .iter()
                .map(|dq| [dq.real, dq.dual])
                .collect();
            let mut actual = Vec::new();
            MeshSnapshot::skin_positions_cpu(vertices, &bindings, &palette, &mut actual);
            assert_eq!(actual.len(), expected.len());
            for (got, want) in actual.iter().flatten().zip(expected.iter().flatten()) {
                assert!(
                    (got - want).abs() < 1e-6,
                    "draw {actual:?}, CPU {expected:?}"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn compact_palette_follows_the_parent_and_resets_after_a_bend() -> Result<(), String> {
        let mut skin = CorrectedSkin::prepare(&mut triangle())?;
        let _table = skin.prepare_gpu()?.ok_or("missing GPU table")?;
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let bend = [
            [[0.0, h, 0.0, h], [h * 0.2, 0.0, h * 0.2, 0.0]],
            [[-0.5, -0.5, 0.5, -0.5], [0.0; 4]],
        ];
        let mut palette = Vec::new();
        skin.update(&bend, &mut palette)?;
        assert_eq!(palette[2].real, bend[0][0]);
        assert_eq!(palette[3].real, BoneDualQuat::IDENTITY.real);
        for driver in &palette[2..] {
            assert!((driver.dual[0] - 1.0).abs() < 1e-6);
        }
        let rest = [[[0.0, 0.0, 0.0, 1.0], [0.0; 4]]; 2];
        skin.update(&rest, &mut palette)?;
        assert_eq!(palette, [BoneDualQuat::IDENTITY; 4]);
        Ok(())
    }

    #[test]
    fn oversized_palette_keeps_the_original_cpu_bindings() -> Result<(), String> {
        let mut snapshot = triangle();
        snapshot
            .bones
            .resize(usize::from(u16::MAX), snapshot.bones[0].clone());
        let bindings = snapshot.skin_influences.clone();
        assert!(CorrectedSkin::prepare(&mut snapshot).is_err());
        assert_eq!(snapshot.skin_influences, bindings);
        // Both vertices fit when the final palette entry has index 65535.
        snapshot.bones.pop();
        CorrectedSkin::prepare(&mut snapshot)?;
        Ok(())
    }

    #[test]
    fn shared_joints_keep_distinct_weights_and_sparse_corrections() -> Result<(), String> {
        let mut shown = triangle();
        // Vertex 1 stays on its normal skin. The corrections appear out of order,
        // and two shapes both contribute to vertex 0.
        shown.bone_correctives[0].deltas[0].0 = 2;
        shown.bone_correctives[0].deltas[1].0 = 0;
        shown.skin_influences[2] = ([0, 1, 0, 0], [0.2, 0.8, 0.0, 0.0]);
        let original = shown.clone();
        let mut skin = CorrectedSkin::prepare(&mut shown)?;
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let mut pose = [
            [[0.0, h, 0.0, h], [h * 0.2, 0.0, h * 0.2, 0.0]],
            [[-0.5, -0.5, 0.5, -0.5], [0.0; 4]],
        ];
        for _ in 0..2 {
            let mut expected = Vec::new();
            MeshSnapshot::skin_positions_cpu(
                &original.positions,
                &original.skin_influences,
                &pose,
                &mut expected,
            );
            MeshSnapshot::apply_bone_correctives(&original.bone_correctives, &pose, &mut expected);
            let mut palette = Vec::new();
            skin.update(&pose, &mut palette)?;
            let dqs: Vec<_> = palette.iter().map(|q| [q.real, q.dual]).collect();
            let mut actual = Vec::new();
            MeshSnapshot::skin_positions_cpu(
                &shown.positions,
                &shown.skin_influences,
                &dqs,
                &mut actual,
            );
            for (got, want) in actual.iter().flatten().zip(expected.iter().flatten()) {
                assert!((got - want).abs() < 1e-6);
            }
            // Recompute the short arc when the same rotation changes sign.
            pose[1][0] = pose[1][0].map(|v| -v);
        }
        Ok(())
    }
}
