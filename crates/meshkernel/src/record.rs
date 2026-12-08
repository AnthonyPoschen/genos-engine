//! What a light edit changed: the undo step of a brush stroke.
//!
//! A brush stroke moves the vertices under its dabs and (a mask stroke)
//! paints the mask there. While the document store records
//! ([`genos_docstore::Editable::begin_record`]), every such write goes
//! through [`Mesh::put_vertex`] or [`Mesh::set_mask`], which keep each value
//! as it was before its first change. The undo step is those values, not a
//! copy of the mesh, so a stroke on a sculpt level of millions of faces
//! keeps a few thousand vertices.

use std::collections::HashMap;

use crate::vec3::V3;
use crate::Mesh;

/// The values a light edit changed, as they were. Swapping it into the mesh
/// gives the values it replaced: the step back the other way.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Delta {
    /// Vertex positions, by id, ascending.
    pub positions: Vec<(u64, V3)>,
    /// Mask values (`None`: not masked), by id, ascending.
    pub mask: Vec<(u64, Option<f64>)>,
}

/// The first value of each write while recording.
#[derive(Default)]
struct Recorded {
    positions: HashMap<u64, V3>,
    mask: HashMap<u64, Option<f64>>,
}

/// The recording a document store turned on, if any. A copy of a mesh does
/// not record, and two meshes are equal whatever they record.
#[derive(Default)]
pub(crate) struct Recorder(Option<Box<Recorded>>);

impl Clone for Recorder {
    fn clone(&self) -> Self {
        Self(None)
    }
}

impl PartialEq for Recorder {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for Recorder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "Recorder(on)" } else { "Recorder(off)" })
    }
}

impl Recorder {
    pub(crate) fn is_on(&self) -> bool {
        self.0.is_some()
    }
}

fn bits(p: V3) -> [u64; 3] {
    [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()]
}

impl Mesh {
    /// Move vertex `id` to `to`, keeping its old position when recording.
    pub(crate) fn put_vertex(&mut self, id: u64, to: V3) {
        let was = self.model.vertices.insert(id, to);
        if let (Some(rec), Some(was)) = (self.record.0.as_mut(), was) {
            rec.positions.entry(id).or_insert(was);
        }
    }

    /// Keep `vertex`'s mask value before a write, when recording.
    pub(crate) fn note_mask(&mut self, vertex: u64) {
        if let Some(rec) = self.record.0.as_mut() {
            let was = self.mask.get(&vertex).copied();
            rec.mask.entry(vertex).or_insert(was);
        }
    }

    pub(crate) fn begin_record(&mut self) {
        self.record = Recorder(Some(Box::default()));
    }

    /// Stop recording: the values that changed, as they were. A write that
    /// put back the same bits is no change.
    pub(crate) fn end_record(&mut self) -> Option<Delta> {
        let rec = self.record.0.take()?;
        let mut positions: Vec<(u64, V3)> = rec
            .positions
            .into_iter()
            .filter(|(id, was)| self.model.vertices.get(id).is_none_or(|now| bits(*now) != bits(*was)))
            .collect();
        positions.sort_unstable_by_key(|(id, _)| *id);
        let mut mask: Vec<(u64, Option<f64>)> = rec
            .mask
            .into_iter()
            .filter(|(id, was)| self.mask.get(id).map(|v| v.to_bits()) != was.map(f64::to_bits))
            .collect();
        mask.sort_unstable_by_key(|(id, _)| *id);
        (!positions.is_empty() || !mask.is_empty()).then_some(Delta { positions, mask })
    }

    /// Put `delta`'s values in and return the ones they replaced. The brush
    /// index kept between strokes follows the moved vertices.
    pub(crate) fn swap_delta(&mut self, delta: Delta) -> Delta {
        let mut moved = Vec::with_capacity(delta.positions.len());
        let positions = delta
            .positions
            .into_iter()
            .filter_map(|(id, p)| {
                let slot = self.model.vertices.get_mut(&id)?;
                let was = std::mem::replace(slot, p);
                moved.push((id, was, p));
                Some((id, was))
            })
            .collect();
        let mask = delta
            .mask
            .into_iter()
            .map(|(id, value)| {
                let was = match value {
                    Some(v) => self.mask.insert(id, v),
                    None => self.mask.remove(&id),
                };
                (id, was)
            })
            .collect();
        self.sculpt_index.follow(self, &moved);
        Delta { positions, mask }
    }
}

impl Delta {
    /// One line per value: `p id x y z` or `m id value` (`m id -` is no
    /// mask). Numbers print in Rust's shortest form, which reads back to the
    /// same bits.
    #[must_use]
    pub fn to_text(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        for (id, p) in &self.positions {
            let _ = writeln!(out, "p {id} {:?} {:?} {:?}", p[0], p[1], p[2]);
        }
        for (id, v) in &self.mask {
            match v {
                Some(v) => {
                    let _ = writeln!(out, "m {id} {v:?}");
                }
                None => {
                    let _ = writeln!(out, "m {id} -");
                }
            }
        }
        out
    }

    /// Read [`Delta::to_text`] back.
    ///
    /// # Errors
    /// A line that does not read.
    pub fn from_text(text: &str) -> Result<Self, String> {
        let mut delta = Self::default();
        for line in text.lines().filter(|l| !l.is_empty()) {
            let bad = || format!("a delta line does not read: {line}");
            let parts: Vec<&str> = line.split(' ').collect();
            let id: u64 = parts.get(1).and_then(|t| t.parse().ok()).ok_or_else(bad)?;
            let num = |at: usize| parts.get(at).and_then(|t| t.parse::<f64>().ok()).ok_or_else(bad);
            match (parts.first().copied(), parts.len()) {
                (Some("p"), 5) => delta.positions.push((id, [num(2)?, num(3)?, num(4)?])),
                (Some("m"), 3) if parts[2] == "-" => delta.mask.push((id, None)),
                (Some("m"), 3) => delta.mask.push((id, Some(num(2)?))),
                _ => return Err(bad()),
            }
        }
        Ok(delta)
    }
}

#[cfg(test)]
mod tests {
    use super::Delta;

    #[test]
    fn a_delta_reads_back_bit_for_bit() {
        let delta = Delta {
            positions: vec![(3, [0.1 + 0.2, -1e-300, 5.0]), (9, [f64::MIN_POSITIVE, 1.0 / 3.0, -0.0])],
            mask: vec![(2, Some(0.123_456_789_012_345_67)), (4, None)],
        };
        let back = Delta::from_text(&delta.to_text());
        let bits = |d: &Delta| d.positions.iter().map(|(i, p)| (*i, p.map(f64::to_bits))).collect::<Vec<_>>();
        assert_eq!(back.as_ref().map(bits), Ok(bits(&delta)));
        assert_eq!(back.map(|d| d.mask), Ok(delta.mask));
    }
}
