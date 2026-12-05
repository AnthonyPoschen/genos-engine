//! Solidify: give an open sheet of faces a thickness, as Blender's Solidify
//! modifier applied: a back copy offset against the normals and a rim of
//! quads round every open edge, so a flap (an ear, a fin, a cloth hem) is a
//! closed thin shell instead of a single sheet.

use std::collections::{BTreeMap, BTreeSet};

use crate::vec3::{add, scale};
use crate::{Change, Mesh};

impl Mesh {
    /// Thicken the selected faces by `thickness` behind their normals. The
    /// front stays where it is; the back is a reversed copy; open edges of
    /// the selection get a rim of quads. New vertices join every part the
    /// vertex they were copied from belongs to. The selection becomes the
    /// whole shell.
    ///
    /// # Errors
    /// No faces selected, or a thickness that is not above zero.
    pub fn solidify_selection(&mut self, thickness: f64) -> Result<Change, String> {
        if !(thickness > 0.0 && thickness.is_finite()) {
            return Err("thickness is above zero".into());
        }
        let faces: Vec<u64> = self.selection.faces.iter().copied().collect();
        if faces.is_empty() {
            return Err("select the sheet's faces first".into());
        }
        let corners: Vec<Vec<u64>> = faces.iter().filter_map(|f| self.model.faces.get(f).cloned()).collect();
        let verts: BTreeSet<u64> = corners.iter().flatten().copied().collect();
        // Normals from the selected faces only, so the head under a flap
        // does not bend them.
        let mut sums: BTreeMap<u64, [f64; 3]> = BTreeMap::new();
        for c in &corners {
            let n = self.face_normal_of(c);
            for v in c {
                let s = sums.entry(*v).or_insert([0.0; 3]);
                *s = add(*s, n);
            }
        }
        let mut change = Change::default();
        let mut back: BTreeMap<u64, u64> = BTreeMap::new();
        for v in &verts {
            let p = self.position(*v)?;
            let n = crate::vec3::unit(sums.get(v).copied().unwrap_or([0.0; 3])).unwrap_or([0.0; 3]);
            let id = self.add_vertex(add(p, scale(n, -thickness)));
            back.insert(*v, id);
            change.added_vertices.push(id);
        }
        // Directed edges used once inside the selection are its open rim.
        let mut used: BTreeMap<(u64, u64), usize> = BTreeMap::new();
        for c in &corners {
            for (k, a) in c.iter().enumerate() {
                let b = c[(k + 1) % c.len()];
                *used.entry(if *a < b { (*a, b) } else { (b, *a) }).or_default() += 1;
            }
        }
        let mut shell: Vec<u64> = faces.clone();
        for c in &corners {
            let reversed: Vec<u64> = c.iter().rev().map(|v| back[v]).collect();
            let id = self.add_face(reversed)?;
            change.added_faces.push(id);
            shell.push(id);
            for (k, a) in c.iter().enumerate() {
                let b = c[(k + 1) % c.len()];
                if used.get(&if *a < b { (*a, b) } else { (b, *a) }) == Some(&1) {
                    let id = self.add_face(vec![b, *a, back[a], back[&b]])?;
                    change.added_faces.push(id);
                    shell.push(id);
                }
            }
        }
        let names: Vec<String> = self.parts.iter().filter(|(_, p)| verts.iter().any(|v| p.vertices.contains(v))).map(|(n, _)| n.clone()).collect();
        for name in names {
            if let Some(part) = self.parts.get_mut(&name) {
                let add: Vec<u64> = back.iter().filter(|(v, _)| part.vertices.contains(v)).map(|(_, b)| *b).collect();
                part.vertices.extend(add);
            }
        }
        self.selection.faces = shell.into_iter().collect();
        self.selection.vertices = verts.iter().chain(back.values()).copied().collect();
        self.selection.edges.clear();
        Ok(change)
    }

    pub(crate) fn face_normal_of(&self, corners: &[u64]) -> [f64; 3] {
        let p: Vec<[f64; 3]> = corners.iter().filter_map(|v| self.model.vertices.get(v).copied()).collect();
        let mut n = [0.0; 3];
        for (k, a) in p.iter().enumerate() {
            let b = p[(k + 1) % p.len()];
            n[0] += (a[1] - b[1]) * (a[2] + b[2]);
            n[1] += (a[2] - b[2]) * (a[0] + b[0]);
            n[2] += (a[0] - b[0]) * (a[1] + b[1]);
        }
        n
    }
}
