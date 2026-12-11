//! A weapon's finish at runtime: one `wear` and one `dirt` value (0 to 1)
//! drive every material of a baked mesh at once, without a new bake.
//!
//! The mesh build with `--finish-layers` writes, beside the usual maps,
//! `<name>_albedo_clean.png` and `<name>_orm_clean.png` (no wear, no dirt)
//! and `<name>_finish.png` (R the wear at which each texel turns bare, G its
//! dirt cavity, B its material index, A coverage); the legend's `finish`
//! row of each material gives what wear and dirt turn it into. [`compose`]
//! gives the colour and ORM images a bake with every wearing material at
//! `wear` and every dirtying material at `dirt` gives (edge wear is not
//! antialiased). The record is `docs/systems/material-recipes.md`.

use genos_json::{array, bool as json_bool, float, object, Value};

/// What wear and dirt turn one material into (its recipe's values).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FinishMaterial {
    /// The recipe's default wear is over 0 (markings and lenses do not wear).
    pub wears: bool,
    /// The recipe's default dirt is over 0.
    pub dirties: bool,
    /// Linear bare colour.
    pub wear_color: [f64; 3],
    pub wear_roughness: f64,
    pub wear_metallic: f64,
    /// Linear dirt colour.
    pub dirt_color: [f64; 3],
}

impl FinishMaterial {
    /// A material that neither wears nor gets dirty.
    pub const CLEAN: FinishMaterial = FinishMaterial { wears: false, dirties: false, wear_color: [0.0; 3], wear_roughness: 0.0, wear_metallic: 0.0, dirt_color: [0.0; 3] };

    #[must_use]
    pub fn to_json(&self) -> Value {
        let color = |c: [f64; 3]| array(c.iter().map(|v| float(*v)).collect());
        object([
            ("wears", json_bool(self.wears)),
            ("dirties", json_bool(self.dirties)),
            ("wear_color", color(self.wear_color)),
            ("wear_roughness", float(self.wear_roughness)),
            ("wear_metallic", float(self.wear_metallic)),
            ("dirt_color", color(self.dirt_color)),
        ])
    }

    /// A legend row's `finish` object; a row without one stays clean.
    #[must_use]
    pub fn from_json(value: Option<&Value>) -> FinishMaterial {
        let Some(v) = value else { return FinishMaterial::CLEAN };
        let color = |key: &str| -> [f64; 3] {
            let list: Vec<f64> = v.get(key).and_then(Value::as_array).map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_f64).collect());
            [list.first().copied().unwrap_or(0.0), list.get(1).copied().unwrap_or(0.0), list.get(2).copied().unwrap_or(0.0)]
        };
        FinishMaterial {
            wears: v.get("wears").and_then(Value::as_bool).unwrap_or(false),
            dirties: v.get("dirties").and_then(Value::as_bool).unwrap_or(false),
            wear_color: color("wear_color"),
            wear_roughness: v.get("wear_roughness").and_then(Value::as_f64).unwrap_or(0.5),
            wear_metallic: v.get("wear_metallic").and_then(Value::as_f64).unwrap_or(0.0),
            dirt_color: color("dirt_color"),
        }
    }
}

/// The materials of a legend (`<name>_materials.json`), by index.
///
/// # Errors
/// The text is not a legend.
pub fn legend_materials(text: &str) -> Result<Vec<FinishMaterial>, String> {
    let legend = genos_json::parse(text).map_err(|e| format!("the material legend does not parse: {e}"))?;
    let rows = legend.get("materials").and_then(Value::as_array).ok_or("the material legend has no materials")?;
    let mut out = vec![FinishMaterial::CLEAN; rows.len()];
    for row in rows {
        let index = row.get("index").and_then(Value::as_u64).and_then(|i| usize::try_from(i).ok()).ok_or("a legend row has no index")?;
        if let Some(slot) = out.get_mut(index) {
            *slot = FinishMaterial::from_json(row.get("finish"));
        }
    }
    Ok(out)
}

/// Dirt at or over this share clears metallic (as the bake).
const DIRT_CLEARS_METAL: f64 = 0.5;
/// The dust film's colour (linear): a light grey-brown, lighter than grime.
const DUST: [f64; 3] = [0.16, 0.13, 0.095];
/// The dust film's share at dirt 1, over every surface that gets dirty;
/// it grows with the square of dirt, so a little dirt is grime in the
/// recesses only. The bake has no dust film: it is the runtime finish's.
const DUST_AT_ONE: f64 = 0.4;

