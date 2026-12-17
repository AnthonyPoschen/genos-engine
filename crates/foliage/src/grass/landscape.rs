//! World-locked patch grids. Altitude and horizontal distance have the same cost.
//! A patch enters before the first strand grows and leaves after the last fades.
use super::{mix, Batch, Grass, Root, Stroke};
use genos_json::Value;
use genos_math::{f32_from_f64, Vec3};
use std::collections::BTreeMap;

// Side in metres and maximum roots per patch. Larger patches use broader tufts.
// The outer edge is six patch widths in strands.glsl. The selection includes
// the cell diagonal and half a snap interval, padded for wide blade edges.
const GRIDS: [(u16, u16); 5] = [(1, 248), (4, 112), (16, 64), (64, 32), (256, 16)];
const REACH: f32 = 6.0;
const PAD: f32 = 1.4;

impl Grass {
    /// Start a camera-driven field. Painting records discs at any distance.
    #[must_use]
    pub fn landscape(eye: Vec3) -> Self {
        Self {
            focus: Some(eye),
            ..Self::default()
        }
    }

    /// Load the ordered brush data once, then materialise the local window.
    ///
    /// # Errors
    /// Refuses invalid paint or ground data.
    pub fn landscape_from_json(
        value: &Value,
        eye: Vec3,
        ground: impl Fn(f32, f32) -> Option<f32>,
    ) -> Result<Self, String> {
        let mut grass = Self::landscape(eye);
        grass.strokes = value
            .get("strokes")
            .and_then(Value::as_array)
            .ok_or("expected grass strokes")?
            .iter()
            .map(Stroke::from_json)
            .collect::<Result<_, _>>()?;
        grass.reproject(ground)?;
        Ok(grass)
    }

    #[must_use]
    pub fn guide_count(&self) -> usize {
        self.batches().take_while(|batch| batch.simulated()).count() * 4
    }

    /// Returns true when the renderer needs to bind different roots.
    ///
    /// # Errors
    /// Rejects nonfinite eyes. A standalone field has no moving window.
    pub fn follow(
        &mut self,
        eye: Vec3,
        ground: impl Fn(f32, f32) -> Option<f32>,
    ) -> Result<bool, String> {
        self.refresh(eye, &ground, None, false)
    }

    pub(super) fn refresh(
        &mut self,
        eye: Vec3,
        ground: &impl Fn(f32, f32) -> Option<f32>,
        edit: Option<Stroke>,
        force: bool,
    ) -> Result<bool, String> {
        let Some(old) = self.focus else {
            return Ok(false);
        };
        if !eye.length_squared().is_finite() {
            return Err("expected a finite grass eye".into());
        }
        if self.strokes.is_empty() {
            self.focus = Some(eye);
            return Ok(false);
        }
        let mut changed = false;
        for (side, cap) in GRIDS {
            let size = f32::from(side);
            let snap = |v: Vec3| {
                let axis = |x: f32| (x * 2.0 / size).round() * 0.5 * size;
                Vec3::new(axis(v.x), axis(v.y), axis(v.z))
            };
            let center = snap(eye);
            if !force && edit.is_none() && center == snap(old) {
                continue;
            }
            let mut next = BTreeMap::new();
            let base = [
                (center.x / size).floor() * size,
                (center.z / size).floor() * size,
            ];
            let range = (REACH + PAD) * size;
            let tier = u32::from(side);
            for i in -8_i16..=8 {
                for j in -8_i16..=8 {
                    let x = base[0] + f32::from(i) * size;
                    let z = base[1] + f32::from(j) * size;
                    let mid = Vec3::new(x + size * 0.5, center.y, z + size * 0.5);
                    if (mid - center).length_squared() > range * range {
                        continue;
                    }
                    let key = [tier, x.to_bits(), z.to_bits()];
                    let touches = |s: &Stroke| {
                        let dx = s.center[0] - s.center[0].clamp(x, x + size);
                        let dz = s.center[1] - s.center[1].clamp(z, z + size);
                        dx * dx + dz * dz <= s.radius * s.radius
                    };
                    let prev = self.batches.get(&key);
                    let mut batch = if let Some(b) =
                        prev.filter(|_| !force && !edit.as_ref().is_some_and(touches))
                    {
                        b.clone()
                    } else {
                        let paint: Vec<_> = self.strokes.iter().filter(|s| touches(s)).collect();
                        if paint.is_empty() {
                            continue;
                        }
                        let Some(mut b) = scatter([x, z], side, cap, &paint, ground, center.y)?
                        else {
                            continue;
                        };
                        if let Some(old) = prev {
                            b.resume(old);
                        }
                        b
                    };
                    if !in_range(center, mid, &batch, range) {
                        continue;
                    }
                    batch.spacing = side;
                    if prev.is_none_or(|p| !std::ptr::eq(p.roots(), batch.roots())) {
                        changed = true;
                    }
                    next.insert(key, batch);
                }
            }
            self.batches.retain(|key, _| {
                if key[0] != tier {
                    return true;
                }
                changed |= !next.contains_key(key);
                false
            });
            self.batches.append(&mut next);
        }
        self.focus = Some(eye);
        Ok(changed)
    }
}

