//! What an equipped slot option does to the wearer: the regions it hides and
//! the slot shapes it drives (`docs/systems/slot-hides-and-shapes.md`).
//!
//! A region is a part of this mesh; its faces are the faces whose corners
//! are all in the part or its children. A slot shape is a corrective shape
//! with the `slots` driver; its offsets go on the rest positions before
//! skinning. Both are a pure function of the document and the equipped
//! options, so the layer check, clip sampling and the viewer read the same
//! answer.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use genos_meshcheck::model::{CorrectiveShape, Driver};

use crate::layers::SlotOption;
use crate::vec3::{length, sub, V3};
use crate::Mesh;

/// Offsets below this length are not recorded in a slot shape.
const MOVED: f64 = 1e-12;

/// What `record_slot_shape` recorded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recorded {
    pub vertices: usize,
    pub max_offset: f64,
}

/// The faces of each region in one run: the order a game draws the mesh in,
/// so a hidden region is one or a few skipped ranges.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DrawGroups {
    /// Every face id, in draw order.
    pub faces: Vec<u64>,
    /// Per region, its runs in `faces` as `[first, end)`.
    pub regions: BTreeMap<String, Vec<[u32; 2]>>,
}

impl DrawGroups {
    /// The runs of `faces` the regions `hidden` hold, merged and in order.
    #[must_use]
    pub fn hidden_ranges(&self, hidden: &[String]) -> Vec<[u32; 2]> {
        let mut runs: Vec<[u32; 2]> = hidden.iter().filter_map(|r| self.regions.get(r)).flatten().copied().collect();
        runs.sort_unstable();
        merge(runs)
    }
}

fn merge(sorted: Vec<[u32; 2]>) -> Vec<[u32; 2]> {
    let mut out: Vec<[u32; 2]> = Vec::new();
    for [a, b] in sorted {
        match out.last_mut() {
            Some(last) if a <= last[1] => last[1] = last[1].max(b),
            _ => out.push([a, b]),
        }
    }
    out
}

fn index(at: usize) -> u32 {
    u32::try_from(at).unwrap_or(u32::MAX)
}

