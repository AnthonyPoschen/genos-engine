mod motion;
pub(super) use motion::CloudMotion;
use super::World;
use genos_math::f32_from_f64;
use genos_scene::weather::{RunoffPatch, WeatherGrid, LAYER_EDGES_M};
use std::sync::Arc;

const COLUMN_BYTES: usize = 64;

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_ne_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

// A tower uses shape codes 192..255. Split each 160 m interval
// into 256 steps using the low mantissa byte of upper extinction.
// This keeps at least 15 mantissa bits (relative error < 0.0031%)
// without widening every clear column or coarsening the dust fraction.
fn store_shape(column: &mut [u8], shape: f32) {
    if shape > 191. {
        let step = crate::pack::rounded_u16((shape - 191.) * 256.).saturating_sub(1);
        let [low, high] = step.to_le_bytes();
        column[34] = 192 + high;
        column[20] = low;
    } else {
        column[34] = crate::pack::rounded_byte(shape);
    }
}

impl World {
    fn replace_weather(&mut self, next: Option<Arc<[u8]>>) {
        use std::hash::{Hash, Hasher};
        // The packed weather grids affect reflected sunlight. Runoff and
        // paving affect the displayed surface only. Hash the grids once,
        // preserving the child count in the low byte of the trailer offset.
        let (bounce, presented) = next.as_deref().map_or((0, 0), |bytes| {
            let descriptor = word(bytes, 28);
            let offset = usize::try_from(descriptor >> 8).unwrap_or_default() * 16;
            let end = if offset == 0 { bytes.len() } else { offset };
            let mut key = std::collections::hash_map::DefaultHasher::new();
            bytes[..28].hash(&mut key);
            (descriptor & 255).hash(&mut key);
            bytes[32..end].hash(&mut key);
            let bounce = key.finish();
            bytes[end..].hash(&mut key);
            (bounce, key.finish())
        });
        self.weather_bounce_key = bounce;
        self.weather_light_key = presented;
        if next.is_none() {
            self.reset_cloud_motion();
        }
        self.weather = next;
    }

    /// Replace the regional extinction field at the current simulation tick.
    /// Pass `None` to restore the scene's analytical atmosphere.
    ///
    /// # Errors
    /// Rejects grids above 128 columns on either axis and values outside the
    /// renderer's finite range. A rejected update leaves the prior field intact.
    pub fn set_weather(&mut self, grid: Option<&WeatherGrid>) -> Result<(), String> {
        let grid = grid.filter(|_| crate::gate::guard(crate::gate::WEATHER_GRID));
        if let Some(grid) = grid {
            self.set_weather_with_runoff(grid, [], None)?;
        } else {
            self.replace_weather(None);
        }
        self.cloud_drift = None;
        Ok(())
    }

