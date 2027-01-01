//! World-space paint strokes that regenerate static roots on resident ground.

mod terrain;
mod litter;
pub use terrain::{Edge, EdgePattern, Ground, Material, TerrainLayer};
mod plant_zone;
mod plants;
mod rocks;
pub use plants::planted_instances;
pub use rocks::RockFormation;
mod canopy;
pub use canopy::{CanopyPatch, SHRUB_RADIUS_M, TREE_RADIUS_M};
mod clumps;
mod models;
pub use clumps::Clump;
pub use models::planted_models;
mod exclusion;
mod forest;
mod index;
mod landscape;
pub use landscape::GrassWindow;
pub mod meadow;
mod replay;
mod zone;
pub use replay::parse_litter;
mod palette;
pub use palette::parse_mix;

use crate::strand::{Batch, Root};
use crate::{Contact, Wind};
use genos_math::Vec3;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Built-in grass variant and its near-camera density selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrassBundle {
    pub form: usize,
    pub dense: bool,
}

impl GrassBundle {
    #[must_use]
    pub fn parse(id: &str) -> Option<Self> {
        let suffix = id.strip_prefix("grass:")?;
        let dense = suffix.strip_prefix("dense:");
        match dense.unwrap_or(suffix).as_bytes() {
            [digit @ b'0'..=b'7'] => Some(Self {
                form: usize::from(*digit - b'0'),
                dense: dense.is_some(),
            }),
            _ => None,
        }
    }
}

/// Reserve room for every painted root so loading more ground always fits.
pub const MAX_RESIDENT_ROOTS: usize = 100_000;

/// Replace the grass inside one disc in the XZ plane. Distances are in meters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub center: [f32; 2],
    pub radius: f32,
    /// Strands per square meter. A density of zero erases the disc.
    pub density: u32,
    pub length: [f32; 2],
    pub width: f32,
    pub seed: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Grass {
    library: terrain::Library,
    stamps: BTreeMap<usize, terrain::Stamp>,
    strokes: Vec<Stroke>,
    formations: BTreeMap<usize, RockFormation>,
    plants: BTreeMap<usize, Arc<[[f32; 6]]>>,
    polygons: BTreeMap<usize, Arc<zone::Polygon>>,
    mixes: BTreeMap<usize, palette::Palette>,
    tree_meshes: std::collections::BTreeSet<String>,
    litter: std::collections::BTreeSet<usize>,
    exclusions: Option<Arc<exclusion::Exclusions>>,
    paint: index::Paint,
    canopy: canopy::Index,
    tiles: clumps::Tiles,
    guides_only: bool,
    air: (Wind, f32),
    planar: BTreeMap<[u32; 2], Arc<[Root]>>,
    batches: BTreeMap<[u32; 3], Batch>,
    focus: Option<Vec3>,
}

impl Grass {
    /// Paint on the supplied ground. Missing or nonfinite heights leave gaps.
    ///
    /// # Errors
    /// Invalid strokes and edits above [`MAX_RESIDENT_ROOTS`] leave the field unchanged.
    pub fn apply(
        &mut self,
        stroke: Stroke,
        height_at: impl Fn(f32, f32) -> Option<f32>,
    ) -> Result<(), String> {
        self.apply_mix(stroke, Vec::new(), height_at)
    }

    /// Paint a stable weighted selection of mesh IDs, or use the default
    /// variants when the list is empty.
    ///
    /// # Errors
    /// Rejects invalid mesh weights, empty IDs and invalid strokes.
    pub fn apply_mix(
        &mut self,
        stroke: Stroke,
        mix: Vec<(String, u32)>,
        height_at: impl Fn(f32, f32) -> Option<f32>,
    ) -> Result<(), String> {
        self.apply_ground(stroke, mix, false, height_at)
    }

    /// True when the stroke requests leaf litter beneath the foliage.
    #[must_use]
    pub fn is_litter(&self, index: usize) -> bool {
        self.litter.contains(&index)
    }

    /// Paint a weighted mesh list and choose the material beneath the plants.
    ///
    /// # Errors
    /// Rejects invalid mesh weights, empty IDs and invalid strokes.
    pub fn apply_ground(
        &mut self,
        stroke: Stroke,
        mix: Vec<(String, u32)>,
        litter: bool,
        height_at: impl Fn(f32, f32) -> Option<f32>,
    ) -> Result<(), String> {
        self.apply_zone(stroke, mix, litter, vec![], vec![], height_at)
    }

