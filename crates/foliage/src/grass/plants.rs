//! Surveyed plants share the template library but do not enter the ground index.
use super::{meadow, mix, terrain, Clump, Grass, Stroke};
use genos_json::{array, float, Value};
use genos_math::{f32_from_f64, Vec3};

fn site(row: &Value) -> Result<[f32; 6], String> {
    let fields = row
        .as_array()
        .filter(|a| a.len() == 6)
        .ok_or("expected plant [x,y,z,yaw,mesh roll,scale roll]")?;
    let mut result = [0.; 6];
    for (slot, value) in result.iter_mut().zip(fields) {
        *slot = value
            .as_f64()
            .map(f32_from_f64)
            .filter(|v| v.is_finite())
            .ok_or("expected finite plant coordinates and rolls")?;
    }
    if !result[4..].iter().all(|r| (0.0..=1.).contains(r)) {
        return Err("expected plant rolls in [0,1]".into());
    }
    Ok(result)
}

pub(super) fn json(rows: &[[f32; 6]]) -> Value {
    array(
        rows.iter()
            .map(|row| array(row.iter().map(|&v| float(v.into())).collect()))
            .collect(),
    )
}

impl Clump {
    // Built-in tuft variants use 0..32. Surveyed rocks have a mesh and
    // never participate in the tuft or wind simulation.
    const ROCK: u8 = u8::MAX;

    #[must_use]
    pub fn is_rock(&self) -> bool {
        self.variant == Self::ROCK
    }
}

impl Grass {
    pub(super) fn append_plants(&mut self, value: &Value, stroke: Stroke) -> Result<(), String> {
        if value.get("template").is_none() {
            return Err("plants require a template".into());
        }
        let sites = value
            .get("plants")
            .and_then(Value::as_array)
            .ok_or("expected plant positions")?
            .iter()
            .map(site)
            .collect::<Result<Vec<_>, _>>()?;
        let polygon = super::zone::parse(value)?;
        let id = self.strokes.len();
        let formation = value
            .get("formation")
            .map(super::RockFormation::from_json)
            .transpose()?;
        self.bind(id, value, stroke)?;
        if let Some(settings) = formation {
            self.formations.insert(id, settings);
        }
        self.strokes.push(stroke);
        if !polygon.is_empty() {
            self.polygons
                .insert(id, std::sync::Arc::new(super::zone::Polygon::new(polygon)));
        }
        self.plants.insert(id, sites.into());
        Ok(())
    }

    /// A selectable planting layer, independent of the underlying ground.
    #[must_use]
    pub fn is_plant_layer(&self, id: usize) -> bool {
        self.plants.contains_key(&id)
    }

    /// Resolve all authored sites, including those outside the camera window.
    /// Height multiplies the source mesh in its own units.
    #[must_use]
    pub fn planted_instances(&self) -> Vec<Clump> {
        self.resolve_plants(None)
    }

    /// Resolve the visible planting with one unsaved zone inserted or replaced.
    /// Only the draft is parsed. Terrain tiles and saved strokes are untouched.
    ///
    /// # Errors
    /// Returns an error for a missing original zone or invalid draft.
    pub fn preview_plants(
        &self,
        previous: Option<usize>,
        zone: &Value,
    ) -> Result<Vec<Clump>, String> {
        if previous.is_some_and(|id| !self.is_plant_layer(id)) {
            return Err("Plant layer no longer exists".into());
        }
        let mut draft = Self {
            library: self.library.clone(),
            ..Self::default()
        };
        draft.append_plants(zone, Stroke::from_json(zone)?)?;
        Ok(self.resolve_plants(Some((previous, &draft))))
    }

    fn resolve_plants(&self, preview: Option<(Option<usize>, &Self)>) -> Vec<Clump> {
        let mut output = Vec::new();
        for (&id, sites) in &self.plants {
            if let Some((Some(replaced), draft)) = preview {
                if replaced == id {
                    draft.resolve_layer(0, &draft.plants[&0], &mut output);
                    continue;
                }
            }
            self.resolve_layer(id, sites, &mut output);
        }
        if let Some((None, draft)) = preview {
            draft.resolve_layer(0, &draft.plants[&0], &mut output);
        }
        output
    }

    pub(super) fn resolve_layer(&self, id: usize, sites: &[[f32; 6]], output: &mut Vec<Clump>) {
        let stroke = self.strokes[id];
        // Rock density already incorporates the slope at the saved site.
        let coverage = if self.formations.contains_key(&id) {
            1.
        } else {
            f32_from_f64(f64::from(stroke.density.min(100)) / 100.)
        };
        for &[x, y, z, yaw, choice, size] in sites {
            let point = [x, z];
            if !self.contains_point(id, point) {
                continue;
            }
            let Some(index) = self.layer_index(id, point) else {
                continue;
            };
            let layer = &self.terrain_layers(id)[index];
            let (palette, density) = layer.planting(terrain::Stream::Trees);
            let key = mix(x.to_bits()) ^ z.to_bits() ^ stroke.seed;
            if meadow::random(key) >= coverage * density {
                continue;
            }
            if let Some((mesh, height)) = palette.plant(choice, size) {
                output.push(Clump {
                    root: Vec3::new(x, y, z),
                    height,
                    yaw,
                    mesh: Some(mesh.into()),
                    variant: if self.formations.contains_key(&id) { Clump::ROCK } else { 0 },
                });
            }
        }
    }
}

impl super::palette::Palette {
    pub(super) fn plant(&self, choice: f32, size: f32) -> Option<(&str, f32)> {
        let entries = || {
            self.entries()
                .filter(|(name, _, _)| !name.starts_with("grass:"))
        };
        let total: f64 = entries().map(|(_, weight, _)| f64::from(weight)).sum();
        let mut roll = f64::from(choice).min(1. - f64::EPSILON) * total;
        for (mesh, weight, [lo, hi]) in entries() {
            roll -= f64::from(weight);
            if roll < 0. {
                return Some((mesh, lo + (hi - lo) * size));
            }
        }
        None
    }
}

/// Resolve only authored plants for collision and sight, without scattering terrain.
///
/// # Errors
/// Reports invalid templates, outlines or planting sites.
pub fn planted_instances(history: &Value) -> Result<Vec<Clump>, String> {
    let mut field = Grass {
        library: terrain::Library::read(history)?,
        ..Grass::default()
    };
    for value in history
        .get("strokes")
        .and_then(Value::as_array)
        .ok_or("expected grass strokes")?
    {
        if value.get("plants").is_some() {
            field.append_plants(value, Stroke::from_json(value)?)?;
        }
    }
    Ok(field.planted_instances())
}
