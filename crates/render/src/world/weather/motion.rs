//! Interpolate transported cloud extinction before both the eye and solar
//! integrals. Blending the final colours would give two overlapping shadows.
use super::{word, World, COLUMN_BYTES};
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub(in crate::world) struct CloudMotion {
    target: Option<(u64, Arc<[u8]>)>,
    changes: Arc<[Change]>,
    phase: f32,
    previous_drift: Option<([f32; 2], f32)>,
    current_drift: Option<([f32; 2], f32)>,
}

#[derive(Debug)]
enum Change {
    Ceiling(usize, f32),
    Support(usize, u32),
    Outflow(usize, f32, f32),
    Cloud(usize, [Layer; 2], [Layer; 2]),
}

#[derive(Debug, Clone, Copy)]
struct Layer {
    extinction: f32,
    particles: f32,
    scale: f32,
    dust: f32,
    attachment: f32,
}

fn scalar(bytes: &[u8], at: usize) -> f32 {
    f32::from_bits(word(bytes, at))
}

fn layers(bytes: &[u8], at: usize) -> [Layer; 2] {
    [0, 1].map(|i| {
        let extinction = scalar(bytes, at + 16 + 4 * i);
        let f = at + 30 + 2 * i;
        let fraction = u16::from_le_bytes([bytes[f], bytes[f + 1]]);
        let particles = extinction * (f32::from(fraction) / 65535.);
        Layer {
            extinction,
            particles,
            scale: if bytes[at + 34] >= 192 {
                f32::from(bytes[at + 34] - 1) + (1. + f32::from(bytes[at + 20])) / 256.
            } else {
                f32::from(bytes[at + 34])
            },
            dust: f32::from(bytes[at + 35]),
            attachment: if bytes[at + 34] >= 192 {
                255.
            } else {
                f32::from(bytes[at + 20])
            },
        }
    })
}

// Only the projected cloud changes. Ground, runoff, low fog and masked
// parent links always belong to the latest simulation snapshot.
fn changes(old: &[u8], new: &[u8]) -> Vec<Change> {
    let mut result = Vec::new();
    let mut at = 0;
    if old[28] != new[28] {
        return result;
    }
    for _ in 0..=new[28] {
        // Each grid has a 48-byte header. Check origin, size and pitch
        // before pairing columns. A relocated fine site starts fresh.
        if old[at..at + 20] != new[at..at + 20] {
            return Vec::new();
        }
        let Ok(n) = usize::try_from(word(new, at) * word(new, at + 4)) else { return Vec::new() };
        for offset in [at + 20, at + 24] {
            let top = scalar(old, offset);
            if top > scalar(new, offset) {
                result.push(Change::Ceiling(offset, top));
            }
        }
        at += 48;
        for _ in 0..n {
            let a = word(old, at + 36);
            let b = word(new, at + 36);
            if old[at..at + 4] != new[at..at + 4] || (a == 0) != (b == 0) {
                return Vec::new();
            }
            if b != 0 {
                // Keep disappearing clouds in the ray's vertical search
                // range until the final frame. 1 is empty, 2 is unbounded.
                if a != b && a != 1 && b != 2 {
                    let union = if a == 2 || b == 1 {
                        a
                    } else {
                        (a & 65535).min(b & 65535) | ((a.max(b) >> 16) << 16)
                    };
                    if union != b {
                        result.push(Change::Support(at + 36, union));
                    }
                }
                for k in (at + 48..at + COLUMN_BYTES).step_by(4) {
                    if word(old, k) != word(new, k) {
                        result.push(Change::Outflow(k, scalar(old, k), scalar(new, k)));
                    }
                }
                if (old[at + 30..at + 34] != [0; 4] || new[at + 30..at + 34] != [0; 4])
                    && (old[at + 16..at + 24] != new[at + 16..at + 24]
                        || old[at + 30..at + 36] != new[at + 30..at + 36])
                {
                    result.push(Change::Cloud(at, layers(old, at), layers(new, at)));
                }
            }
            at += COLUMN_BYTES;
        }
    }
    if !result
        .iter()
        .any(|c| matches!(c, Change::Cloud(..) | Change::Outflow(..)))
    {
        result.clear();
    }
    result
}

fn atmosphere(field: &[u8]) -> &[u8] {
    let runoff = usize::try_from(word(field, 28) >> 8).unwrap_or(0) * 16;
    if runoff == 0 {
        field
    } else {
        &field[..runoff]
    }
}

