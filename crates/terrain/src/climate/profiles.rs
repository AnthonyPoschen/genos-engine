use genos_json::Value;

#[derive(Debug)]
pub struct ClimateProfile {
    pub name: String,
    pub reference_m: f32,
    pub months: [[f32; 9]; 12],
}

#[derive(Debug)]
pub(super) struct Table {
    pub profiles: Vec<ClimateProfile>,
    pub overrides: Vec<Value>,
    pub ids: [bool; 256],
}

fn number(value: Option<&Value>) -> Result<f32, String> {
    value
        .and_then(Value::as_f64)
        .map(genos_math::f32_from_f64)
        .filter(|n| n.is_finite())
        .ok_or_else(|| "invalid climate profile number".into())
}

fn name(value: &Value) -> Result<String, String> {
    value
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
        .ok_or_else(|| "missing climate profile or override name".into())
}

fn profile(entry: &Value) -> Result<ClimateProfile, String> {
    let rows = entry
        .get("months")
        .and_then(Value::as_array)
        .filter(|v| v.len() == 12)
        .ok_or("expected 12 climate months")?;
    let mut months = [[0.0; 9]; 12];
    for (row, month) in rows.iter().zip(&mut months) {
        let values = row
            .as_array()
            .filter(|v| v.len() == 9)
            .ok_or("expected 9 monthly normals")?;
        for (dst, src) in month.iter_mut().zip(values) {
            *dst = number(Some(src))?;
        }
        if [1, 2, 5, 7, 8].iter().any(|&i| month[i] < 0.0) {
            return Err("invalid monthly climate normal".into());
        }
    }
    Ok(ClimateProfile {
        name: name(entry)?,
        reference_m: number(entry.get("reference_m"))?,
        months,
    })
}

impl Table {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
        // Bound recursive JSON parsing before it sees untrusted nesting.
        let mut depth = 0_u32;
        let mut quoted = false;
        let mut escaped = false;
        for byte in bytes {
            if escaped {
                escaped = false;
                continue;
            }
            match byte {
                b'\\' if quoted => escaped = true,
                b'"' => quoted = !quoted,
                b'[' | b'{' if !quoted => depth += 1,
                b']' | b'}' if !quoted => depth = depth.saturating_sub(1),
                _ => {}
            }
            if depth > 16 {
                return Err("climate profile nesting too deep".into());
            }
        }
        let root = genos_json::parse(text)?;
        if root.get("revision").and_then(Value::as_i64) != Some(1) {
            return Err("incompatible climate profile revision".into());
        }
        let profiles = root
            .get("profiles")
            .and_then(Value::as_array)
            .filter(|v| v.len() == 13)
            .ok_or("expected 13 climate profiles")?
            .iter()
            .map(profile)
            .collect::<Result<_, _>>()?;
        let overrides = root
            .get("overrides")
            .and_then(Value::as_array)
            .filter(|v| v.len() <= 255)
            .ok_or("invalid climate overrides")?;
        let mut ids = [false; 256];
        ids[0] = true;
        for entry in overrides {
            let id = entry
                .get("id")
                .and_then(Value::as_u64)
                .and_then(|n| u8::try_from(n).ok())
                .map(usize::from)
                .ok_or("invalid climate override ID")?;
            if ids[id] {
                return Err("duplicate or reserved climate override ID".into());
            }
            ids[id] = true;
            name(entry)?;
            entry
                .get("priority")
                .and_then(Value::as_i64)
                .ok_or("invalid override priority")?;
            for key in ["x_m", "z_m", "temperature_c", "humidity_g_kg"] {
                number(entry.get(key))?;
            }
            if number(entry.get("radius_m"))? <= 0.0 {
                return Err("invalid climate override radius".into());
            }
        }
        Ok(Self {
            profiles,
            overrides: overrides.to_vec(),
            ids,
        })
    }
}