impl Mesh {
    /// The option each slot has equipped: its active option, or the one
    /// `choices` names for it (`none` clears it).
    fn equipped<'a>(&'a self, choices: &'a BTreeMap<String, String>) -> impl Iterator<Item = &'a SlotOption> + 'a {
        self.slots.values().filter_map(move |slot| slot.worn_option(choices.get(&slot.name).or(slot.active.as_ref()).map(String::as_str)))
    }

    /// The weight of each slot shape the equipped options drive (`choices`
    /// as in [`Mesh::hidden_regions`]). Weights of one shape add and stop at 1.
    #[must_use]
    pub fn shape_weights(&self, choices: &BTreeMap<String, String>) -> BTreeMap<String, f64> {
        let mut out: BTreeMap<String, f64> = BTreeMap::new();
        for option in self.equipped(choices) {
            for (shape, w) in &option.shapes {
                let total = out.entry(shape.clone()).or_insert(0.0);
                *total = (*total + w).min(1.0);
            }
        }
        out
    }

    /// The regions the equipped options hide, each with its faces. `choices`
    /// overrides a slot's active option (slot name to option name, `none` for
    /// no option); empty means the document's active options. A region that
    /// is not a part hides nothing (the asset check reports it).
    #[must_use]
    pub fn hidden_regions(&self, choices: &BTreeMap<String, String>) -> BTreeMap<String, Vec<u64>> {
        let mut out = BTreeMap::new();
        for option in self.equipped(choices) {
            for region in &option.hides {
                if out.contains_key(region) {
                    continue;
                }
                if let Ok(faces) = self.part_faces(region) {
                    out.insert(region.clone(), faces);
                }
            }
        }
        out
    }

    /// Every face the equipped options hide.
    #[must_use]
    pub fn hidden_faces(&self, choices: &BTreeMap<String, String>) -> BTreeSet<u64> {
        self.hidden_regions(choices).into_values().flatten().collect()
    }

    /// The rest positions with the slot shapes at `weights` on: borrowed
    /// when no slot shape is on.
    #[must_use]
    pub fn worn_rest(&self, weights: &BTreeMap<String, f64>) -> Cow<'_, BTreeMap<u64, V3>> {
        let on = self.model.correctives.iter().any(|c| c.is_slot_shape() && weights.get(&c.name).is_some_and(|w| *w > 0.0));
        if on {
            Cow::Owned(self.model.slot_shaped(weights))
        } else {
            Cow::Borrowed(&self.model.vertices)
        }
    }

    /// The names of the slot shapes.
    #[must_use]
    pub fn slot_shape_names(&self) -> Vec<String> {
        self.model.correctives.iter().filter(|c| c.is_slot_shape()).map(|c| c.name.clone()).collect()
    }

    /// Refuse an option whose hides name no part or whose shapes name no slot shape.
    pub(crate) fn check_option_effects(&self, slot: &str, option: &SlotOption) -> Result<(), String> {
        if let Some(missing) = option.hides.iter().find(|r| !self.parts.contains_key(*r)) {
            return Err(format!("slot {slot} option {}: hides names {missing}, which is not a part; a region is a part of this mesh", option.name));
        }
        let shapes = self.slot_shape_names();
        if let Some(missing) = option.shapes.keys().find(|s| !shapes.contains(s)) {
            let known = if shapes.is_empty() { "there are none; add one with record_slot_shape".to_owned() } else { format!("they are {}", shapes.join(", ")) };
            return Err(format!("slot {slot} option {}: {missing} is not a slot shape; {known}", option.name));
        }
        Ok(())
    }

    /// Set what option `option` of slot `slot` hides and the shapes it
    /// drives. A field left `None` keeps its value.
    ///
    /// # Errors
    /// Unknown slot or option, a region that is not a part, or a shape that
    /// is not a slot shape. Nothing changes then.
    pub fn set_option_effects(&mut self, slot: &str, option: &str, hides: Option<Vec<String>>, shapes: Option<BTreeMap<String, f64>>) -> Result<(), String> {
        self.set_option_effects_with(slot, option, hides, shapes, None)
    }

    /// As [`Mesh::set_option_effects`], with `sockets` that replace the
    /// option's sockets when given (surface anchors placed at rest).
    ///
    /// # Errors
    /// As [`Mesh::set_option_effects`], or a socket's anchor does not fit.
    pub fn set_option_effects_with(&mut self, slot: &str, option: &str, hides: Option<Vec<String>>, shapes: Option<BTreeMap<String, f64>>, sockets: Option<Vec<crate::links::Socket>>) -> Result<(), String> {
        let found = self.slots.get(slot).ok_or_else(|| format!("no slot named {slot}"))?;
        let mut changed = if option == "none" {
            found.none.clone().unwrap_or_else(SlotOption::none)
        } else {
            found.option(option).ok_or_else(|| format!("{option} is not an option of slot {slot}; none sets what the slot does with nothing on"))?.clone()
        };
        if let Some(hides) = hides {
            changed.hides = hides;
        }
        if let Some(shapes) = shapes {
            changed.shapes = shapes;
        }
        if let Some(sockets) = sockets {
            changed.sockets = sockets.into_iter().map(|s| self.anchored_socket(s)).collect::<Result<_, _>>()?;
        }
        self.check_option_effects(slot, &changed)?;
        if let Some(target) = self.slots.get_mut(slot).and_then(|s| s.option_mut(option)) {
            *target = changed;
        }
        Ok(())
    }

    /// Record slot shape `name` from a sculpt: the offsets are the current
    /// positions minus those at checkpoint `base`. The positions then go back
    /// to `base`, so the rest pose is as it was and the shape holds the change.
    ///
    /// # Errors
    /// No checkpoint `base`, the vertices differ from `base` (the topology
    /// changed), or nothing moved.
    pub fn record_slot_shape(&mut self, name: &str, base: &str) -> Result<Recorded, String> {
        self.record_corrective(name, base, Driver::Slots)
    }

    /// Record corrective shape `name` with `driver` from a sculpt, as
    /// [`Self::record_slot_shape`]. For a bone driver the offsets are in the
    /// rest frame of the driver bone's parent: sculpt the fix in the rest
    /// pose with the parent's turn taken out.
    ///
    /// # Errors
    /// No checkpoint `base`, the vertices differ from `base` (the topology
    /// changed), or nothing moved.
    pub fn record_corrective(&mut self, name: &str, base: &str, driver: Driver) -> Result<Recorded, String> {
        let before = self
            .checkpoints
            .get(base)
            .ok_or_else(|| format!("no checkpoint named {base}; make one before the sculpt"))?
            .mesh
            .clone()
            .ok_or_else(|| format!("checkpoint {base} was pruned; it keeps no mesh"))?;
        let then = &before.model.vertices;
        let added = self.model.vertices.keys().filter(|v| !then.contains_key(v)).count();
        let removed = then.keys().filter(|v| !self.model.vertices.contains_key(v)).count();
        if added + removed > 0 {
            return Err(format!("the vertices changed since {base} ({added} added, {removed} removed); a corrective shape moves the same vertices, so sculpt without adding or deleting"));
        }
        let mut deltas = BTreeMap::new();
        let mut max_offset = 0.0_f64;
        for (id, now) in &self.model.vertices {
            let d = sub(*now, then[id]);
            let len = length(d);
            if len > MOVED {
                deltas.insert(*id, d);
                max_offset = max_offset.max(len);
            }
        }
        if deltas.is_empty() {
            return Err(format!("nothing moved since {base}; sculpt the shape first"));
        }
        let vertices = deltas.len();
        self.add_corrective_shape(CorrectiveShape { name: name.to_owned(), driver, deltas })?;
        for (id, p) in then {
            self.model.vertices.insert(*id, *p);
        }
        Ok(Recorded { vertices, max_offset })
    }

    /// The faces in draw order, each region's faces in one run where the
    /// regions allow. Regions are the parts any slot option shows or hides.
    /// Faces sort by the set of regions holding them, then by id, so the
    /// order is the same on every machine.
    #[must_use]
    pub fn draw_groups(&self) -> DrawGroups {
        let mut names: Vec<String> = Vec::new();
        for option in self.slots.values().flat_map(|s| s.options.iter()) {
            for region in option.hides.iter().chain(option.parts()) {
                if !names.contains(region) {
                    names.push(region.clone());
                }
            }
        }
        names.sort();
        let members: Vec<BTreeSet<u64>> = names.iter().map(|r| self.part_faces(r).unwrap_or_default().into_iter().collect()).collect();
        let mut keyed: Vec<(Vec<usize>, u64)> = self
            .model
            .faces
            .keys()
            .map(|face| ((0..names.len()).filter(|i| members[*i].contains(face)).collect(), *face))
            .collect();
        keyed.sort();
        let mut regions: BTreeMap<String, Vec<[u32; 2]>> = BTreeMap::new();
        for (at, (signature, _)) in keyed.iter().enumerate() {
            for i in signature {
                let runs = regions.entry(names[*i].clone()).or_default();
                match runs.last_mut() {
                    Some(last) if last[1] == index(at) => last[1] = index(at + 1),
                    _ => runs.push([index(at), index(at + 1)]),
                }
            }
        }
        DrawGroups { faces: keyed.into_iter().map(|(_, f)| f).collect(), regions }
    }
}
