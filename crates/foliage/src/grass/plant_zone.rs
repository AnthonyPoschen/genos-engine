//! Bake new sites at edit time so saves, rendering and server vision share roots.
use super::{meadow, mix, plants, zone, Grass, Stroke};
use genos_json::Value;
use genos_math::{f32_from_f64, floor_i32};
use std::collections::BTreeMap;

type Point = [f32; 2];

fn site_probability(point: Point, spacing: f32, seed: u32) -> f32 {
    // World coordinates keep adjacent expansions continuous. Distinct bands
    // form groves, thickets and irregular margins without repeating a tile.
    let band = |scale, channel| super::terrain::noise(point, spacing * scale, mix(seed ^ channel));
    (0.78 + 0.32 * band(11.3, 6) + 0.24 * band(4.7, 7) + 0.16 * band(1.8, 8)).clamp(0.06, 1.)
}

impl Grass {
    /// Fill a new plant zone or just the area gained by an existing zone.
    /// Plants retain sites hidden by density. Rock beds resample the entire
    /// zone because local slope controls how many rocks fill each patch.
    /// The live scene supplies the surface height and checks nearby geometry.
    ///
    /// # Errors
    /// Rejects invalid outlines, excessively large requests and mismatched layers.
    pub fn plant_zone(
        &self,
        value: &mut Value,
        previous: Option<usize>,
        radius: f32,
        spacing: f32,
        ground: impl FnMut(f32, f32, f32) -> Option<f32>,
    ) -> Result<usize, String> {
        let stroke = Stroke::from_json(value)?;
        let polygon = zone::parse(value)?;
        let name = value
            .get("template")
            .and_then(Value::as_str)
            .ok_or("Choose a plant template")?;
        if !self.is_plant_template(name)
            || value.get("plants").is_some()
            || !radius.is_finite()
            || radius < 0.
            || !spacing.is_finite()
            || spacing < 0.1
        {
            return Err("Invalid plant zone".into());
        }
        let formation = match (self.rock_formation(name), value.get("formation")) {
            (Some(_), Some(v)) => Some(super::RockFormation::from_json(v)?),
            (None, Some(_)) => return Err("Expected a rock template".into()),
            (defaults, None) => defaults,
        };
        let spacing = formation.map_or(spacing, super::RockFormation::pitch);
        let mut sites = Vec::new();
        if let Some(i) = previous {
            if self.template(i) != Some(name) {
                return Err("Plant template changed".into());
            }
            if formation.is_none() {
                sites.extend_from_slice(self.plants.get(&i).ok_or("Missing plant layer")?);
            }
        }
        let before = sites.len();
        let area = zone::Area {
            stroke,
            polygon: (!polygon.is_empty()).then_some(polygon.as_slice()),
            layers: &[],
            exclusions: None,
        };
        let cell = |p: Point| p.map(|v| floor_i32(f64::from(v) / f64::from(spacing)));
        let mut lo = stroke.center.map(|v| v - stroke.radius);
        let mut hi = stroke.center.map(|v| v + stroke.radius);
        if !polygon.is_empty() {
            lo = std::array::from_fn(|i| polygon.iter().map(|p| p[i]).fold(f32::MAX, f32::min));
            hi = std::array::from_fn(|i| polygon.iter().map(|p| p[i]).fold(f32::MIN, f32::max));
        }
        let [x0, z0] = cell(lo);
        let [x1, z1] = cell(hi);
        if i64::from(x1 - x0 + 1) * i64::from(z1 - z0 + 1) > 1_000_000 {
            return Err("Plant zone too large. Draw smaller patches.".into());
        }
        // A clipped site remains reserved so shrinking and reopening the same
        // bed restores the original plants, even after changing the seed.
        let mut occupied = BTreeMap::<_, Vec<Point>>::new();
        for (&i, rows) in &self.plants {
            if self.template(i) == Some(name) && (formation.is_none() || previous != Some(i)) {
                for &[x, _, z, ..] in rows.iter() {
                    occupied.entry(cell([x, z])).or_default().push([x, z]);
                }
            }
        }
        Survey {
            field: self,
            name,
            previous,
            area,
            spacing,
            radius,
            formation,
            occupied,
        }
        .fill(z0..=z1, x0..=x1, &mut sites, ground)?;
        let Value::Object(fields) = value else {
            return Err("Invalid plant zone".into());
        };
        if let Some(settings) = formation {
            fields.retain(|(k, _)| k != "formation");
            fields.push(("formation".into(), settings.json()));
        }
        fields.push(("plants".into(), plants::json(&sites)));
        Ok(sites.len() - before)
    }
}