/// The colour (sRGB RGBA) and ORM (RGBA) images of a finish: the clean
/// images with every texel whose wear threshold is at or under `wear` bare,
/// dirt `dirt` times its cavity mixed in as the bake does, and over that a
/// light dust film (`0.4 × dirt²`, more in the recesses) the bake does not have. The images
/// are `size` RGBA texels each; alpha is kept.
///
/// # Errors
/// The images are not the same size.
pub fn compose(albedo: &[u8], orm: &[u8], finish: &[u8], materials: &[FinishMaterial], wear: f64, dirt: f64) -> Result<(Vec<u8>, Vec<u8>), String> {
    if albedo.len() != orm.len() || albedo.len() != finish.len() || !albedo.len().is_multiple_of(4) {
        return Err(format!("the clean colour ({} bytes), clean ORM ({} bytes) and finish ({} bytes) images are not one RGBA size", albedo.len(), orm.len(), finish.len()));
    }
    let (wear, dirt) = (wear.clamp(0.0, 1.0), dirt.clamp(0.0, 1.0));
    let decode: Vec<f64> = (0..=255_u8).map(|b| to_linear(f64::from(b) / 255.0)).collect();
    let mut out_albedo = albedo.to_vec();
    let mut out_orm = orm.to_vec();
    // The bare share of a threshold byte: wear k/254 bares bytes 1..=k.
    let bare_at = |t: u8| t != u8::MAX && t > 0 && f64::from(t) <= wear * 254.0 + 1.0e-6;
    for ((a, o), f) in out_albedo.as_chunks_mut::<4>().0.iter_mut().zip(out_orm.as_chunks_mut::<4>().0.iter_mut()).zip(finish.as_chunks::<4>().0) {
        if f[3] == 0 {
            continue;
        }
        let m = materials.get(usize::from(f[2])).copied().unwrap_or(FinishMaterial::CLEAN);
        let worn = m.wears && wear > 0.0 && bare_at(f[0]);
        let dirty = m.dirties && dirt > 0.0;
        if !worn && !dirty {
            continue;
        }
        let mut color = [decode[usize::from(a[0])], decode[usize::from(a[1])], decode[usize::from(a[2])]];
        let mut roughness = f64::from(o[1]) / 255.0;
        let mut metallic = f64::from(o[2]) / 255.0;
        if worn {
            color = m.wear_color;
            roughness = m.wear_roughness;
            metallic = m.wear_metallic;
        }
        if dirty {
            let d = smoothstep((f64::from(f[1]) / 255.0 * dirt * 1.6).clamp(0.0, 1.0));
            for (c, target) in color.iter_mut().zip(m.dirt_color) {
                *c += (target - *c) * d * 0.85;
            }
            roughness += (1.0 - roughness) * d * 0.6;
            if d >= DIRT_CLEARS_METAL {
                metallic = 0.0;
            }
            // The dust film: more in the recesses, some on every face.
            let film = DUST_AT_ONE * dirt * dirt * (0.6 + 0.4 * f64::from(f[1]) / 255.0);
            for (c, target) in color.iter_mut().zip(DUST) {
                *c += (target - *c) * film;
            }
            roughness += (1.0 - roughness) * film;
            if film >= 0.25 {
                metallic = 0.0;
            }
        }
        for (k, c) in color.iter().enumerate() {
            a[k] = byte(to_srgb(*c) * 255.0);
        }
        o[1] = byte(roughness.clamp(0.0, 1.0) * 255.0);
        o[2] = byte(metallic.clamp(0.0, 1.0) * 255.0);
    }
    Ok((out_albedo, out_orm))
}

fn smoothstep(x: f64) -> f64 {
    let t = x.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn to_linear(c: f64) -> f64 {
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn to_srgb(c: f64) -> f64 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// The nearest byte to `v` (0 to 255), without a float-to-integer cast.
fn byte(v: f64) -> u8 {
    let x = v.round().clamp(0.0, 255.0);
    let (mut lo, mut hi) = (0_u8, 255_u8);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if f64::from(mid) < x {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}
