//! Sparse post-skin deltas shared across poses and both raster passes.
//! See `skin_dqs.glsl` for the matching binding 8 decoder.

use crate::BoneDualQuat;
use genos_scene::SnapshotCorrective;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// Original DQS bindings followed by vertex-major corrective offsets. Instances
/// of the same mesh share this immutable table. Corrected vertices use joint
/// `bone_count + binding_index` in the resident mesh.
#[derive(Debug)]
pub struct CorrectiveTable {
    pub(crate) records: Vec<BoneDualQuat>,
    pub(crate) key: u64,
    bones: u32,
    vertices: u32,
    drivers: usize,
}

fn word(value: usize) -> Result<u32, String> {
    u32::try_from(value).map_err(|_| "corrective table exceeds 32-bit storage".into())
}

impl CorrectiveTable {
    /// Deltas index `bindings`, in the same order as the synthetic joints.
    ///
    /// # Errors
    /// Reject missing bindings, invalid bone indices and oversized tables.
    pub fn new(
        bone_count: usize,
        bindings: &[([u16; 4], [f32; 4])],
        shapes: &[SnapshotCorrective],
    ) -> Result<Self, String> {
        if bone_count == 0 || bone_count.saturating_add(bindings.len()) > usize::from(u16::MAX) + 1
        {
            return Err("corrective joints outside 16-bit skin range".into());
        }
        let mut counts = vec![0usize; bindings.len()];
        for shape in shapes {
            for &(vertex, _) in &shape.deltas {
                let index = usize::try_from(vertex).map_err(|_| "corrective vertex overflow")?;
                *counts
                    .get_mut(index)
                    .ok_or_else(|| format!("missing corrective binding {vertex}"))? += 1;
            }
        }
        let mut records = Vec::with_capacity(bindings.len());
        let mut first = 0;
        for (&(joints, weights), count) in bindings.iter().zip(&mut counts) {
            if joints.iter().any(|&j| usize::from(j) >= bone_count) {
                return Err("corrective binding references missing bone".into());
            }
            let pair = |a: u16, b: u16| f32::from_bits(u32::from(a) | (u32::from(b) << 16));
            records.push(BoneDualQuat {
                real: [
                    pair(joints[0], joints[1]),
                    pair(joints[2], joints[3]),
                    f32::from_bits(word(first)?),
                    f32::from_bits(word(*count)?),
                ],
                dual: weights.map(|w| w.max(0.0)),
            });
            // Reuse the counts as per-vertex write cursors.
            let next = first + *count;
            *count = first;
            first = next;
        }
        word(first)?;
        records.resize(bindings.len() + first.div_ceil(2), BoneDualQuat::IDENTITY);
        for (driver, shape) in shapes.iter().enumerate() {
            let id = f32::from_bits(word(driver)?);
            for &(vertex, [x, y, z]) in &shape.deltas {
                let cursor = &mut counts
                    [usize::try_from(vertex).map_err(|_| "corrective vertex overflow")?];
                let record = &mut records[bindings.len() + *cursor / 2];
                let slot = if cursor.is_multiple_of(2) {
                    &mut record.real
                } else {
                    &mut record.dual
                };
                *slot = [x, y, z, id];
                *cursor += 1;
            }
        }
        let mut digest = std::collections::hash_map::DefaultHasher::new();
        for record in &records {
            record.real.map(f32::to_bits).hash(&mut digest);
            record.dual.map(f32::to_bits).hash(&mut digest);
        }
        Ok(Self {
            records,
            key: digest.finish(),
            bones: word(bone_count)?,
            vertices: word(bindings.len())?,
            drivers: shapes.len(),
        })
    }
}

/// Tables grow backwards from the end of the buffer, leaving the existing
/// dynamic palettes and plant compute ranges at stable offsets.
#[derive(Default)]
pub(crate) struct Tables {
    pub entries: Vec<(Arc<CorrectiveTable>, usize)>,
    pub len: usize,
}

impl Tables {
    pub fn append(
        &mut self,
        table: &Arc<CorrectiveTable>,
        palette: &[BoneDualQuat],
        bones: &mut Vec<BoneDualQuat>,
    ) -> (u32, u32) {
        let count = usize::try_from(table.bones).unwrap_or_default();
        if palette.len() < count {
            return (0, 0);
        }
        let end = if let Some((_, end)) = self.entries.iter().find(|(t, _)| Arc::ptr_eq(t, table)) {
            *end
        } else {
            self.len += table.records.len();
            self.entries.push((Arc::clone(table), self.len));
            self.len
        };
        // A bones-only pose keeps the DQS blend and skips all delta reads.
        let active = palette.len() == count + table.drivers;
        let base = u32::try_from(bones.len()).unwrap_or_default();
        let header = [
            table.bones,
            table.vertices,
            u32::try_from(end).unwrap_or_default(),
            u32::from(active),
        ];
        bones.push(BoneDualQuat {
            real: header.map(f32::from_bits),
            dual: [0.; 4],
        });
        bones.extend_from_slice(if active { palette } else { &palette[..count] });
        (base, table.bones | (1 << 30))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crowd_reuses_one_sparse_table_and_uploads_only_pose_records() -> Result<(), String> {
        let mut driver = SnapshotCorrective {
            bone: 0,
            parent: None,
            axis: [0., 0., 1.],
            trigger_deg: 90.,
            falloff_deg: 90.,
            deltas: vec![(0, [0.3, 0., 0.]), (2, [0., 0.3, 0.]), (0, [0., 0., 0.3])],
        };
        let bindings = [([0; 4], [1., 0., 0., 0.]); 3];
        let mesh = Arc::new(CorrectiveTable::new(
            1,
            &bindings,
            std::slice::from_ref(&driver),
        )?);
        let mut tables = Tables::default();
        let mut bones = Vec::new();
        let pose = [BoneDualQuat::IDENTITY; 2];
        for _ in 0..200 {
            tables.append(&mesh, &pose, &mut bones);
        }
        assert_eq!(tables.len, 5); // 3 bindings and 3 half-records, padded once.
        assert_eq!(tables.entries.len(), 1);
        assert_eq!(bones.len(), 600); // Header, bone and driver per pose.
        let (base, _) = tables.append(&mesh, &pose[..1], &mut bones);
        assert_eq!(base, 600);
        assert_eq!(bones.len(), 602);
        assert_eq!(bones[600].real[3].to_bits(), 0);
        driver.deltas[0].0 = 3;
        assert!(CorrectiveTable::new(1, &bindings, &[driver]).is_err());
        Ok(())
    }
}