    /// Apply a disc or a simple polygon with per-entry scale ranges.
    /// Empty scales use the original brush heights. Empty points use a disc.
    ///
    /// # Errors
    /// Invalid polygons, ranges and strokes leave the field unchanged.
    pub fn apply_zone(
        &mut self,
        mut stroke: Stroke,
        mix: Vec<(String, u32)>,
        litter: bool,
        scales: Vec<[f32; 2]>,
        polygon: Vec<[f32; 2]>,
        height_at: impl Fn(f32, f32) -> Option<f32>,
    ) -> Result<(), String> {
        let index = self.strokes.len();
        if !polygon.is_empty() {
            (stroke.center, stroke.radius) = zone::bounds(&polygon)?;
        }
        if !mix.is_empty() || !scales.is_empty() {
            self.mixes
                .insert(index, palette::Palette::new(mix, scales, stroke.length[1])?);
        }
        if !polygon.is_empty() {
            self.polygons
                .insert(index, Arc::new(zone::Polygon::new(polygon)));
        }
        let result = self.paint_stroke(stroke, height_at);
        if result.is_err() {
            self.polygons.remove(&index);
            self.mixes.remove(&index);
        } else {
            self.index_canopy(index);
            if litter {
                self.litter.insert(index);
            }
        }
        result
    }

    fn paint_stroke(
        &mut self,
        stroke: Stroke,
        height_at: impl Fn(f32, f32) -> Option<f32>,
    ) -> Result<(), String> {
        stroke.validate()?;
        if let Some(eye) = self.focus {
            if !eye.length_squared().is_finite() {
                return Err("expected a finite grass eye".into());
            }
            self.paint.insert(self.strokes.len(), stroke);
            self.strokes.push(stroke);
            // Invalidate the footprint only. Paint away from the camera is just history.
            if let Err(e) = self.refresh(eye, &height_at, Some(stroke), None) {
                self.strokes.pop();
                self.reindex();
                return Err(e);
            }
            return Ok(());
        }
        stroke.validate_static()?;
        let area = self.area(self.strokes.len(), stroke);
        let replaced = stroke
            .squares()
            .filter_map(|origin| self.planar.get(&origin.map(f32::to_bits)))
            .flat_map(|roots| roots.iter())
            .filter(|root| area.contains(root.position.x, root.position.z))
            .count();
        let painted: usize = self.planar.values().map(|roots| roots.len()).sum();
        let mut room = MAX_RESIDENT_ROOTS - painted + replaced;
        let mut updates = Vec::new();
        for origin in stroke.squares() {
            let key = origin.map(f32::to_bits);
            let old = self.planar.get(&key);
            let mut roots = Vec::new();
            if let Some(previous) = old {
                roots.extend(
                    previous
                        .iter()
                        .copied()
                        .filter(|root| !area.contains(root.position.x, root.position.z)),
                );
            }
            let retained = roots.len();
            stroke.scatter(&mut roots, origin, &mut room, area)?;
            if retained == roots.len() && old.is_none_or(|previous| retained == previous.len()) {
                continue;
            }
            let replacement = patch(origin, &roots, &height_at)?;
            updates.push((key, roots, replacement));
        }
        for (key, roots, replacement) in updates {
            if roots.is_empty() {
                self.planar.remove(&key);
            } else {
                self.planar.insert(key, roots.into());
            }
            let key = [0, key[0], key[1]];
            if let Some(mut batch) = replacement {
                if let Some(old) = self.batches.get(&key) {
                    batch.resume(old);
                }
                self.batches.insert(key, batch);
            } else {
                self.batches.remove(&key);
            }
        }
        self.paint.insert(self.strokes.len(), stroke);
        self.strokes.push(stroke);
        Ok(())
    }

    /// Sample the current paint once when terrain residency changes. Keep the
    /// motion of surviving patches, including those with new ground heights.
    ///
    /// # Errors
    /// Returns an error without changing the grass if projection fails.
    pub fn reproject(&mut self, height_at: impl Fn(f32, f32) -> Option<f32>) -> Result<(), String> {
        if let Some(eye) = self.focus {
            self.refresh(eye, &height_at, None, Some(&|_, _| true))?;
            return Ok(());
        }
        let mut next = BTreeMap::new();
        for (&key, roots) in &self.planar {
            if let Some(mut batch) = patch(key.map(f32::from_bits), roots, &height_at)? {
                let key = [0, key[0], key[1]];
                if let Some(old) = self.batches.get(&key) {
                    batch.resume(old);
                }
                next.insert(key, batch);
            }
        }
        self.batches = next;
        Ok(())
    }

    #[must_use]
    pub fn strokes(&self) -> &[Stroke] {
        &self.strokes
    }

    pub fn batches(&self) -> impl ExactSizeIterator<Item = &Batch> {
        self.batches.values()
    }

    #[must_use]
    pub fn root_count(&self) -> usize {
        self.batches().map(|batch| batch.roots().len()).sum()
    }