impl World {
    /// Present consecutive weather fields over one update interval. Call
    /// after any weather upload and on every intervening frame. Phase is
    /// elapsed time since the target tick divided by its real duration.
    pub fn set_cloud_phase(&mut self, tick: u64, phase: f32) {
        let Some(field) = &self.weather else { return };
        let motion = &mut self.cloud_motion;
        if let Some((last, prior)) = &motion.target {
            if *last != tick {
                motion.previous_drift = motion.current_drift;
                motion.changes = if last.checked_add(1) == Some(tick) {
                    changes(prior, field).into()
                } else {
                    Arc::default()
                };
            } else if !Arc::ptr_eq(prior, field) && !motion.changes.is_empty() {
                // The runoff trailer can appear, move or disappear within a tick.
                // Any other replacement (including a new layout) is a cut.
                let (a, b) = (atmosphere(prior), atmosphere(field));
                if a[..29] != b[..29] || a[32..] != b[32..] {
                    motion.changes = Arc::default();
                }
            }
        }
        motion.current_drift = self.cloud_drift;
        motion.target = Some((tick, field.clone()));
        motion.phase = if phase.is_finite() {
            phase.clamp(0., 1.)
        } else {
            1.
        };
    }

    /// Discard the previous region on a cut, explicit edit or session change.
    pub fn reset_cloud_motion(&mut self) {
        self.cloud_motion = CloudMotion::default();
    }

    // Indirect light takes multiple passes to converge. Refresh it at
    // 32 positions per interval without resetting temporal AA each frame.
    pub(crate) fn cloud_bounce_step(&self) -> u32 {
        let motion = &self.cloud_motion;
        if motion.changes.is_empty() {
            return 0;
        }
        u32::try_from(genos_math::floor_i32(f64::from(motion.phase * 32.))).unwrap_or(0)
    }

    pub(crate) fn cloud_flow(&self) -> Option<[f32; 3]> {
        let motion = &self.cloud_motion;
        let old = motion
            .previous_drift
            .filter(|_| motion.phase < 1. && !motion.changes.is_empty());
        let (mut wind, interval) = self.cloud_drift.or(old)?;
        if let Some((prev, _)) = old {
            for i in 0..2 {
                wind[i] = prev[i] + (wind[i] - prev[i]) * motion.phase;
            }
        }
        let time = motion.target.as_ref().map_or(0., |(tick, _)| {
            if *tick == 0 {
                0.
            } else {
                let cycle = u8::try_from((tick - 1) % 240).unwrap_or(0);
                (f32::from(cycle) + motion.phase) * interval
            }
        });
        Some([wind[0], wind[1], time])
    }

    pub(crate) fn weather_for_frame(&self) -> Option<Arc<[u8]>> {
        let mut field = self.weather.clone()?;
        let m = &self.cloud_motion;
        let t = m.phase;
        if t >= 1.
            || m.changes.is_empty()
            || !m
                .target
                .as_ref()
                .is_some_and(|(_, to)| Arc::ptr_eq(to, &field))
        {
            return Some(field);
        }
        if crate::scene_delta_trace() {
            eprintln!("cloud_motion phase={t:.6} changes={}", m.changes.len());
        }
        let bytes = Arc::make_mut(&mut field);
        for change in m.changes.iter() {
            match *change {
                Change::Ceiling(at, top) => bytes[at..at + 4].copy_from_slice(&top.to_ne_bytes()),
                Change::Support(at, bounds) => {
                    bytes[at..at + 4].copy_from_slice(&bounds.to_ne_bytes());
                }
                Change::Outflow(at, from, to) => {
                    let value = from * (1. - t) + to * t;
                    bytes[at..at + 4].copy_from_slice(&value.to_ne_bytes());
                }
                Change::Cloud(at, from, to) => {
                    for i in 0..2 {
                        let (a, b) = (from[i], to[i]);
                        let total = (1. - t) * a.extinction + t * b.extinction;
                        let p = (1. - t) * a.particles;
                        let q = t * b.particles;
                        let f = if total > 0. { (p + q) / total } else { 0. };
                        let k = at + 16 + 4 * i;
                        bytes[k..k + 4].copy_from_slice(&total.to_ne_bytes());
                        let k = at + 30 + 2 * i;
                        bytes[k..k + 2]
                            .copy_from_slice(&crate::pack::rounded_u16(f * 65535.).to_le_bytes());
                        if i == 1 && p + q > 0. {
                            // Weight thickness by cloud mass so an empty
                            // neighbour cannot stretch a disappearing bank.
                            let dust = (p * a.dust + q * b.dust) / (p + q);
                            let left = p * (255. - a.dust);
                            let right = q * (255. - b.dust);
                            if left + right > 0. {
                                let scale = (left * a.scale + right * b.scale) / (left + right);
                                if scale <= 191. {
                                    let join = left * a.attachment + right * b.attachment;
                                    bytes[at + 20] = crate::pack::rounded_byte(join / (left + right));
                                }
                                super::store_shape(&mut bytes[at..], scale);
                            }
                            bytes[at + 35] = crate::pack::rounded_byte(dust);
                        }
                    }
                }
            }
        }
        Some(field)
    }
}

