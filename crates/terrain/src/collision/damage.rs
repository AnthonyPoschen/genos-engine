//! A scene shares one record of broken pieces across movement and rendering.
mod perforation;
use super::Obstacles;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{PoisonError, RwLockReadGuard};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Piece {
    pub structure: String,
    pub piece: String,
    pub role: String,
}

impl Piece {
    /// Parse `damage.<structure>.<piece>.<role>.solid`. Other solids stay fixed.
    #[must_use]
    pub fn from_node(name: &str) -> Option<Self> {
        let mut fields = name
            .strip_prefix("damage.")?
            .strip_suffix(".solid")?
            .split('.');
        let (structure, piece, role) = (fields.next()?, fields.next()?, fields.next()?);
        if structure.is_empty()
            || piece.is_empty()
            || !matches!(role, "timber" | "door" | "wall" | "support" | "shell" | "glass")
            || fields.next().is_some()
        {
            return None;
        }
        Some(Self {
            structure: structure.into(),
            piece: piece.into(),
            role: role.into(),
        })
    }
}

#[derive(Debug, Default)]
pub(super) struct Losses {
    pub(super) split: BTreeSet<String>,
    pub(super) broken: BTreeSet<String>,
    pub(super) supports: usize,
    pub(super) collapsed: bool,
}

#[derive(Debug, Default)]
pub(super) struct Damage {
    patches: BTreeMap<(String, String), BTreeMap<[i32; 3], f32>>,
    cuts: BTreeMap<(String, String), perforation::Sheet>,
    pub(super) wear: BTreeMap<usize, f32>,
    pub(super) chips: BTreeMap<usize, super::Hit>,
    pub(super) fatigue: BTreeMap<(String, String), super::Fatigue>,
    pub(super) structures: BTreeMap<String, Losses>,
    pub(super) disabled: Vec<bool>,
    pub(super) revision: u64,
    pub(super) pulverized: BTreeSet<usize>,
    pub(super) detached: BTreeSet<usize>,
}

impl Damage {
    pub(super) fn disabled(&self, triangle: usize) -> bool {
        self.disabled.get(triangle).copied().unwrap_or(false)
    }
}

impl Obstacles {
    pub(super) fn read_damage(&self) -> RwLockReadGuard<'_, Damage> {
        self.damage.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Identify a breakable piece from a solid hit, even after it breaks.
    #[must_use]
    pub fn piece(&self, triangle: usize) -> Option<&Piece> {
        let i = self
            .pieces
            .partition_point(|(range, _)| range.end <= triangle);
        let (range, piece) = self.pieces.get(i)?;
        range.contains(&triangle).then_some(piece)
    }

    /// First triangle and identity of each destructible draw in asset order.
    pub fn pieces(&self) -> impl Iterator<Item = (usize, &Piece)> {
        self.pieces.iter().filter(|(range, _)| !range.is_empty())
            .map(|(range, piece)| (range.start, piece))
    }

    /// Active breakable surfaces touching a world-space sphere. Return one
    /// triangle per piece, including when it spans several primitives.
    #[must_use]
    pub fn pieces_in_sphere(&self, center: super::Vec3, radius: f32) -> Vec<usize> {
        if self.solid.tree.is_empty() || !radius.is_finite() || radius < 0. {
            return Vec::new();
        }
        let extent = super::Vec3::new(radius, radius, radius);
        let bounds = super::Bounds { lo: center - extent, hi: center + extent };
        let state = self.read_damage();
        let mut hits = BTreeMap::new();
        self.solid.visit(0, bounds, &mut |face| {
            let Some(piece) = self.piece(face.id) else { return };
            if !state.disabled(face.id)
                && (super::nearest(center, face.points) - center).length_squared() <= radius * radius
            {
                hits.entry((&piece.structure, &piece.piece)).or_insert(face.id);
            }
        });
        hits.into_values().collect()
    }

    /// Changes once per break, including any collapse, and once per nonempty reset.
    #[must_use]
    pub fn damage_revision(&self) -> u64 {
        self.read_damage().revision
    }

    /// True only for pieces hit directly, including the last support to break.
    #[must_use]
    pub fn was_broken(&self, structure: &str, piece: &str) -> bool {
        self.read_damage()
            .structures
            .get(structure)
            .is_some_and(|s| s.broken.contains(piece))
    }

    /// A collapse removes every piece from movement queries.
    #[must_use]
    pub fn is_destroyed(&self, structure: &str, piece: &str) -> bool {
        self.read_damage()
            .structures
            .get(structure)
            .is_some_and(|s| s.collapsed || s.broken.contains(piece))
    }