    /// Include the lowest point of each fallen branch in the contact pass.
    pub fn step_with_trees<'a>(
        &mut self,
        dt_s: f32,
        time_s: f32,
        wind: &Wind,
        contacts: &[Contact],
        trees: impl IntoIterator<Item = &'a crate::tree::Tree>,
    ) {
        if self.batches.is_empty() {
            self.step(dt_s, time_s, wind, contacts);
            return;
        }
        let mut wood: Vec<_> = trees
            .into_iter()
            .flat_map(crate::tree::Tree::fallen_contacts)
            .collect();
        if wood.is_empty() {
            self.step(dt_s, time_s, wind, contacts);
        } else {
            wood.extend_from_slice(contacts);
            self.step(dt_s, time_s, wind, &wood);
        }
    }

    /// The last wind sample for rendering blades beyond the physical guides.
    #[must_use]
    pub fn air(&self) -> (Wind, f32) {
        self.air
    }

    pub fn step(&mut self, dt_s: f32, time_s: f32, wind: &Wind, contacts: &[Contact]) {
        if dt_s.is_finite() && dt_s > 0. && time_s.is_finite() {
            self.air = (*wind, time_s);
        }
        for batch in self.batches.values_mut().take_while(|b| b.simulated()) {
            batch.step(dt_s, time_s, wind, contacts);
        }
    }
}

impl Stroke {
    fn validate(self) -> Result<(), String> {
        if !self.center.into_iter().all(|v| v.abs() <= 131_072.0) {
            return Err("grass center must be within 131072 m of the origin on both axes".into());
        }
        if !(self.radius > 0.0 && self.radius <= 32768.0) {
            return Err("grass radius must be positive and at most 32768 m".into());
        }
        let [min, max] = self.length;
        if !(min > 0.0
            && min <= max
            && max.is_finite()
            && self.width > 0.0
            && self.width.is_finite())
        {
            return Err(
                "grass needs a positive length range in ascending order and a positive width"
                    .into(),
            );
        }
        Ok(())
    }

    fn validate_static(self) -> Result<(), String> {
        if !self.center.into_iter().all(|v| v.abs() <= 32_768.0) {
            return Err("grass center must be within 32768 m of the origin on both axes".into());
        }
        if !(self.radius > 0.0 && self.radius <= 128.0) {
            return Err("grass radius must be positive and at most 128 m".into());
        }
        let side = (2.0 * f64::from(self.radius)).ceil() + 1.0;
        if side * side * f64::from(self.density) > 4_000_000.0 {
            return Err("grass stroke exceeds 4000000 candidate roots".into());
        }
        Ok(())
    }

    fn origins(self, center: f32) -> impl Iterator<Item = f32> {
        let first = (center - self.radius).floor();
        std::iter::successors(Some(first), |v| Some(v + 1.0))
            .take_while(move |v| *v <= center + self.radius)
    }

    fn squares(self) -> impl Iterator<Item = [f32; 2]> {
        self.origins(self.center[1])
            .flat_map(move |z| self.origins(self.center[0]).map(move |x| [x, z]))
    }

    fn contains(self, x: f32, z: f32) -> bool {
        let dx = x - self.center[0];
        let dz = z - self.center[1];
        dx * dx + dz * dz <= self.radius * self.radius
    }

    fn scatter(
        self,
        roots: &mut Vec<Root>,
        [x, z]: [f32; 2],
        room: &mut usize,
        area: zone::Area<'_>,
    ) -> Result<(), String> {
        for root in self.candidates([x, z], 1., self.density) {
            if !area.contains(root.position.x, root.position.z)
                || !area.grows(root.position.x, root.position.z)
            {
                continue;
            }
            *room = room.checked_sub(1).ok_or_else(|| {
                format!("grass exceeds the limit of {MAX_RESIDENT_ROOTS} painted roots")
            })?;
            roots.push(root);
        }
        Ok(())
    }
}

pub(crate) fn mix(mut value: u32) -> u32 {
    value = (value ^ (value >> 16)).wrapping_mul(0x7feb_352d);
    value = (value ^ (value >> 15)).wrapping_mul(0x846c_a68b);
    value ^ (value >> 16)
}

fn patch(
    [x, z]: [f32; 2],
    planar: &[Root],
    height_at: &impl Fn(f32, f32) -> Option<f32>,
) -> Result<Option<Batch>, String> {
    let roots: Vec<_> = planar
        .iter()
        .copied()
        .filter_map(|mut root| {
            root.position.y =
                height_at(root.position.x, root.position.z).filter(|y| y.is_finite())?;
            Some(root)
        })
        .collect();
    let Some(first) = roots.first() else {
        return Ok(None);
    };
    let corners = [[x, z], [x + 1.0, z], [x, z + 1.0], [x + 1.0, z + 1.0]].map(|[cx, cz]| {
        let y = height_at(cx, cz)
            .filter(|y| y.is_finite())
            .unwrap_or(first.position.y);
        Vec3::new(cx, y, cz)
    });
    let length = roots.iter().map(|root| root.length).fold(0.0, f32::max);
    Batch::new(corners, Vec3::Y, length, roots).map(Some)
}