    /// Replace complete parent cells with disjoint, finer grids.
    ///
    /// # Errors
    /// Rejects partial cells, overlapping sites or more than 32,000 fine columns.
    pub fn set_nested_weather<'a>(
        &mut self,
        regional: &WeatherGrid,
        sites: impl IntoIterator<Item = &'a WeatherGrid>,
    ) -> Result<(), String> {
        self.set_weather_with_runoff(regional, sites, None)
    }

    /// Attach a metre-scale patch without changing the atmospheric grid.
    /// # Errors
    /// Rejects invalid nested grids or malformed catchments.
    pub fn set_weather_with_runoff<'a>(
        &mut self,
        regional: &WeatherGrid,
        sites: impl IntoIterator<Item = &'a WeatherGrid>,
        patch: Option<&RunoffPatch>,
    ) -> Result<(), String> {
        let mut paving = Vec::new();
        let (mut bytes, mut view_top) = encode(regional, &mut paving, 0)?;
        let (base, shape, step) = regional.layout();
        let cloudy = |grid: &WeatherGrid| grid.columns().iter().any(|c|
            c.anvil_mm > 0. || c.layers[3..].iter().any(|air| air.liquid_g_kg + air.ice_g_kg > 0.));
        let mut detail = cloudy(regional);
        let mut used = vec![false; regional.columns().len()];
        let mut count = 0_u32;
        let mut cells = 0;
        for site in sites {
            let (origin, size, spacing) = site.layout();
            detail |= cloudy(site);
            cells += site.columns().len();
            if cells > 32_000
                || count == 32
                || spacing >= step
                || (step / spacing).fract().abs() > 1e-8
            {
                return Err("Invalid weather patch scale or budget".into());
            }
            let mut bounds = [0..0, 0..0];
            for axis in 0..2 {
                let start = (origin[axis] - base[axis]) / step;
                let end = start
                    + f64::from(u32::try_from(size[axis]).map_err(|e| e.to_string())?) * spacing
                        / step;
                let index = |v: f64| -> Result<usize, String> {
                    let n = genos_math::floor_i32(v + 0.5);
                    if (f64::from(n) - v).abs() > 1e-8 {
                        return Err("Partial parent weather cell".into());
                    }
                    usize::try_from(n).map_err(|e| e.to_string())
                };
                bounds[axis] = index(start)?..index(end)?;
                if bounds[axis].end > shape[axis] || bounds[axis].is_empty() {
                    return Err("Weather patch outside region".into());
                }
            }
            // A view ray must see the fine site before any haze behind it.
            // Store the child header offset in the masked parent column.
            let child = u32::try_from(bytes.len() / 16).map_err(|e| e.to_string())?;
            let (mut site_bytes, site_top) = encode(site, &mut paving, bytes.len())?;
            extend_cloud_support(&bytes, &mut site_bytes, shape, size, &bounds);
            for z in bounds[1].clone() {
                for x in bounds[0].clone() {
                    let i = z * shape[0] + x;
                    if std::mem::replace(&mut used[i], true) {
                        return Err("Overlapping weather patches".into());
                    }
                    let at = 48 + i * COLUMN_BYTES;
                    bytes[at..at + COLUMN_BYTES].fill(0);
                    bytes[at..at + 4].copy_from_slice(&child.to_ne_bytes());
                }
            }
            view_top = view_top.max(site_top);
            bytes.extend(site_bytes);
            count += 1;
        }
        bytes[24..28].copy_from_slice(&view_top.to_ne_bytes());
        let patch = patch.filter(|_| crate::gate::guard(crate::gate::WEATHER_SURFACE));
        let trailer = bytes.len();
        if patch.is_some() || !paving.is_empty() {
            count |= u32::try_from(trailer / 16).map_err(|e| e.to_string())? << 8;
        }
        if let Some(patch) = patch {
            if patch.cells.len() != RunoffPatch::SIDE.pow(2) || !patch.origin.into_iter().all(f32::is_finite) {
                return Err("Invalid runoff patch".into());
            }
            let side = u16::try_from(RunoffPatch::SIDE).map_err(|e| e.to_string())?;
            for value in [patch.origin[0], patch.origin[1], f32::from(side), 0.] {
                bytes.extend(value.to_ne_bytes());
            }
            for sample in &patch.cells {
                let c = sample.unwrap_or_default();
                if !c.height_m.is_finite() || !c.water_mm.is_finite() || c.water_mm < 0. {
                    return Err("Invalid runoff sample".into());
                }
                for value in [c.height_m, c.water_mm, f32::from(c.sealed), f32::from(sample.is_some())] {
                    bytes.extend(value.to_ne_bytes());
                }
            }
        }
        if !paving.is_empty() {
            if patch.is_none() {
                bytes.extend([0; 16]);
            }
            // The fourth word of the runoff header locates the two paving
            // reservoirs even when the camera has no local runoff survey.
            let offset = u32::try_from(bytes.len() / 16).map_err(|e| e.to_string())?;
            bytes[trailer + 12..trailer + 16].copy_from_slice(&offset.to_ne_bytes());
            paving.resize((trailer.div_ceil(COLUMN_BYTES) * 4).next_multiple_of(16), 0);
            bytes.extend(paving);
        }
        bytes[28..32].copy_from_slice(&count.to_ne_bytes());
        self.replace_weather(crate::gate::guard(crate::gate::WEATHER_GRID).then(|| bytes.into()));
        self.cloud_drift = detail.then(|| {
            // A single upper-level wind keeps the detail continuous at fine site borders.
            let columns = regional.columns();
            let count = f64::from(u32::try_from(columns.len()).unwrap_or(u32::MAX));
            let wind = [0, 1].map(|axis| {
                let speed = columns.iter().map(|c| c.layers[4].wind_m_s[axis]).sum::<f64>() / count;
                f32_from_f64(speed)
            });
            (wind, f32_from_f64(regional.tick_seconds()))
        });
        Ok(())
    }
}