fn in_range(eye: Vec3, mid: Vec3, batch: &Batch, range: f32) -> bool {
    let corners = batch.corners();
    let low = corners.iter().map(|p| p.y).fold(f32::MAX, f32::min);
    let high = corners.iter().map(|p| p.y).fold(f32::MIN, f32::max);
    let nearest = Vec3::new(mid.x, eye.y.clamp(low, high), mid.z);
    (nearest - eye).length_squared() <= range * range
}

fn scatter(
    [x, z]: [f32; 2],
    width_m: u16,
    cap: u16,
    paint: &[&Stroke],
    ground: &impl Fn(f32, f32) -> Option<f32>,
    altitude: f32,
) -> Result<Option<Batch>, String> {
    let size = f32::from(width_m);
    let corners = [[x, z], [x + size, z], [x, z + size], [x + size, z + size]];
    let heights = corners.map(|[cx, cz]| ground(cx, cz).filter(|v| v.is_finite()));
    let reach = (REACH + PAD) * size;
    if heights
        .iter()
        .all(|y| y.is_some_and(|v| v < altitude - reach))
        || heights
            .iter()
            .all(|y| y.is_some_and(|v| v > altitude + reach))
    {
        return Ok(None);
    }
    let mut roots = Vec::new();
    // Last stroke wins, including erasures. For each seed the candidate prefix
    // is stable as density changes. Avoid visiting paint hidden by later discs.
    for (index, stroke) in paint.iter().enumerate().rev() {
        let candidates = stroke
            .density
            .saturating_mul(u32::from(width_m).pow(2))
            .min(u32::from(cap));
        let mut state = mix(stroke.seed ^ mix(x.to_bits())).wrapping_add(mix(z.to_bits()));
        for _ in 0..candidates {
            let [u, v, scale, lean_x, lean_z] = std::array::from_fn(|_| {
                state = state.wrapping_add(0x9e37_79b9);
                f32::from_bits(1.0_f32.to_bits() | (mix(state) >> 9)) - 1.0
            });
            let px = (x + u * size).min((x + size).next_down());
            let pz = (z + v * size).min((z + size).next_down());
            if !stroke.contains(px, pz)
                || paint[index + 1..]
                    .iter()
                    .any(|later| later.contains(px, pz))
            {
                continue;
            }
            let Some(elevation) = ground(px, pz).filter(|y| y.is_finite()) else {
                continue;
            };
            let width = stroke.width
                * (f32_from_f64(f64::from(stroke.density)) * size * size / f32::from(cap))
                    .sqrt()
                    .clamp(1., size.min(64.));
            roots.push(Root {
                position: Vec3::new(px, elevation, pz),
                direction: Vec3::new((lean_x - 0.5) * 0.5, 1., (lean_z - 0.5) * 0.5),
                length: stroke.length[0] + scale * (stroke.length[1] - stroke.length[0]),
                width,
                uv: [u, v],
            });
            if roots.len() == usize::from(cap) {
                break;
            }
        }
        if roots.len() == usize::from(cap)
            || corners.iter().all(|&[cx, cz]| stroke.contains(cx, cz))
        {
            break;
        }
    }
    let Some(first) = roots.first() else {
        return Ok(None);
    };
    let guides = std::array::from_fn(|i| {
        Vec3::new(
            corners[i][0],
            heights[i].unwrap_or(first.position.y),
            corners[i][1],
        )
    });
    let length = roots.iter().map(|r| r.length).fold(0., f32::max);
    Batch::new(guides, Vec3::Y, length, roots).map(Some)
}
