use super::{Point, Plant, Grass, Draft, Value, array, object, int, float, mix_json};

#[derive(Clone, PartialEq)]
pub(super) struct Row {
    pub terrain: String,
    pub weight: u32,
    pub clump: Point,
    pub ground: String,
    pub plants: Vec<Plant>,
    pub coverage: f64,
    pub split: bool,
}

#[derive(Clone, PartialEq)]
pub(super) struct Link {
    pub name: String,
    pub scale: f32,
    pub rows: Vec<Row>,
    original: Vec<Row>,
    pub editor: Option<usize>,
}

impl Link {
    pub fn from_zone(grass: &Grass, draft: &Draft) -> Result<Self, String> {
        if draft.plants.is_empty() {
            return Err("Add a plant first".into());
        }
        let name = (1..=usize::MAX)
            .map(|i| format!("Group {i}"))
            .find(|n| !grass.template_names().any(|existing| existing == n))
            .ok_or("No unused flora name")?;
        let mut link = Self::load(grass, &name, 1.)?;
        link.add_soil(grass)?;
        let first = &mut link.rows[0];
        first.ground = if draft.litter { "litter" } else { "grass" }.into();
        first.weight = 4;
        first.coverage = 1.;
        first.plants.clone_from(&draft.plants);
        Ok(link)
    }

    pub fn add_soil(&mut self, grass: &Grass) -> Result<(), String> {
        let terrain = (1..=usize::MAX)
            .map(|i| format!("Terrain {i}"))
            .find(|n| {
                grass.terrain_definition(n).is_none() && self.rows.iter().all(|r| r.terrain != *n)
            })
            .ok_or("No unused flora name")?;
        self.rows.push(Row {
            terrain,
            weight: 1,
            clump: [3., 8.],
            ground: "dirt".into(),
            coverage: 0.,
            split: false,
            plants: vec![],
        });
        Ok(())
    }

    pub fn load(grass: &Grass, name: &str, scale: f32) -> Result<Self, String> {
        let rows: Vec<_> = grass
            .template_rows(name)
            .map(|(terrain, weight, clump)| Row::read(grass, terrain, weight, clump))
            .collect::<Result<_, String>>()?;
        Ok(Self {
            name: name.into(),
            editor: None,
            scale,
            original: rows.clone(),
            rows,
        })
    }

    pub fn editing(&self) -> Option<&Row> {
        self.rows.get(self.editor?)
    }
    pub fn editing_mut(&mut self) -> Option<&mut Row> {
        self.rows.get_mut(self.editor?)
    }
    pub fn flora_changed(&self) -> bool {
        self.rows
            .iter()
            .zip(&self.original)
            .any(|(r, o)| r.flora_changed(o))
    }

    pub fn changed(&self) -> bool {
        self.rows != self.original
    }

    pub fn update_template(&self, grass: &Grass, history: &mut Value) -> Result<(), String> {
        if !self.changed() {
            return Ok(());
        }
        if Self::load(grass, &self.name, self.scale)?.rows != self.original {
            return Err("Template changed. Select the zone again.".into());
        }
        if self.original.is_empty() {
            library(history, "templates")?.push((self.name.clone(), array(vec![])));
        }
        let Value::Array(rows) = entry(entry(history, "templates")?, &self.name)? else {
            return Err("Missing template rows".into());
        };
        for (i, row) in self.rows.iter().enumerate() {
            if i == rows.len() {
                rows.push(object([
                    ("terrain", Value::String(row.terrain.clone())),
                    ("weight", int(row.weight.into())),
                    ("clump", array(row.clump.map(|m| float(m.into())).to_vec())),
                ]));
            } else {
                *entry(&mut rows[i], "weight")? = int(row.weight.into());
                *entry(&mut rows[i], "clump")? = array(row.clump.map(|m| float(m.into())).to_vec());
            }
        }
        for (i, row) in self.rows.iter().enumerate() {
            let prior = self.original.get(i);
            if prior.is_none() {
                if grass.terrain_definition(&row.terrain).is_some() {
                    return Err("Terrain name in use. Select the zone again.".into());
                }
                library(history, "terrains")?.push((row.terrain.clone(), Value::Object(vec![])));
            }
            if prior.is_none_or(|old| row.flora_changed(old)) {
                if row.coverage > 0. && row.plants.is_empty() {
                    return Err(format!("{} needs plants or zero coverage", row.terrain));
                }
                let Value::Object(def) = entry(entry(history, "terrains")?, &row.terrain)? else {
                    return Err("Invalid terrain".into());
                };
                def.retain(|(key, _)| !matches!(key.as_str(), "mix" | "coverage" | "ground"));
                def.push(("ground".into(), Value::String(row.ground.clone())));
                def.push(("coverage".into(), float(row.coverage)));
                def.push(("mix".into(), mix_json(&row.plants)));
            }
        }
        Ok(())
    }
}

impl Draft {
    pub fn plants(&self) -> &[Plant] {
        self.link
            .as_ref()
            .and_then(Link::editing)
            .map_or(&self.plants, |r| &r.plants)
    }
    pub fn plants_mut(&mut self) -> &mut Vec<Plant> {
        self.link
            .as_mut()
            .and_then(Link::editing_mut)
            .map_or(&mut self.plants, |r| &mut r.plants)
    }
}

impl Row {
    pub(super) fn read(
        grass: &Grass,
        terrain: &str,
        weight: u32,
        clump: Point,
    ) -> Result<Self, String> {
        let def = grass
            .terrain_definition(terrain)
            .ok_or_else(|| format!("Missing terrain {terrain}"))?;
        let ground = def
            .get("ground")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("Missing ground for {terrain}"))?
            .to_owned();
        let coverage = def.get("coverage").and_then(Value::as_f64).unwrap_or(1.);
        let entries = def.get("mix").and_then(Value::as_array).unwrap_or_default();
        let plants = genos_foliage::grass::parse_mix(def)?
            .into_iter()
            .zip(entries)
            .map(|((id, weight), entry)| {
                let mut scale = [1.; 2];
                if let Some(values) = entry.get("scale").and_then(Value::as_array) {
                    for (i, bound) in scale.iter_mut().enumerate() {
                        let value = values
                            .get(i)
                            .and_then(Value::as_f64)
                            .ok_or_else(|| format!("Invalid scale for {id}"))?;
                        *bound = genos_math::f32_from_f64(value);
                    }
                }
                Ok(Plant { id, weight, scale })
            })
            .collect::<Result<_, String>>()?;
        Ok(Self {
            terrain: terrain.into(),
            weight,
            clump,
            ground,
            coverage,
            split: def.get("grass_density").is_some(),
            plants,
        })
    }
    fn flora_changed(&self, original: &Self) -> bool {
        self.coverage != original.coverage
            || self.ground != original.ground
            || self.plants != original.plants
    }
}

fn entry<'a>(parent: &'a mut Value, name: &str) -> Result<&'a mut Value, String> {
    let Value::Object(fields) = parent else {
        return Err("Invalid flora library".into());
    };
    fields
        .iter_mut()
        .find(|(k, _)| k == name)
        .map(|(_, value)| value)
        .ok_or_else(|| format!("Missing {name}"))
}

fn library<'a>(history: &'a mut Value, key: &str) -> Result<&'a mut Vec<(String, Value)>, String> {
    if history.get(key).is_none() {
        let Value::Object(fields) = history else {
            return Err("Invalid grass history".into());
        };
        fields.push((key.into(), Value::Object(vec![])));
    }
    let Value::Object(fields) = entry(history, key)? else {
        return Err("Invalid flora library".into());
    };
    Ok(fields)
}