// A site edge can borrow upper clouds even where its own columns
// are clear. The parent envelope already covers a 3x3 neighbourhood.
fn extend_cloud_support(
    parent: &[u8],
    site: &mut [u8],
    shape: [usize; 2],
    size: [usize; 2],
    bounds: &[std::ops::Range<usize>; 2],
) {
    let ratio = size[0] / bounds[0].len();
    for z in 0..size[1] {
        for x in 0..size[0] {
            if 4 * x.min(size[0] - 1 - x).min(z).min(size[1] - 1 - z) >= ratio - 1 {
                continue;
            }
            let i = (bounds[1].start + z / ratio) * shape[0] + bounds[0].start + x / ratio;
            let coarse = word(parent, 48 + i * COLUMN_BYTES + 36);
            if coarse <= 1 {
                continue;
            }
            let at = 48 + (z * size[0] + x) * COLUMN_BYTES + 36;
            let fine = word(site, at);
            let union = if fine == 1 {
                coarse
            } else if fine == 2 || coarse == 2 {
                2
            } else {
                (fine & 65535).min(coarse & 65535) | (fine.max(coarse) & 0xffff_0000)
            };
            site[at..at + 4].copy_from_slice(&union.to_ne_bytes());
        }
    }
    let top = f32::from_bits(word(parent, 20)).max(f32::from_bits(word(site, 20)));
    site[20..24].copy_from_slice(&top.to_ne_bytes());
}

