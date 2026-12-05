//! A mesh document as the editor's viewer reads it: plain data, no handles.
//!
//! The program that holds the documents builds one of these for a document
//! and the editor draws it. The editor never edits through it.

/// One bone at rest.
#[derive(Clone, Debug, PartialEq)]
pub struct SnapshotBone {
    pub name: String,
    pub head: [f32; 3],
    pub tail: Option<[f32; 3]>,
    /// Index of the parent in [`MeshSnapshot::bones`].
    pub parent: Option<u32>,
}

/// One check and what it found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotCheck {
    pub name: String,
    pub ok: bool,
    /// The summary when it passes, the first failure when it does not.
    pub detail: String,
}

/// What the viewer draws for one document at one revision.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshSnapshot {
    pub name: String,
    /// `native`, `asset` or `workbench`.
    pub kind: String,
    pub revision: u64,
    pub positions: Vec<[f32; 3]>,
    /// Each face as indices into `positions`.
    pub faces: Vec<Vec<u32>>,
    /// Edges the surface is cut along for unwrapping, as indices into `positions`.
    pub seams: Vec<[u32; 2]>,
    pub bones: Vec<SnapshotBone>,
    /// Per vertex, the bone that pulls it hardest and by how much.
    pub weights: Vec<Option<(u32, f32)>>,
    pub checks: Vec<SnapshotCheck>,
}

impl MeshSnapshot {
    /// The box round the points: its centre and its half diagonal.
    #[must_use]
    pub fn bounds(&self) -> ([f32; 3], f32) {
        let mut low = [f32::MAX; 3];
        let mut high = [f32::MIN; 3];
        let tails = self.bones.iter().filter_map(|bone| bone.tail);
        let heads = self.bones.iter().map(|bone| bone.head);
        for point in self.positions.iter().copied().chain(heads).chain(tails) {
            for axis in 0..3 {
                low[axis] = low[axis].min(point[axis]);
                high[axis] = high[axis].max(point[axis]);
            }
        }
        if low[0] > high[0] {
            return ([0.0; 3], 1.0);
        }
        let centre = [
            f32::midpoint(low[0], high[0]),
            f32::midpoint(low[1], high[1]),
            f32::midpoint(low[2], high[2]),
        ];
        let span = [high[0] - low[0], high[1] - low[1], high[2] - low[2]];
        let half = (span[0] * span[0] + span[1] * span[1] + span[2] * span[2]).sqrt() * 0.5;
        (centre, half.max(1.0e-3))
    }

    /// The unique edges of the faces, as index pairs with the lower first.
    #[must_use]
    pub fn edges(&self) -> Vec<[u32; 2]> {
        let mut seen = std::collections::BTreeSet::new();
        for face in &self.faces {
            for (at, from) in face.iter().enumerate() {
                let to = face[(at + 1) % face.len()];
                seen.insert([(*from).min(to), (*from).max(to)]);
            }
        }
        seen.into_iter().collect()
    }
}