struct Survey<'a> {
    field: &'a Grass,
    name: &'a str,
    previous: Option<usize>,
    area: zone::Area<'a>,
    spacing: f32,
    radius: f32,
    formation: Option<super::RockFormation>,
    occupied: BTreeMap<[i32; 2], Vec<Point>>,
}

impl Survey<'_> {
    fn fill(
        self,
        rows: std::ops::RangeInclusive<i32>,
        columns: std::ops::RangeInclusive<i32>,
        sites: &mut Vec<[f32; 6]>,
        mut ground: impl FnMut(f32, f32, f32) -> Option<f32>,
    ) -> Result<(), String> {
        let Self {
            field,
            name,
            previous,
            area,
            spacing,
            radius,
            formation,
            mut occupied,
        } = self;
        let stroke = area.stroke;
        for row in rows {
            for col in columns.clone() {
                let key = mix(stroke.seed
                    ^ mix(col.cast_unsigned())
                    ^ mix(row.cast_unsigned()).rotate_left(16));
                let roll = |n| meadow::random(mix(key ^ n));
                let jitter = if formation.is_some() { 0.52 } else { 0.8 };
                let offset = |i: i32, n| {
                    (f32_from_f64(f64::from(i))
                        + if formation.is_some() { 0.24 } else { 0.1 }
                        + jitter * roll(n))
                        * spacing
                };
                let (x, z) = (offset(col, 1), offset(row, 2));
                let p = [x, z];
                if !area.contains(x, z)
                    || (formation.is_none()
                        && (roll(9) >= site_probability(p, spacing, stroke.seed)
                            || previous.is_some_and(|id| field.contains_point(id, p))))
                    || field
                        .exclusions
                        .as_ref()
                        .is_some_and(|e| e.blocks(p, radius, true))
                {
                    continue;
                }
                if (col - 1..=col + 1).any(|i| {
                    (row - 1..=row + 1).any(|j| {
                        occupied.get(&[i, j]).is_some_and(|neighbors| {
                            neighbors
                                .iter()
                                .any(|q| (q[0] - x).hypot(q[1] - z) < spacing * 0.6)
                        })
                    })
                }) {
                    continue;
                }
                let Some(y) = ground(x, z, radius).filter(|y| y.is_finite()) else {
                    continue;
                };
                if let Some(settings) = formation {
                    if roll(9) >= settings.coverage(stroke, p, y, &mut ground) {
                        continue;
                    }
                    let palette = field.rock_palette(name);
                    for (index, [u, v, yaw, choice, size, exposed]) in
                        settings.pieces(p, key, stroke.seed).enumerate()
                    {
                        let surface = if index == 0 {
                            y
                        } else {
                            if !area.contains(u, v)
                                || field
                                    .exclusions
                                    .as_ref()
                                    .is_some_and(|e| e.blocks([u, v], radius, true))
                            {
                                continue;
                            }
                            let Some(height) = ground(u, v, radius).filter(|h| h.is_finite())
                            else {
                                continue;
                            };
                            height
                        };
                        let (_, scale) = palette.plant(choice, size).ok_or("Missing rock mesh")?;
                        let root = surface - (1. - exposed) * 1.9 * scale;
                        sites.push([u, root, v, yaw, choice, size]);
                    }
                } else {
                    sites.push([x, y, z, roll(3) * std::f32::consts::TAU, roll(4), roll(5)]);
                }
                occupied.entry([col, row]).or_default().push(p);
            }
        }
        Ok(())
    }
}