fn encode(grid: &WeatherGrid, paving: &mut Vec<u8>, base: usize) -> Result<(Vec<u8>, f32), String> {
    let (origin, size, spacing) = grid.layout();
    if size.iter().any(|&n| n > 128) {
        return Err(format!(
            "weather grid {size:?} exceeds 128 columns per axis"
        ));
    }
    let mut bytes = Vec::with_capacity(48 + grid.columns().len() * COLUMN_BYTES);
    for n in size {
        bytes.extend_from_slice(&u32::try_from(n).map_err(|e| e.to_string())?.to_ne_bytes());
    }
    if !f32_from_f64(spacing).is_normal() {
        return Err("invalid weather spacing for renderer".into());
    }
    let [bottom, a, b, c, d, top] = LAYER_EDGES_M;
    for value in [origin[0], origin[1], spacing, bottom, top, 0.0, a, b, c, d] {
        push(&mut bytes, value)?;
    }
    let mut highest_profile = f32::MIN;
    let mut shadow_top = f32::MIN;
    let shadows = crate::gate::guard(crate::gate::WEATHER_SHADOWS);
    let surfaces = crate::gate::guard(crate::gate::WEATHER_SURFACE);
    let mut support = vec![(f64::INFINITY, f64::NEG_INFINITY); grid.columns().len()];
    for (index, column) in grid.columns().iter().enumerate() {
        let outflow = &grid.cloud_outflow()[index];
        let mut column = *column;
        column.layers[4].liquid_g_kg *= 1. - outflow.diverted;
        let width = column.fog_half_width_m();
        // The low seven bits of the sealed flag carry the fog profile
        // even with weather_surface disabled. One unit is a quarter metre.
        let spread = u8::try_from(genos_math::floor_i32((width - 10.) * 4.))
            .map_err(|e| e.to_string())?;
        let scale = grid.upper_cloud_scale(index);
        let cloud_top = top + (scale - 1.).max(0.) * 2280.;
        let shelf = outflow.altitude_bounds();
        let profiles = [
            (bottom, a + 2.),
            (a - 2., b + width),
            (b - width, c + 20.),
            (c, d + 80.),
            (d - 80., cloud_top),
        ];
        push(&mut bytes, column.ground_m)?;
        highest_profile = highest_profile.max(f32_from_f64(column.ground_m + cloud_top));
        if let Some((_, hi)) = shelf {
            highest_profile = highest_profile.max(f32_from_f64(hi));
        }
        for layer in column.layers {
            let extinction = layer.visible_extinction_per_m();
            if extinction < 0.0 {
                return Err("negative visible extinction".into());
            }
            push(&mut bytes, extinction)?;
        }
        // The view integrates all extinction. Direct sunlight already has
        // a clear-air model, so only trace the additional cloud and dust.
        // Store each fraction at 16 bits beside the full-precision total.
        for (layer, (air, (bottom, top))) in column.layers.into_iter().zip(profiles).enumerate() {
            let total = air.visible_extinction_per_m();
            let fraction = if total > 0. {
                (1. - air.aerosol_per_m / total).clamp(0., 1.)
            } else {
                0.
            };
            let part = u16::try_from(genos_math::floor_i32(fraction * 65535. + 0.5))
                .map_err(|e| e.to_string())?;
            // particle_at reconstructs its profile from this exact u16.
            bytes.extend_from_slice(&part.to_le_bytes());
            // A detached ice band has no ground-relative particle profile.
            // Include the deck only when its packed fraction is nonzero.
            let base = column.ground_m + bottom;
            let ceiling = column.ground_m + top;
            let (lower, upper) = match (part, layer, shelf) {
                (0, 4, Some(bounds)) => bounds,
                (0, _, _) => continue,
                (_, 4, Some((lo, hi))) => (base.min(lo), ceiling.max(hi)),
                _ => (base, ceiling),
            };
            if shadows {
                shadow_top = shadow_top.max(f32_from_f64(upper));
            }
            // A conservative 3x3 union covers every four-centre stencil.
            let x = index % size[0];
            let z = index / size[0];
            for row in z.saturating_sub(1)..=(z + 1).min(size[1] - 1) {
                for col in x.saturating_sub(1)..=(x + 1).min(size[0] - 1) {
                    let (lo, hi) = &mut support[row * size[0] + col];
                    // The first layer extends down into terrain cuttings.
                    *lo = if layer == 0 {
                        -32768.
                    } else {
                        lo.min(lower)
                    };
                    *hi = hi.max(upper);
                }
            }
        }
        // The two spare bytes in the final fraction word carry the
        // upper cloud thickness and the fraction that stays as dust.
        let upper = column.layers[4];
        let particles = upper.visible_extinction_per_m() - upper.aerosol_per_m;
        let dust = if particles > 0. {
            upper.dust_per_m() / particles
        } else {
            0.
        };
        // Codes 0..191 compress a shallow bank around 1900 m.
        // Each higher code extends the top by 160 m from a fixed base.
        let shape = if cloud_top > top {
            191. + (cloud_top - top) / 160.
        } else {
            255. * scale - 64.
        };
        bytes.push(0);
        // Reuse the tower rise byte for attachment in shallow columns.
        if shape <= 191. && upper.liquid_g_kg + upper.ice_g_kg > 0. {
            bytes[48 + index * COLUMN_BYTES + 20] = grid.cloud_attachment(index);
        }
        store_shape(&mut bytes[48 + index * COLUMN_BYTES..], f32_from_f64(shape));
        bytes.push(
            u8::try_from(genos_math::floor_i32(dust.clamp(0., 1.) * 255. + 0.5))
                .map_err(|e| e.to_string())?,
        );
        // Mark live columns. A masked regional cell must not interpolate
        // its neighbours back into a fine grid's ray integral.
        bytes.extend_from_slice(&1_u32.to_ne_bytes());
        if !surfaces {
            bytes.extend_from_slice(&[0, 0, 0, 0, 0, 0, spread, 0]);
            for sigma in outflow.extinction {
                push(&mut bytes, sigma)?;
            }
            continue;
        }
        let m = column.material;
        let s = column.surface;
        let soil = s.soil_mm / m.soil_capacity_mm.max(0.01);
        let canopy = s.intercepted_mm / m.interception_mm.max(0.01);
        // Four bytes per 64-byte column, including gaps for nested grid
        // headers. Quantize depth after taking its square root to preserve
        // the first 0.2 mm of film. Dry fields need no additional upload.
        if s.paving_mm != [0.; 2] || s.paving_ice_mm != [0.; 2] {
            let at = 4 * ((base + 48) / COLUMN_BYTES + index);
            paving.resize(at + 4, 0);
            let depths = s.paving_mm.into_iter().chain(s.paving_ice_mm);
            for (slot, depth) in paving[at..].iter_mut().zip(depths) {
                let encoded = (depth / 10.).clamp(0., 1.).sqrt() * 255.;
                *slot = u8::try_from(genos_math::floor_i32(encoded + 0.5))
                    .map_err(|e| e.to_string())?;
            }
        }
        // Two unorm8 words. Water and ice cover at 10 mm, snow at 12 mm
        // water equivalent. Keep the physical stores unchanged.
        for channel in [
            soil,
            s.pond_mm / 10.,
            s.snow_mm / 12.,
            s.ice_mm / 10.,
            canopy,
            m.erodible,
            f64::from(spread | (u8::from(m.soil_capacity_mm == 0.) << 7)) / 255.,
            m.shelter,
        ] {
            bytes.push(
                u8::try_from(genos_math::floor_i32(channel.clamp(0., 1.) * 255. + 0.5))
                    .map_err(|e| e.to_string())?,
            );
        }
        for sigma in outflow.extinction {
            push(&mut bytes, sigma)?;
        }
    }
    for (i, (lo, hi)) in support.into_iter().enumerate() {
        if hi == f64::NEG_INFINITY {
            continue;
        } // 1 means live but empty, 0 is a masked parent.
        let bounds = if lo < -32768. || !(-32767.0..=32766.0).contains(&hi) {
            2 // Outside the packed altitude range, always sample.
        } else {
            let lower =
                u32::try_from(genos_math::floor_i32(lo) + 32768).map_err(|e| e.to_string())?;
            let upper =
                u32::try_from(32768 - genos_math::floor_i32(-hi)).map_err(|e| e.to_string())?;
            lower | (upper << 16)
        };
        let offset = 48 + i * COLUMN_BYTES + 36;
        bytes[offset..offset + 4].copy_from_slice(&bounds.to_ne_bytes());
    }
    bytes[20..24].copy_from_slice(&shadow_top.to_ne_bytes());
    // The full profile includes aerosols. Allow a metre for rounding at
    // cell crossings after converting ground heights to GPU precision.
    let view_top = highest_profile + 1.;
    bytes[24..28].copy_from_slice(&view_top.to_ne_bytes());
    Ok((bytes, view_top))
}