#[test]
fn transported_cloud_moves_across_a_fine_site_without_a_tick_jump() -> Result<(), String> {
    use genos_scene::{
        weather::{Column, WeatherGrid},
        Floor, Scene, Vec3,
    };
    let mut world = World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 4.,
        half_z: 4.,
        color: [0.5; 3],
    }));
    let dry = Column::new(0., 15., 4., [0.; 2]);
    let parent = WeatherGrid::new([0.; 2], [1, 1], 512., vec![dry])?;
    let cloud = |fraction: f64| {
        let mut cells = vec![dry; 4];
        cells[0].layers[4].liquid_g_kg = 0.02 * (1. - fraction);
        cells[1].layers[4].liquid_g_kg = 0.02 * fraction;
        WeatherGrid::new([0.; 2], [2, 2], 256., cells)
    };
    // A 6.4 m/s wind moves 64 m of a 256 m cell per ten weather seconds.
    for tick in 0_u16..=2 {
        world.set_nested_weather(&parent, [&cloud(f64::from(tick) * 0.25)?])?;
        for frame in 0_u16..=300 {
            let phase = f32::from(frame) / 300.;
            world.set_cloud_phase(u64::from(tick), phase);
            let field = world.weather_for_frame().unwrap();
            let site = usize::try_from(word(&field, 48)).map_err(|e| e.to_string())? * 16;
            let mass = [0, 1].map(|i| layers(&field, site + 48 + i * COLUMN_BYTES)[1].particles);
            let centre = 256. * mass[1] / (mass[0] + mass[1]);
            let expected = if tick == 0 {
                0.
            } else {
                64. * (f32::from(tick) - 1. + phase)
            };
            assert!(
                (centre - expected).abs() < 0.01,
                "tick={tick} phase={phase} centre={centre}"
            );
        }
    }
    // A smaller field on a scene cut must not reuse fine-column offsets.
    world.set_weather(Some(&parent))?;
    world.set_cloud_phase(2, 0.25);
    assert_eq!(world.weather_for_frame(), world.weather);
    Ok(())
}

#[test]
fn a_growing_tower_crosses_the_packed_height_intervals_smoothly() {
    let mut column = [0_u8; COLUMN_BYTES];
    let extinction = 0.234_567_f32;
    for frame in 0_u16..=300 {
        column[20..24].copy_from_slice(&extinction.to_ne_bytes());
        let rise = 10240. * f32::from(frame) / 300.;
        super::store_shape(&mut column, 191. + rise / 160.);
        let upper = layers(&column, 0)[1];
        assert!(((upper.scale - 191.) * 160. - rise).abs() <= 0.32);
        assert!((upper.extinction / extinction - 1.).abs() < 0.000_031);
    }
}

#[test]
fn upper_cloud_meets_a_forming_lower_deck_over_the_tick() -> Result<(), String> {
    use genos_scene::{
        Floor, Scene, Vec3,
        weather::{Column, WeatherGrid},
    };
    let mut world = World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 4.,
        half_z: 4.,
        color: [0.5; 3],
    }));
    let dry = Column::new(0., 15., 4., [0.; 2]);
    let mut columns = vec![dry; 9];
    columns[4].layers[4].liquid_g_kg = 0.05;
    columns[4].layers[3].dust_mg_kg = 1.;
    let field = |columns| WeatherGrid::new([0.; 2], [3, 3], 256., columns);
    let old = field(columns.clone())?;
    world.set_weather(Some(&old))?;
    world.set_cloud_phase(0, 1.);
    columns[4].layers[3].ice_g_kg = 0.5;
    let next = field(columns)?;
    world.set_weather(Some(&next))?;
    for frame in 0_u16..=60 {
        let t = f32::from(frame) / 60.;
        world.set_cloud_phase(1, t);
        let bytes = world.weather_for_frame().unwrap();
        let upper = layers(&bytes, 48 + 4 * COLUMN_BYTES)[1];
        assert!(upper.scale < 191.);
        assert!((upper.attachment - 255. * t).abs() < 0.51, "{frame}: {upper:?}");
    }
    Ok(())
}
