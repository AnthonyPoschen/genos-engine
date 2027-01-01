//! Preserve the project's mesh weights, size ranges and classification lists.
//! The library parser has already validated each rule before opening Studio.
use genos_json::{array, float, int, Value};

#[derive(Clone, PartialEq)]
pub(super) struct Rule {
    pub name: String,
    original: Value,
    pub values: [f64; 5],
}
impl Rule {
    pub fn read((name, v): &(String, Value)) -> Self {
        let pair = |key: &str, i: usize| {
            v.get(key)
                .and_then(Value::as_array)
                .and_then(|a| a[i].as_f64())
                .unwrap_or_default()
        };
        Self {
            name: name.clone(),
            original: v.clone(),
            values: [
                100. * v.get("ratio").and_then(Value::as_f64).unwrap_or_default(),
                pair("count", 0),
                pair("count", 1),
                pair("radius", 0),
                pair("radius", 1),
            ],
        }
    }
    pub fn limits(&self, i: usize) -> (f64, f64, f64) {
        match i {
            0 => (0., 100., 1.),
            1 => (1., self.values[2], 1.),
            2 => (self.values[1], 64., 1.),
            3 => (0., self.values[4], 0.1),
            _ => (self.values[3], 8., 0.1),
        }
    }
    pub fn pieces(&self) -> impl Iterator<Item = (&str, u64)> {
        self.original
            .get("mix")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| {
                Some((
                    v.get("mesh")?.as_str()?.rsplit('/').next()?,
                    v.get("weight")?.as_u64()?,
                ))
            })
    }
    pub fn set_weight(&mut self, index: usize, weight: u32) {
        let Value::Object(fields) = &mut self.original else {
            return;
        };
        let Some((_, Value::Array(mix))) = fields.iter_mut().find(|(k, _)| k == "mix") else {
            return;
        };
        if let Some(Value::Object(entry)) = mix.get_mut(index) {
            if let Some((_, v)) = entry.iter_mut().find(|(k, _)| k == "weight") {
                *v = int(weight.into());
            }
        }
    }
    pub fn weight(&self, index: usize) -> u32 {
        self.pieces()
            .nth(index)
            .and_then(|(_, w)| u32::try_from(w).ok())
            .unwrap_or(1)
    }
    pub fn encode(&self) -> (String, Value) {
        let mut rule = self.original.clone();
        if let Value::Object(fields) = &mut rule {
            let [chance, a, b, x, y] = self.values;
            for (key, value) in fields {
                match key.as_str() {
                    "ratio" => *value = float(chance / 100.),
                    "count" => {
                        *value = array(vec![
                            int(i64::from(genos_math::floor_i32(a))),
                            int(i64::from(genos_math::floor_i32(b))),
                        ])
                    }
                    "radius" => *value = array(vec![float(x), float(y)]),
                    _ => {}
                }
            }
        }
        (self.name.clone(), rule)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Library;
    use genos_foliage::grass::Grass;
    use genos_math::Vec3;

    #[test]
    fn saved_defaults_match_the_preview_and_preserve_species() -> Result<(), String> {
        let doc = genos_json::parse(
            r#"{
            "litter":{"trees":{"sources":["fig"],"ratio":0.25,"radius":[0.3,3],
                "count":[1,7],"mix":[{"mesh":"leaf","weight":1,"scale":[0.03,0.05]}]}},
            "terrains":{"Figs":{"ground":"grass","mix":[{"mesh":"fig","weight":1}]}},
            "templates":{"Grove":[{"terrain":"Figs","weight":1,"clump":[1,2]}]},
            "plant_templates":["Grove"],"strokes":[]}"#,
        )?;
        let load =
            |doc: &genos_json::Value| Grass::terrain_from_json(doc, Vec3::ZERO, |_, _| Some(0.));
        let mut draft = Library::load(&load(&doc)?)?;
        draft.litter[0].values = [100., 8., 8., 0.1, 1.5];
        draft.litter[0].set_weight(0, 11);
        let preview = load(&draft.preview(Some(0), 0, 11, 100, 1.)?)?;
        let saved = Library::load(&load(&draft.history(&doc)?)?)?;
        let replay = load(&saved.preview(Some(0), 0, 11, 100, 1.)?)?;
        assert_eq!(saved.litter[0].weight(0), 11);
        assert_eq!(saved.litter[0].values, draft.litter[0].values);
        assert!(preview.details().count() >= 8);
        assert!(preview.details().eq(replay.details()));
        assert!(replay.details().all(|c| c.mesh.as_deref() == Some("leaf")));
        Ok(())
    }
}