fn push(bytes: &mut Vec<u8>, value: f64) -> Result<(), String> {
    let v = f32_from_f64(value);
    if !v.is_finite() {
        return Err(format!("weather value {value} outside renderer range"));
    }
    bytes.extend_from_slice(&v.to_ne_bytes());
    Ok(())
}

#[test]
fn detached_ice_skips_clear_air_but_keeps_neighbouring_decks() -> Result<(), String> {
    use genos_scene::weather::Column;

    let dry = Column::new(200., 20., 5., [0.; 2]);
    let mut cells = vec![dry; 9];
    cells[4].anvil_mm = 0.002;
    for deck in [false, true] {
        if deck {
            cells[0].layers[4].liquid_g_kg = 0.02;
        }
        let grid = WeatherGrid::new([0.; 2], [3, 3], 256., cells.clone())?;
        let (bytes, top) = encode(&grid, &mut Vec::new(), 0)?;
        assert_eq!(top, 11601.);
        for (i, column) in bytes[48..].chunks_exact(COLUMN_BYTES).enumerate() {
            let bounds = u32::from_ne_bytes(column[36..40].try_into().unwrap());
            let base = if deck && i % 3 < 2 && i / 3 < 2 { 920 } else { 9400 };
            assert_eq!(bounds & 65535, 32768 + base, "column {i}");
            assert_eq!(bounds >> 16, 32768 + 11600);
        }
    }
    Ok(())
}