    #[must_use]
    pub fn is_collapsed(&self, structure: &str) -> bool {
        self.read_damage()
            .structures
            .get(structure)
            .is_some_and(|s| s.collapsed)
    }

    #[must_use]
    pub fn lost_supports(&self, structure: &str) -> usize {
        self.read_damage()
            .structures
            .get(structure)
            .map_or(0, |s| s.supports)
    }

    /// A wall carries all of its panes. A pane can also break on its own.
    pub(super) fn remove_panes(&self, state: &mut Damage, wall: &Piece) {
        for (range, pane) in &self.pieces {
            if pane.role == "glass" && pane.structure == wall.structure
                && pane.piece.split_once("+pane-").is_some_and(|(owner, _)| owner == wall.piece)
            {
                state.disabled[range.clone()].fill(true);
                state.structures.entry(pane.structure.clone()).or_default()
                    .broken.insert(pane.piece.clone());
            }
        }
    }

    /// Break the hit piece once. Only distinct support losses count toward collapse.
    /// Returns false for fixed surfaces and pieces already lost.
    pub fn destroy_piece(&self, triangle: usize, collapse_threshold: usize) -> bool {
        let Some(hit) = self.piece(triangle) else {
            return false;
        };
        let mut state = self.damage.write().unwrap_or_else(PoisonError::into_inner);
        let losses = state.structures.entry(hit.structure.clone()).or_default();
        if losses.collapsed || !losses.broken.insert(hit.piece.clone()) {
            return false;
        }
        if hit.role == "support" {
            losses.supports += 1;
            losses.collapsed = losses.supports >= collapse_threshold;
        }
        let collapsed = losses.collapsed;
        state.disabled.resize(self.triangles(), false);
        if hit.role != "glass" && !collapsed {
            self.remove_panes(&mut state, hit);
        }
        for (range, part) in &self.pieces {
            if part.structure == hit.structure && (collapsed || part.piece == hit.piece) {
                state.disabled[range.clone()].fill(true);
            }
        }
        state.revision += 1;
        true
    }

    /// Restore the original scenery without a reload or a new spatial index.
    pub fn reset_damage(&self) {
        let mut state = self.damage.write().unwrap_or_else(PoisonError::into_inner);
        if !state.structures.is_empty()
            || !state.patches.is_empty()
            || !state.cuts.is_empty()
            || !state.wear.is_empty()
            || !state.fatigue.is_empty()
            || self
                .rubble
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .loose_changed()
        {
            state.structures.clear();
            state.detached.clear();
            state.pulverized.clear();
            state.wear.clear();
            state.chips.clear();
            state.cuts.clear();
            state.patches.clear();
            state.fatigue.clear();
            self.rubble
                .write()
                .unwrap_or_else(PoisonError::into_inner)
                .reset();
            state.disabled.clear();
            state.revision += 1;
        }
    }

    #[must_use]
    pub fn fatigue(&self, triangle: usize) -> f32 {
        let Some(piece) = self.piece(triangle) else {
            return 0.;
        };
        self.read_damage()
            .fatigue
            .get(&(piece.structure.clone(), piece.piece.clone()))
            .map_or(0., super::Fatigue::fraction)
    }
}

impl Obstacles {
    /// Read a sparse surface sample in game-defined panel coordinates.
    #[must_use]
    pub fn patch_wear(&self, face: usize, key: [i32; 3]) -> f32 {
        let Some(piece) = self.piece(face) else { return 0. };
        let state = self.read_damage();
        if state.patches.is_empty() { return 0.; }
        state.patches.get(&(piece.structure.clone(), piece.piece.clone()))
            .and_then(|patches| patches.get(&key)).copied().unwrap_or_default()
    }

    /// Update one patch atomically. The rule can sample nearby wear without
    /// walking the mesh. It must not re-enter the obstacle index.
    pub fn wear_patch(&self, face: usize, key: [i32; 3], rule: impl FnOnce(&dyn Fn([i32; 3]) -> f32) -> f32) {
        let Some(piece) = self.piece(face) else { return };
        let mut state = self.damage.write().unwrap_or_else(PoisonError::into_inner);
        if state.disabled(face) { return; }
        let patches = state.patches.entry((piece.structure.clone(),piece.piece.clone())).or_default();
        let value = rule(&|k| patches.get(&k).copied().unwrap_or_default());
        if value > 0. && value.is_finite() {
            patches.insert(key, value.min(1.));
        }
    }
}
