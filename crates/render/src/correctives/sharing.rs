//! Match garment bindings to the body once. A match permits reuse only
//! when the relevant pose records also agree in the current frame.
use super::{index_of, BoneDualQuat, CorrectiveTable};
use std::{
    collections::{BTreeSet, HashMap},
    hash::{Hash, Hasher},
    sync::{Arc, Weak},
};

#[derive(Debug)]
pub(super) struct Alias {
    pub source: Weak<CorrectiveTable>,
    pub offset: u32,
    inputs: Vec<(usize, usize)>,
}

impl Alias {
    pub fn matches(&self, layer: &[BoneDualQuat], source: &[BoneDualQuat]) -> bool {
        self.inputs.iter().all(|&(a, b)| layer[a] == source[b])
    }
}

#[derive(Eq, PartialEq, Hash)]
struct Signature {
    joints: [u32; 2],
    weights: [u32; 4],
    offsets: Vec<[u32; 4]>,
}

impl CorrectiveTable {
    fn signature(&self, i: usize, drivers: &[u32]) -> Signature {
        let binding = self.records[i];
        let [lower, upper, start, len] = binding.real.map(f32::to_bits);
        let offsets = (start..start + len)
            .map(|index| {
                let pair = self.records[index_of(self.vertices) + index_of(index) / 2];
                let delta = if index.is_multiple_of(2) {
                    pair.real
                } else {
                    pair.dual
                };
                let [x, y, z, driver] = delta.map(f32::to_bits);
                [x, y, z, drivers[index_of(driver)]]
            })
            .collect();
        Signature {
            joints: [lower, upper],
            weights: binding.dual.map(f32::to_bits),
            offsets,
        }
    }

    /// Allow the layer to read a body's computed transforms. Every vertex
    /// needs a matching ordered binding. Keep the original table for poses
    /// that diverge, for culling and for devices without the compute path.
    pub fn share_with(&mut self, source: &Arc<Self>) -> bool {
        if self.alias.is_some() || source.alias.is_some() || self.vertices == 0 {
            return false;
        }
        let Some(drivers) = self
            .definitions
            .iter()
            .map(|d| {
                source
                    .definitions
                    .iter()
                    .position(|s| s == d)
                    .and_then(|v| u32::try_from(v).ok())
            })
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let original: Vec<_> = (0..u32::try_from(source.drivers).unwrap_or_default()).collect();
        let lookup: HashMap<_, _> = (0..source.vertices)
            .map(|i| (source.signature(index_of(i), &original), i))
            .collect();
        let mut joints = BTreeSet::new();
        let mut remap = Vec::new();
        for i in 0..index_of(self.vertices) {
            let sig = self.signature(i, &drivers);
            let Some(&index) = lookup.get(&sig) else {
                return false;
            };
            for pair in sig.joints {
                joints.insert(index_of(pair & 65535));
                joints.insert(index_of(pair >> 16));
            }
            remap.push(index);
        }
        let Ok(offset) = u32::try_from(self.records.len()) else {
            return false;
        };
        let mut inputs: Vec<_> = joints.into_iter().map(|j| (j, j)).collect();
        inputs.extend(drivers.into_iter().enumerate().map(|(i, j)| {
            (
                index_of(self.bones) + i,
                index_of(source.bones) + index_of(j),
            )
        }));
        let mut digest = std::collections::hash_map::DefaultHasher::new();
        self.key.hash(&mut digest);
        remap.hash(&mut digest);
        self.key = digest.finish();
        for group in remap.chunks(8) {
            let mut record = BoneDualQuat::IDENTITY;
            for (slot, &id) in record.real.iter_mut().chain(&mut record.dual).zip(group) {
                *slot = f32::from_bits(id);
            }
            self.records.push(record);
        }
        self.alias = Some(Alias {
            source: Arc::downgrade(source),
            offset,
            inputs,
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::correctives::Tables;
    use genos_scene::SnapshotCorrective;

    #[test]
    fn matching_layers_share_until_their_drivers_or_bones_diverge() -> Result<(), String> {
        let mut shape = SnapshotCorrective {
            bone: 0,
            parent: None,
            axis: [1., 0., 0.],
            trigger_deg: 45.,
            falloff_deg: 15.,
            deltas: vec![(0, [0.1, 0., 0.]), (1, [0.2, 0., 0.])],
        };
        let binding = ([0; 4], [1., 0., 0., 0.]);
        let body = Arc::new(CorrectiveTable::new(2, &[binding; 2], &[shape.clone()])?);
        shape.deltas.remove(0);
        shape.deltas[0].0 = 0;
        let mut garment = CorrectiveTable::new(1, &[binding], &[shape.clone()])?;
        assert!(garment.share_with(&body));
        let garment = Arc::new(garment);
        let mut tables = Tables::default();
        let mut bones = Vec::new();
        let pose = [BoneDualQuat::IDENTITY; 3];
        tables.append(&body, &pose, &mut bones);
        tables.append(&garment, &pose[..2], &mut bones);
        assert_eq!(tables.jobs.len(), 1);
        assert_eq!(tables.shared, 1);
        for i in 0..2 {
            let mut changed = pose;
            changed[i].dual[0] = 0.5;
            tables.append(&garment, &changed[..2], &mut bones);
        }
        assert_eq!(tables.jobs.len(), 3);
        shape.deltas[0].1[0] = 0.25;
        assert!(!CorrectiveTable::new(1, &[binding], &[shape])?.share_with(&body));
        Ok(())
    }
}
