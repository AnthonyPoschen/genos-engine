use super::World;
use genos_math::f32_from_f64;
use genos_scene::weather::{WeatherGrid, LAYER_EDGES_M};
use std::sync::Arc;

impl World {
    /// Replace the regional extinction field at the current simulation tick.
    /// Pass `None` to restore the scene's analytical atmosphere.
    ///
    /// # Errors
    /// Rejects grids above 128 columns on either axis and values outside the
    /// renderer's finite range. A rejected update leaves the prior field intact.
    pub fn set_weather(&mut self, grid: Option<&WeatherGrid>) -> Result<(), String> {
        self.weather = grid.map(encode).transpose()?;
        Ok(())
    }
}

fn encode(grid: &WeatherGrid) -> Result<Arc<[u8]>, String> {
    let (origin, size, spacing) = grid.layout();
    if size.iter().any(|&n| n > 128) {
        return Err(format!(
            "weather grid {size:?} exceeds 128 columns per axis"
        ));
    }
    let mut bytes = Vec::with_capacity(48 + grid.columns().len() * 32);
    for n in size {
        bytes.extend_from_slice(&u32::try_from(n).map_err(|e| e.to_string())?.to_ne_bytes());
    }
    let mut push = |value: f64| -> Result<(), String> {
        let v = f32_from_f64(value);
        if !v.is_finite() {
            return Err(format!("weather value {value} outside renderer range"));
        }
        bytes.extend_from_slice(&v.to_ne_bytes());
        Ok(())
    };
    if !f32_from_f64(spacing).is_normal() {
        return Err("invalid weather spacing for renderer".into());
    }
    let [bottom, a, b, c, d, top] = LAYER_EDGES_M;
    for value in [origin[0], origin[1], spacing, bottom, top, 0.0, a, b, c, d] {
        push(value)?;
    }
    for column in grid.columns() {
        push(column.ground_m)?;
        for layer in column.layers {
            let extinction = layer.visible_extinction_per_m();
            if extinction < 0.0 {
                return Err("negative visible extinction".into());
            }
            push(extinction)?;
        }
        push(0.0)?;
        push(0.0)?;
    }
    Ok(bytes.into())
}
