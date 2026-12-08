//! What a light edit changed: the undo step of a brush stroke or a select.
//!
//! A brush stroke moves the vertices under its dabs and (a mask stroke)
//! paints the mask there. While the document store records
//! ([`genos_docstore::Editable::begin_record`]), every such write goes
//! through [`Mesh::put_vertex`] or [`Mesh::set_mask`], which keep each value
//! as it was before its first change. The undo step is those values, not a
//! copy of the mesh, so a stroke on a sculpt level of millions of faces
//! keeps a few thousand vertices. A stroke under a group lock, a live mirror
//! or `within` writes the locked vertices back and the mirror images through
//! the same call (`document/light.rs`). A select keeps the selection (and a
//! `selection_save` the saved selection) as it was.
//!
//! One case cannot stay light: a live-mirrored stroke that moves a vertex
//! across the plane, or off it, changes the faces. The delta then keeps the
//! whole document from before the edit ([`Delta::whole`]).

use std::collections::{BTreeMap, HashMap};

use crate::select::Selection;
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
    /// The selection, when the edit changed it.
    pub selection: Option<Selection>,
    /// Saved selections the edit wrote, by name (`None`: none was saved).
    pub saved: Vec<(String, Option<Selection>)>,
    /// The whole document from before the edit, when the edit could not stay
    /// light. The other fields are then empty.
    pub whole: Option<Box<Mesh>>,
}

/// The first value of each write while recording.
#[derive(Default)]
struct Recorded {
    positions: HashMap<u64, V3>,
    mask: HashMap<u64, Option<f64>>,
    selection: Option<Selection>,
    saved: BTreeMap<String, Option<Selection>>,
    /// The first position of each vertex the current command wrote, while a
    /// lock or a mirror is applied after it.
    command: Option<HashMap<u64, V3>>,
    /// The whole document from before the edit, once it could not stay light.
    whole: Option<Box<Mesh>>,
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
            if let Some(command) = rec.command.as_mut() {
                command.entry(id).or_insert(was);
            }
        }
    }

    /// Keep the selection before a select changes it, when recording.
    pub(crate) fn note_selection(&mut self) {
        if let Some(rec) = self.record.0.as_mut() {
            if rec.selection.is_none() {
                rec.selection = Some(self.selection.clone());
            }
        }
    }

    /// Keep the saved selection `name` before a save writes it, when recording.
    pub(crate) fn note_saved(&mut self, name: &str) {
        if let Some(rec) = self.record.0.as_mut() {
            if !rec.saved.contains_key(name) {
                rec.saved.insert(name.to_owned(), self.saved_selections.get(name).cloned());
            }
        }
    }

    /// Start keeping the first position of each vertex the next writes
    /// change, for one command.
    pub(crate) fn begin_command_log(&mut self) {
        if let Some(rec) = self.record.0.as_mut() {
            rec.command = Some(HashMap::default());
        }
    }

    /// A copy of the command log so far.
    pub(crate) fn command_log(&self) -> HashMap<u64, V3> {
        self.record.0.as_ref().and_then(|rec| rec.command.clone()).unwrap_or_default()
    }

    /// The first position of each vertex written since
    /// [`Mesh::begin_command_log`].
    pub(crate) fn end_command_log(&mut self) -> HashMap<u64, V3> {
        self.record.0.as_mut().and_then(|rec| rec.command.take()).unwrap_or_default()
    }

    /// Give up the light record: keep the whole document from before the
    /// edit instead (the recorded first values put back), for an edit that
    /// changes the faces. Later writes are not kept one by one.
    pub(crate) fn record_whole(&mut self) {
        let Some(rec) = self.record.0.take() else { return };
        if rec.whole.is_some() {
            self.record = Recorder(Some(rec));
            return;
        }
        let Recorded { positions, mask, selection, saved, .. } = *rec;
        let back = Delta {
            positions: positions.into_iter().collect(),
            mask: mask.into_iter().collect(),
            selection,
            saved: saved.into_iter().collect(),
            whole: None,
        };
        let forward = self.swap_delta(back);
        let before = Box::new(self.clone());
        self.swap_delta(forward);
        self.record = Recorder(Some(Box::new(Recorded { whole: Some(before), ..Recorded::default() })));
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
        if let Some(before) = rec.whole {
            return (*before != *self).then(|| Delta { whole: Some(before), ..Delta::default() });
        }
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
        let selection = rec.selection.filter(|was| *was != self.selection);
        let saved: Vec<(String, Option<Selection>)> = rec.saved.into_iter().filter(|(name, was)| self.saved_selections.get(name) != was.as_ref()).collect();
        let delta = Delta { positions, mask, selection, saved, whole: None };
        (!delta.is_empty()).then_some(delta)
    }

    /// Put `delta`'s values in and return the ones they replaced. The brush
    /// index kept between strokes follows the moved vertices.
    pub(crate) fn swap_delta(&mut self, delta: Delta) -> Delta {
        if let Some(whole) = delta.whole {
            let was = std::mem::replace(self, *whole);
            return Delta { whole: Some(Box::new(was)), ..Delta::default() };
        }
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
        let selection = delta.selection.map(|s| std::mem::replace(&mut self.selection, s));
        let saved = delta
            .saved
            .into_iter()
            .map(|(name, value)| {
                let was = match value {
                    Some(s) => self.saved_selections.insert(name.clone(), s),
                    None => self.saved_selections.remove(&name),
                };
                (name, was)
            })
            .collect();
        Delta { positions, mask, selection, saved, whole: None }
    }
}

