use super::{Climate, Column, WeatherGrid, LAYER_EDGES_M};

const PAVING_ICE: &[u8; 8] = b"GWTHR005";
const ANVIL: &[u8; 8] = b"GWTHR004";
const LEGACY: &[u8; 8] = b"GWTHR001";
const SURFACE: &[u8; 8] = b"GWTHR002";
const PAVING: &[u8; 8] = b"GWTHR003";
const SURFACE_BYTES: usize = (10 + LAYER_EDGES_M.len() - 1) * 8;
const COLUMN_BYTES: usize = (9 + 9 * (LAYER_EDGES_M.len() - 1)) * 8;

fn has_surface(c: &Column) -> bool {
    let s = c.surface;
    c.material != super::SurfaceMaterial::default()
        || s.ice_mm > 0.
        || s.intercepted_mm > 0.
        || s.loose_dust_mg_m2 > 0.
        || c.layers.iter().any(|a| a.dust_mg_kg > 0.)
}

fn fields(c: &mut Column, n: &mut Climate, surface: bool, mut apply: impl FnMut(&mut f64)) {
    let s = &mut c.surface;
    for field in [
        &mut c.ground_m,
        &mut s.temperature_c,
        &mut s.soil_mm,
        &mut s.pond_mm,
        &mut s.snow_mm,
        &mut n.temperature_c,
        &mut n.humidity_g_kg,
    ] {
        apply(field);
    }
    n.wind_m_s.iter_mut().for_each(&mut apply);
    for a in &mut c.layers {
        for field in [
            &mut a.temperature_c,
            &mut a.humidity_g_kg,
            &mut a.pressure_pa,
            &mut a.liquid_g_kg,
            &mut a.ice_g_kg,
            &mut a.aerosol_per_m,
            &mut a.mass_kg_m2,
        ] {
            apply(field);
        }
        a.wind_m_s.iter_mut().for_each(&mut apply);
    }
    if surface {
        let m = &mut c.material;
        for value in [
            &mut s.ice_mm,
            &mut s.intercepted_mm,
            &mut s.loose_dust_mg_m2,
            &mut m.soil_capacity_mm,
            &mut m.infiltration_mm_h,
            &mut m.shelter,
            &mut m.interception_mm,
            &mut m.erodible,
            &mut m.wind_threshold_m_s,
            &mut m.heat_capacity_j_m2_k,
        ] {
            apply(value);
        }
        for layer in &mut c.layers {
            apply(&mut layer.dust_mg_kg);
        }
    }
}

fn read(bytes: &mut &[u8]) -> Result<[u8; 8], &'static str> {
    let (word, rest) = bytes
        .split_first_chunk::<8>()
        .ok_or("truncated weather snapshot")?;
    *bytes = rest;
    Ok(*word)
}

impl WeatherGrid {
    #[must_use]
    pub fn snapshot(&self) -> Vec<u8> {
        let ice = self.columns.iter().any(|c| c.surface.paving_ice_mm != [0.; 2]);
        let anvil = ice || self.columns.iter().any(|c| c.anvil_mm > 0.);
        let paving = anvil || self.columns.iter().any(|c| c.surface.paving_mm != [0.; 2]);
        let surface = paving || self.columns.iter().any(has_surface);
        let mut bytes = if ice {
            PAVING_ICE
        } else if anvil {
            ANVIL
        } else if paving {
            PAVING
        } else if surface {
            SURFACE
        } else {
            LEGACY
        }
        .to_vec();
        bytes.extend(self.tick.to_le_bytes());
        for size in self.size {
            bytes.extend(u64::try_from(size).unwrap_or(u64::MAX).to_le_bytes());
        }
        for value in [self.origin_xz[0], self.origin_xz[1], self.spacing_m] {
            bytes.extend(value.to_le_bytes());
        }
        for (mut column, mut normal) in self
            .columns
            .iter()
            .copied()
            .zip(self.normals.iter().copied())
        {
            fields(&mut column, &mut normal, surface, |v| {
                bytes.extend(v.to_le_bytes());
            });
            if anvil {
                bytes.extend(column.anvil_mm.to_le_bytes());
            }
            if ice {
                for depth in column.surface.paving_ice_mm {
                    bytes.extend(depth.to_le_bytes());
                }
            }
            if paving {
                for depth in column.surface.paving_mm {
                    bytes.extend(depth.to_le_bytes());
                }
            }
        }
        bytes
    }

    #[must_use]
    pub fn state_digest(&self) -> [u8; 32] {
        genos_load::sha256(&self.snapshot())
    }

    /// # Errors
    /// Rejects incompatible schemas, invalid dimensions, length mismatches and invalid values.
    pub fn restore(mut bytes: &[u8]) -> Result<Self, &'static str> {
        let version = read(&mut bytes)?;
        let ice = &version == PAVING_ICE;
        let anvil = ice || &version == ANVIL;
        let paving = anvil || &version == PAVING;
        let surface = match &version {
            PAVING_ICE | ANVIL | PAVING | SURFACE => true,
            LEGACY => false,
            _ => return Err("unsupported weather snapshot version"),
        };
        let stride = COLUMN_BYTES
            + usize::from(ice) * 16
            + usize::from(anvil) * 8
            + usize::from(paving) * 16
            + if surface { SURFACE_BYTES } else { 0 };
        let tick = u64::from_le_bytes(read(&mut bytes)?);
        let mut size = [0; 2];
        for n in &mut size {
            *n = usize::try_from(u64::from_le_bytes(read(&mut bytes)?))
                .map_err(|_| "weather dimension overflow")?;
        }
        let origin = [
            f64::from_le_bytes(read(&mut bytes)?),
            f64::from_le_bytes(read(&mut bytes)?),
        ];
        let spacing = f64::from_le_bytes(read(&mut bytes)?);
        let count = size[0]
            .checked_mul(size[1])
            .ok_or("weather area overflow")?;
        if count.checked_mul(stride) != Some(bytes.len()) {
            return Err("weather snapshot length mismatch");
        }
        let mut columns = vec![Column::new(0., 0., 0., [0.; 2]); count];
        let mut normals = vec![Climate::default(); count];
        for (c, n) in columns.iter_mut().zip(&mut normals) {
            fields(c, n, surface, |v| {
                *v = read(&mut bytes).map_or(f64::NAN, f64::from_le_bytes);
            });
            if anvil {
                c.anvil_mm = f64::from_le_bytes(read(&mut bytes)?);
            }
            if ice {
                for depth in &mut c.surface.paving_ice_mm {
                    *depth = f64::from_le_bytes(read(&mut bytes)?);
                }
            }
            if paving {
                for depth in &mut c.surface.paving_mm {
                    *depth = f64::from_le_bytes(read(&mut bytes)?);
                }
            }
            if !n.temperature_c.is_finite()
                || !n.humidity_g_kg.is_finite()
                || n.humidity_g_kg < 0.
                || !n.wind_m_s.into_iter().all(f64::is_finite)
            {
                return Err("invalid weather snapshot climate");
            }
        }
        let mut grid = Self::new(origin, size, spacing, columns)?;
        grid.normals = normals.into();
        grid.tick = tick;
        Ok(grid)
    }
}
