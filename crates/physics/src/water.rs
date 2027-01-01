//! A shared water column for the renderer and the physics step. All distances are in meters.

use crate::buoyancy::prefetch::Queue;
use std::sync::{Arc, Mutex, Weak};

mod river;
mod surf;
pub use surf::{Seabed, BED_SIDE, BED_STEP};
mod thread;
mod trail;
use river::Channel;
use trail::Trail;
mod wind;

pub use thread::{WaterBatch, WaterRequest, WaterThread, WaterUpdate};

pub use crate::WidePos;
pub use genos_math::optics::GerstnerWave;
use genos_math::{f32_from_f64, optics, Vec3};
pub use wind::WindSea;

/// River points run downstream. The center lies on the surface, width spans
/// both banks and speed is in meters per second along the channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RiverPoint {
    pub center: WidePos,
    pub width: f32,
    pub depth: f32,
    pub speed: f32,
}

/// Optical properties of one region. These do not enter the force calculation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterAppearance {
    /// Scattering color in linear RGB, with each channel in 0..=1.
    pub color: [f32; 3],
    /// Visibility relative to the default water, in 0.05..=20.
    pub clarity: f32,
}

impl Default for WaterAppearance {
    fn default() -> Self {
        Self {
            color: [0.046, 0.39, 0.49],
            clarity: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterSample {
    /// Index returned when the caller added this region.
    pub region: usize,
    pub surface_y: f64,
    /// Vertical displacement from the local mean in metres.
    pub displacement: f32,
    /// Local white water from a moving hull or a river obstruction.
    pub foam: f32,
    /// Distance from the fixed bed to the current surface.
    pub depth: f32,
    /// Surface height minus the query height. Values above depth lie below the bed.
    pub immersion: f32,
    pub normal: Vec3,
    /// Water motion in world axes, meters per second.
    pub velocity: Vec3,
}

impl WaterSample {
    fn still(region: usize, point: WidePos, surface_y: f64, depth: f32) -> Self {
        Self {
            region,
            surface_y,
            displacement: 0.0,
            foam: 0.0,
            depth,
            immersion: f32_from_f64(surface_y - point.y),
            normal: Vec3::Y,
            velocity: Vec3::ZERO,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Region {
    Lake {
        polygon: Vec<[f64; 2]>,
        level: f64,
        depth: f32,
    },
    River(Channel),
    Ocean {
        level: f64,
        depth: f32,
        waves: Vec<GerstnerWave>,
        tide: Option<Tide>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Tide {
    amplitude: f32,
    period: f32,
    elapsed: f32,
}

impl Tide {
    fn motion(self, seconds: f32) -> (f32, f32) {
        let omega = std::f32::consts::TAU / self.period;
        let (sin, cos) = ((seconds % self.period + self.elapsed) * omega).sin_cos();
        (self.amplitude * sin, self.amplitude * omega * cos)
    }
}

#[derive(Debug, Default)]
struct Columns {
    regions: Vec<Region>,
    live: Mutex<Weak<Queue>>,
}

impl Clone for Columns {
    fn clone(&self) -> Self {
        Self {
            regions: self.regions.clone(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Water {
    columns: Option<Arc<Columns>>,
    appearances: Vec<WaterAppearance>,
    trail: Option<Arc<Trail>>,
    bed: Option<Arc<Seabed>>,
    beach: Option<([f32; 4], [f32; 4])>,
}

impl PartialEq for Water {
    fn eq(&self, other: &Self) -> bool {
        self.same_columns(other)
            && self.beach == other.beach
            && self.appearances == other.appearances
            && self.trail == other.trail
    }
}

impl Water {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            columns: None,
            appearances: Vec::new(),
            trail: None,
            bed: None,
            beach: None,
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.columns.is_none()
    }

    /// Compare region geometry, flow and waves independently of appearance.
    #[must_use]
    pub fn same_columns(&self, other: &Self) -> bool {
        self.shares_columns(other) || (self.bed == other.bed && self.regions() == other.regions())
    }

    fn regions(&self) -> &[Region] {
        self.columns.as_ref().map_or(&[], |c| &c.regions)
    }

    pub(crate) fn shares_columns(&self, other: &Self) -> bool {
        if self.bed != other.bed {
            return false;
        }
        match (&self.columns, &other.columns) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }

    pub(crate) fn bind(&self, queue: &Arc<Queue>) {
        if let Some(columns) = &self.columns {
            if let Ok(mut live) = columns.live.try_lock() {
                *live = Arc::downgrade(queue);
            }
        }
    }

    pub(crate) fn queue(&self) -> Option<Arc<Queue>> {
        self.columns.as_ref()?.live.try_lock().ok()?.upgrade()
    }

    /// Look up the appearance by the region index from a water sample.
    #[must_use]
    pub fn appearance(&self, index: usize) -> Option<WaterAppearance> {
        self.appearances.get(index).copied()
    }

    /// Change the appearance without changing the water column or its motion.
    ///
    /// # Errors
    /// Unknown regions and out-of-range values leave the previous appearance intact.
    pub fn set_appearance(&mut self, index: usize, value: WaterAppearance) -> Result<(), String> {
        let appearance = self
            .appearances
            .get_mut(index)
            .ok_or_else(|| format!("unknown water region {index}"))?;
        if !value.color.iter().all(|c| (0.0..=1.0).contains(c)) {
            return Err("water color needs linear RGB values from 0 to 1".into());
        }
        if !(0.05..=20.0).contains(&value.clarity) {
            return Err("water clarity must be between 0.05 and 20".into());
        }
        *appearance = value;
        Ok(())
    }

    /// Mean sea level for an editor overlay, including scenes with rivers and lakes.
    #[must_use]
    pub fn sea_level(&self) -> Option<f64> {
        self.regions().iter().find_map(|region| match region {
            Region::Ocean { level, .. } => Some(*level),
            Region::Lake { .. } | Region::River(_) => None,
        })
    }

    /// Apply a sinusoidal tide, starting at mean level on the flood plus elapsed seconds.
    ///
    /// # Errors
    /// Requires an ocean, a submerged bed and a finite period of at least one second.
    pub fn set_tide(&mut self, amplitude: f32, period: f32, elapsed: f32) -> Result<(), String> {
        let index = self.ocean_region().ok_or("tide requires an ocean")?;
        let columns = self.columns.as_mut().ok_or("missing water")?;
        let Region::Ocean { depth, tide, .. } = &mut Arc::make_mut(columns).regions[index] else {
            return Err("missing ocean".into());
        };
        if !positive(amplitude)
            || amplitude >= *depth
            || !period.is_finite()
            || period < 1.0
            || !elapsed.is_finite()
        {
            return Err(
                "tide needs amplitude below depth, period >= 1 s and finite elapsed time".into(),
            );
        }
        *tide = Some(Tide {
            amplitude,
            period,
            elapsed: elapsed % period,
        });
        Ok(())
    }

    #[must_use]
    pub fn ocean_region(&self) -> Option<usize> {
        self.regions()
            .iter()
            .position(|r| matches!(r, Region::Ocean { .. }))
    }

    #[must_use]
    pub fn ocean_only_at(&self, seconds: f32) -> Option<(f64, f32, &[GerstnerWave])> {
        let (level, depth, waves) = self.ocean_only()?;
        let offset = match self.regions() {
            [Region::Ocean {
                tide: Some(tide), ..
            }] => tide.motion(seconds).0,
            _ => 0.0,
        };
        Some((level + f64::from(offset), depth + offset, waves))
    }

    /// Mean level, bed depth and components when the sea covers the whole scene.
    /// Any local override needs the normal bank and region queries.
    #[must_use]
    pub fn ocean_only(&self) -> Option<(f64, f32, &[GerstnerWave])> {
        match self.regions() {
            [Region::Ocean {
                level,
                depth,
                waves,
                ..
            }] => Some((*level, *depth, waves)),
            _ => None,
        }
    }

    /// Add the world's sea at its mean level. An empty wave list gives still water.
    ///
    /// # Errors
    /// Rejects a second ocean, invalid dimensions and waves that can fold the surface.
    pub fn add_ocean(
        &mut self,
        level: f64,
        depth: f32,
        waves: Vec<GerstnerWave>,
    ) -> Result<usize, String> {
        if self
            .regions()
            .iter()
            .any(|r| matches!(r, Region::Ocean { .. }))
        {
            return Err("only one ocean can set sea level".into());
        }
        validate_level(level, depth)?;
        let mut steepness = 0.0;
        for (index, wave) in waves.iter().enumerate() {
            let [dx, dz] = wave.direction;
            let slope = std::f32::consts::TAU / wave.wavelength * wave.amplitude;
            if !dx.is_finite()
                || !dz.is_finite()
                || dx.hypot(dz) <= 1.0e-8
                || !wave.wavelength.is_finite()
                || wave.wavelength < 1.0e-4
                || wave.amplitude < 0.0
                || wave.steepness < 0.0
                || !(slope * wave.speed).is_finite()
            {
                return Err(format!("invalid ocean wave {index}"));
            }
            steepness += slope * wave.steepness;
        }
        if !steepness.is_finite() || steepness >= 1.0 {
            return Err("ocean waves must keep the combined steepness below 1".into());
        }
        Ok(self.insert(Region::Ocean {
            level,
            depth,
            waves,
            tide: None,
        }))
    }

    /// Add a lake inside an XZ polygon in either winding order. The boundary is wet.
    ///
    /// # Errors
    /// Rejects invalid dimensions and polygons without finite, nonzero area.
    pub fn add_lake(
        &mut self,
        polygon: Vec<[f64; 2]>,
        level: f64,
        depth: f32,
    ) -> Result<usize, String> {
        validate_level(level, depth)?;
        if polygon.len() < 3 {
            return Err("a lake needs at least three vertices".into());
        }
        let [x, z] = polygon[0];
        let area: f64 = polygon
            .windows(2)
            .map(|edge| {
                let [ax, az] = edge[0];
                let [bx, bz] = edge[1];
                (ax - x) * (bz - z) - (az - z) * (bx - x)
            })
            .sum();
        if !area.is_finite() || area == 0.0 {
            return Err("a lake needs a finite, nonzero area".into());
        }
        Ok(self.insert(Region::Lake {
            polygon,
            level,
            depth,
        }))
    }

    /// Add a channel with linear segments and round ends.
    ///
    /// # Errors
    /// Each segment needs horizontal length, positive width and depth, and nonnegative speed.
    pub fn add_river(&mut self, points: Vec<RiverPoint>) -> Result<usize, String> {
        if points.len() < 2 {
            return Err("a river needs at least two points".into());
        }
        for (index, point) in points.iter().enumerate() {
            if !finite(point.center)
                || !positive(point.width)
                || !positive(point.depth)
                || !point.speed.is_finite()
                || point.speed < 0.0
            {
                return Err(format!("invalid river point {index}"));
            }
            if index > 0 {
                let last = points[index - 1].center;
                let length = (point.center.x - last.x).hypot(point.center.z - last.z);
                if length <= 0.0 || !length.is_finite() {
                    return Err(format!(
                        "river segment ending at {index} needs horizontal length"
                    ));
                }
            }
        }
        Ok(self.insert(Region::River(Channel::new(points))))
    }

    fn insert(&mut self, region: Region) -> usize {
        let columns = Arc::make_mut(self.columns.get_or_insert_with(Arc::default));
        let index = columns.regions.len();
        columns.regions.push(region);
        self.appearances.push(WaterAppearance::default());
        index
    }

    /// Sample the newest lake or river at XZ, then fall back to the ocean.
    /// The point's Y determines immersion only. A dry XZ or invalid query returns `None`.
    #[must_use]
    pub fn sample(&self, point: WidePos, seconds: f32) -> Option<WaterSample> {
        self.sample_with_compression(point, seconds)
            .map(|(hit, _)| hit)
    }

    /// Sample the same surface and its fractional horizontal area loss for crest shading.
    /// The non-wave regions have zero compression.
    #[must_use]
    pub fn sample_with_compression(
        &self,
        point: WidePos,
        seconds: f32,
    ) -> Option<(WaterSample, f32)> {
        if !finite(point) || !seconds.is_finite() {
            return None;
        }
        let mut ocean = None;
        for (region, area) in self.regions().iter().enumerate().rev() {
            match area {
                Region::Lake {
                    polygon,
                    level,
                    depth,
                } => {
                    if inside(polygon, point) {
                        return Some((WaterSample::still(region, point, *level, *depth), 0.0));
                    }
                }
                Region::River(channel) => {
                    if let Some(hit) = channel.sample(point, region, seconds, self.trail.as_deref())
                    {
                        return Some((hit, 0.0));
                    }
                }
                Region::Ocean {
                    level,
                    depth,
                    waves,
                    tide,
                } => ocean = Some((region, *level, *depth, waves, tide)),
            }
        }
        let (region, level, depth, waves, tide) = ocean?;
        let (rise, rate) = tide.map_or((0.0, 0.0), |t| t.motion(seconds));
        let level = level + f64::from(rise);
        let depth = depth + rise;
        if waves.is_empty() {
            let mut sample = WaterSample::still(region, point, level, depth);
            sample.velocity.y = rate;
            return Some((sample, 0.0));
        }
        let (height, mut normal, mut velocity, compression) =
            optics::gerstner_surface(waves, [point.x, point.z], seconds);
        let offset = optics::shoreline_height(height, depth, optics::SHORE_CAP);
        if height.abs() > offset.abs() {
            normal = Vec3::Y;
            velocity.y = 0.0;
        }
        velocity.y += rate;
        let mut sample = WaterSample {
            normal,
            velocity,
            displacement: offset,
            ..WaterSample::still(region, point, level + f64::from(offset), depth + offset)
        };
        if let Some(bed) = &self.bed {
            bed.shoal(
                point,
                seconds,
                level,
                waves.iter().map(|w| w.amplitude).sum(),
                &mut sample,
            );
        }
        Some((sample, compression))
    }
}

fn finite(point: WidePos) -> bool {
    point.x.is_finite() && point.y.is_finite() && point.z.is_finite()
}

fn positive(value: f32) -> bool {
    value.is_finite() && value > 0.0
}

fn validate_level(level: f64, depth: f32) -> Result<(), String> {
    if !level.is_finite() || !positive(depth) {
        return Err("water needs a finite level and a finite positive depth".into());
    }
    Ok(())
}

fn inside(polygon: &[[f64; 2]], point: WidePos) -> bool {
    let mut wet = false;
    let [mut ax, mut az] = polygon[polygon.len() - 1];
    for &[bx, bz] in polygon {
        let side = (point.x - ax) * (bz - az) - (point.z - az) * (bx - ax);
        if side == 0.0
            && (ax.min(bx)..=ax.max(bx)).contains(&point.x)
            && (az.min(bz)..=az.max(bz)).contains(&point.z)
        {
            return true;
        }
        if (az > point.z) != (bz > point.z) && (side < 0.0) == (bz > az) {
            wet = !wet;
        }
        (ax, az) = (bx, bz);
    }
    wet
}