fn merge<K: Ord, V>(older: &mut Vec<(K, V)>, newer: Vec<(K, V)>) {
    let mut joined: BTreeMap<K, V> = std::mem::take(older).into_iter().collect();
    for (key, value) in newer {
        joined.entry(key).or_insert(value);
    }
    *older = joined.into_iter().collect();
}

impl Delta {
    /// Nothing changed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.positions.is_empty() && self.mask.is_empty() && self.selection.is_none() && self.saved.is_empty() && self.whole.is_none()
    }

    /// Whether it is an undo step: a change to the selection or the saved
    /// selections alone is not (see `Editable::undoable_change`).
    #[must_use]
    pub fn is_step(&self) -> bool {
        self.whole.is_some() || !self.positions.is_empty() || !self.mask.is_empty()
    }

    /// Join `newer`, a later edit's delta, into this one: a value this one
    /// keeps stays, so it puts back the state from before both. A whole
    /// document already holds every value.
    pub fn fold(&mut self, newer: Self) {
        if self.whole.is_some() {
            return;
        }
        merge(&mut self.positions, newer.positions);
        merge(&mut self.mask, newer.mask);
        if self.selection.is_none() {
            self.selection = newer.selection;
        }
        merge(&mut self.saved, newer.saved);
    }

    /// One line per value: `p id x y z` or `m id value` (`m id -` is no
    /// mask), `s {selection}`, and `n {name, selection}` for a saved
    /// selection (`selection` null: none was saved). Numbers print in Rust's
    /// shortest form, which reads back to the same bits. A whole document is
    /// `whole` on the first line and the document's text after it.
    #[must_use]
    pub fn to_text(&self) -> String {
        use std::fmt::Write as _;
        if let Some(whole) = &self.whole {
            return format!("{WHOLE}\n{}", whole.save_text());
        }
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
        if let Some(selection) = &self.selection {
            let _ = writeln!(out, "s {}", genos_json::encode(&crate::save::selection_value(selection)));
        }
        for (name, selection) in &self.saved {
            let value = selection.as_ref().map_or(genos_json::Value::Null, crate::save::selection_value);
            let pair = genos_json::object([("name", genos_json::string(name.as_str())), ("selection", value)]);
            let _ = writeln!(out, "n {}", genos_json::encode(&pair));
        }
        out
    }

    /// Read [`Delta::to_text`] back.
    ///
    /// # Errors
    /// A line that does not read.
    pub fn from_text(text: &str) -> Result<Self, String> {
        if let Some(rest) = text.strip_prefix(WHOLE).and_then(|r| r.strip_prefix('\n')) {
            return Mesh::load_text(rest).map(|m| Self { whole: Some(Box::new(m)), ..Self::default() });
        }
        let mut delta = Self::default();
        for line in text.lines().filter(|l| !l.is_empty()) {
            let bad = || format!("a delta line does not read: {line}");
            if let Some(json) = line.strip_prefix("s ") {
                delta.selection = Some(crate::save::selection_from(&genos_json::parse(json)?)?);
                continue;
            }
            if let Some(json) = line.strip_prefix("n ") {
                let pair = genos_json::parse(json)?;
                let name = pair.get("name").and_then(genos_json::Value::as_str).ok_or_else(bad)?.to_owned();
                let selection = match pair.get("selection") {
                    None | Some(genos_json::Value::Null) => None,
                    Some(s) => Some(crate::save::selection_from(s)?),
                };
                delta.saved.push((name, selection));
                continue;
            }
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

/// The first line of a delta that keeps the whole document.
const WHOLE: &str = "whole";

#[cfg(test)]
mod tests {
    use super::Delta;

    #[test]
    fn a_delta_reads_back_bit_for_bit() {
        let delta = Delta {
            positions: vec![(3, [0.1 + 0.2, -1e-300, 5.0]), (9, [f64::MIN_POSITIVE, 1.0 / 3.0, -0.0])],
            mask: vec![(2, Some(0.123_456_789_012_345_67)), (4, None)],
            ..Delta::default()
        };
        let back = Delta::from_text(&delta.to_text());
        let bits = |d: &Delta| d.positions.iter().map(|(i, p)| (*i, p.map(f64::to_bits))).collect::<Vec<_>>();
        assert_eq!(back.as_ref().map(bits), Ok(bits(&delta)));
        assert_eq!(back.map(|d| d.mask), Ok(delta.mask));
    }

    #[test]
    fn a_selection_and_a_whole_document_read_back() {
        let mut picked = crate::select::Selection::default();
        picked.vertices.extend([4, 9]);
        let delta = Delta { selection: Some(picked.clone()), saved: vec![("front".into(), Some(picked)), ("gone".into(), None)], ..Delta::default() };
        assert_eq!(Delta::from_text(&delta.to_text()), Ok(delta));
        let whole = Delta { whole: Some(Box::new(crate::primitives::uv_sphere(1.0, 8, 6).unwrap_or_default())), ..Delta::default() };
        assert_eq!(Delta::from_text(&whole.to_text()), Ok(whole));
    }
}
