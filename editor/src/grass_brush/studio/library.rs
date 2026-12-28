//! The lists are append-only while a draft is open. Indices keep references
//! stable across renames, including swapping two names via a temporary name.
use super::super::{default_mix, mix_json, template, Grass, Plant};
use genos_foliage::grass::{Edge, Material};
use genos_json::{array, float, int, object, string, Value};
use std::collections::BTreeMap;

#[derive(Clone, PartialEq, Default)]
pub(super) struct Library {
    pub materials: Vec<(String, Material)>,
    pub terrains: Vec<Terrain>,
    pub groups: Vec<Group>,
}

#[derive(Clone, PartialEq)]
pub(super) struct Terrain {
    pub name: String,
    pub ground: String,
    pub coverage: f64,
    pub plants: Vec<Plant>,
    detail: Option<Value>,
    pub edge: Edge,
    pub edges: BTreeMap<usize, Edge>,
}

#[derive(Clone, PartialEq)]
pub(super) struct Group {
    pub name: String,
    pub rows: Vec<Row>,
}

#[derive(Clone, PartialEq)]
pub(super) struct Row {
    pub terrain: usize,
    pub weight: u32,
    pub variance: f32,
    pub region: f32,
    pub clump: [f32; 2],
}

impl Row {
    pub fn new(terrain: usize) -> Self {
        Self {
            terrain,
            weight: 1,
            clump: [3., 8.],
            variance: 0.,
            region: 100.,
        }
    }
}

fn entries<'a>(history: &'a Value, key: &str) -> &'a [(String, Value)] {
    match history.get(key) {
        Some(Value::Object(fields)) => fields,
        _ => &[],
    }
}

fn checked_name<'a>(
    name: &str,
    mut others: impl Iterator<Item = &'a str>,
) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        return Err("Enter a name".into());
    }
    if others.any(|other| other.eq_ignore_ascii_case(name)) {
        return Err(format!("{name} is already in use"));
    }
    Ok(name.to_owned())
}

impl Library {
    pub fn load(grass: &Grass) -> Self {
        let history = grass.to_json();
        let definitions = entries(&history, "terrains");
        let terrains: Vec<_> = definitions
            .iter()
            .map(|(name, def)| {
                let edge = def
                    .get("edge")
                    .map(|v| Edge::parse(v).expect("validated terrain edge"))
                    .unwrap_or_default();
                let edges = entries(def, "edges")
                    .iter()
                    .map(|(target, value)| {
                        let index = definitions
                            .iter()
                            .position(|(id, _)| id == target)
                            .expect("validated edge target");
                        (index, Edge::parse(value).expect("validated edge override"))
                    })
                    .collect();
                let row = template::Row::read(grass, name, 1, [1., 1.]);
                Terrain {
                    name: name.clone(),
                    ground: row.ground,
                    coverage: row.coverage,
                    plants: row.plants,
                    detail: def.get("detail").cloned(),
                    edge,
                    edges,
                }
            })
            .collect();
        let groups = entries(&history, "templates")
            .iter()
            .map(|(name, _)| {
                let rows = grass
                    .template_rows(name)
                    .zip(grass.template_regions(name))
                    .map(|((id, weight, clump), (variance, region))| Row {
                        variance,
                        region,
                        terrain: terrains
                            .iter()
                            .position(|t| t.name == id)
                            .expect("validated terrain"),
                        weight,
                        clump,
                    })
                    .collect();
                Group {
                    name: name.clone(),
                    rows,
                }
            })
            .collect();
        Self {
            terrains,
            groups,
            materials: grass
                .materials()
                .map(|(name, m)| (name.to_owned(), m))
                .collect(),
        }
    }

    pub fn material_name(&self, i: usize) -> &str {
        if i < super::FLOORS.len() {
            super::FLOORS[i]
        } else {
            &self.materials[i - super::FLOORS.len()].0
        }
    }
    pub fn create_material(&mut self, name: &str, terrain: usize) -> Result<(), String> {
        let name = checked_name(
            name,
            super::FLOORS
                .into_iter()
                .chain(self.materials.iter().map(|(n, _)| n.as_str())),
        )?;
        let source = &mut self.terrains[terrain].ground;
        let material = self.materials.iter().find(|(n, _)| n == source).map_or(
            Material {
                low: [96, 70, 50],
                high: [180, 145, 106],
                scale: 1.,
            },
            |(_, m)| *m,
        );
        source.clone_from(&name);
        self.materials.push((name, material));
        Ok(())
    }
    fn materials_json(&self) -> Value {
        Value::Object(
            self.materials
                .iter()
                .map(|(name, m)| (name.clone(), m.to_json()))
                .collect(),
        )
    }

    pub fn create_terrain(&mut self, name: &str) -> Result<usize, String> {
        let name = checked_name(name, self.terrains.iter().map(|t| t.name.as_str()))?;
        let id = self.terrains.len();
        self.terrains.push(Terrain {
            name,
            ground: "grass".into(),
            coverage: 1.,
            plants: default_mix(),
            detail: None,
            edge: Edge::default(),
            edges: BTreeMap::new(),
        });
        Ok(id)
    }

    pub fn create_group(&mut self, name: &str, terrain: usize) -> Result<usize, String> {
        if terrain >= self.terrains.len() {
            return Err("Choose a terrain first".into());
        }
        let name = checked_name(name, self.groups.iter().map(|g| g.name.as_str()))?;
        let id = self.groups.len();
        self.groups.push(Group {
            name,
            rows: vec![Row::new(terrain)],
        });
        Ok(id)
    }

    pub fn rename_terrain(&mut self, id: usize, name: &str) -> Result<(), String> {
        let others = self
            .terrains
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != id)
            .map(|(_, t)| t.name.as_str());
        let name = checked_name(name, others)?;
        self.terrains
            .get_mut(id)
            .ok_or("Choose a terrain first")?
            .name = name;
        Ok(())
    }

    pub fn rename_group(&mut self, id: usize, name: &str) -> Result<(), String> {
        let others = self
            .groups
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != id)
            .map(|(_, g)| g.name.as_str());
        let name = checked_name(name, others)?;
        self.groups.get_mut(id).ok_or("Choose a group first")?.name = name;
        Ok(())
    }

    fn terrain_json(&self) -> Value {
        Value::Object(
            self.terrains
                .iter()
                .map(|t| {
                    let mut fields = vec![
                        ("ground".into(), string(&t.ground)),
                        ("coverage".into(), float(t.coverage)),
                        ("mix".into(), mix_json(&t.plants)),
                    ];
                    if let Some(detail) = &t.detail {
                        fields.push(("detail".into(), detail.clone()));
                    }
                    if t.edge != Edge::default() {
                        fields.push(("edge".into(), t.edge.to_json()));
                    }
                    if !t.edges.is_empty() {
                        let overrides = t
                            .edges
                            .iter()
                            .map(|(&id, edge)| (self.terrains[id].name.clone(), edge.to_json()))
                            .collect();
                        fields.push(("edges".into(), Value::Object(overrides)));
                    }
                    (t.name.clone(), Value::Object(fields))
                })
                .collect(),
        )
    }

    fn group_json(&self, rows: &[Row]) -> Result<Value, String> {
        let mut items = Vec::new();
        for row in rows {
            let t = self
                .terrains
                .get(row.terrain)
                .ok_or("Unknown terrain in group")?;
            let mut fields = vec![
                ("terrain".into(), string(&t.name)),
                ("weight".into(), int(row.weight.into())),
                (
                    "clump".into(),
                    array(row.clump.map(|m| float(m.into())).to_vec()),
                ),
            ];
            if row.variance > 0. || row.region != 100. {
                fields.push(("variance".into(), float(row.variance.into())));
                fields.push(("region".into(), float(row.region.into())));
            }
            items.push(Value::Object(fields));
        }
        Ok(array(items))
    }

    pub fn history(&self, base: &Value) -> Result<Value, String> {
        let old = entries(base, "templates");
        let mut history = base.clone();
        let Value::Object(fields) = &mut history else {
            return Err("Invalid paint history".into());
        };
        let Some((_, Value::Array(strokes))) = fields.iter_mut().find(|(key, _)| key == "strokes")
        else {
            return Err("Missing paint history".into());
        };
        for stroke in strokes {
            let Value::Object(props) = stroke else {
                return Err("Invalid stroke".into());
            };
            if let Some((_, Value::String(name))) =
                props.iter_mut().find(|(key, _)| key == "template")
            {
                let id = old
                    .iter()
                    .position(|(key, _)| key == name)
                    .ok_or("Missing original group")?;
                name.clone_from(&self.groups.get(id).ok_or("Missing linked group")?.name);
            }
        }
        fields.retain(|(key, _)| !matches!(key.as_str(), "terrains" | "templates" | "materials"));
        if !self.materials.is_empty() {
            fields.push(("materials".into(), self.materials_json()));
        }
        fields.push(("terrains".into(), self.terrain_json()));
        let mut groups = Vec::new();
        for group in &self.groups {
            groups.push((group.name.clone(), self.group_json(&group.rows)?));
        }
        fields.push(("templates".into(), Value::Object(groups)));
        Ok(history)
    }

    pub fn preview(
        &self,
        group: Option<usize>,
        terrain: usize,
        seed: u32,
        density: u32,
        height: f32,
    ) -> Result<Value, String> {
        let (name, rows) = if let Some(id) = group {
            let group = self.groups.get(id).ok_or("Choose a group first")?;
            (group.name.as_str(), self.group_json(&group.rows)?)
        } else {
            ("Preview", self.group_json(&[Row::new(terrain)])?)
        };
        let corners = [[-16, -16], [16, -16], [16, 16], [-16, 16]];
        let stroke = object([
            ("template", string(name)),
            (
                "polygon",
                array(corners.map(|p| array(p.map(int).to_vec())).to_vec()),
            ),
            ("seed", int(seed.into())),
            ("density", int(density.into())),
            (
                "length",
                array(vec![float((height * 0.6).into()), float(height.into())]),
            ),
            ("width", float(0.025)),
        ]);
        Ok(object([
            ("materials", self.materials_json()),
            ("terrains", self.terrain_json()),
            ("templates", object([(name, rows)])),
            ("strokes", array(vec![stroke])),
        ]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use genos_foliage::grass::Ground;
    use genos_scene::Vec3;

    fn load(doc: &Value) -> Result<Grass, String> {
        Grass::terrain_from_json(doc, Vec3::ZERO, |_, _| Some(0.))
    }

    #[test]
    fn renamed_groups_keep_their_zones_and_share_terrain_edits() -> Result<(), String> {
        let original = load(&genos_json::parse(
            r#"{
          "terrains":{"Clay":{"ground":"dirt","coverage":0,
            "detail":{"density":2,"mix":[{"mesh":"stone","weight":1,"scale":[0.02,0.04]}]}
          }},
          "templates":{
            "Trail":[{"terrain":"Clay","weight":2,"clump":[2,4]}],
            "Cut":[{"terrain":"Clay","weight":1,"clump":[3,5]}]
          },
          "strokes":[
            {"template":"Trail","center":[1,2],"radius":8,"density":50,"length":[0.1,0.3],"seed":9,"width":0.03,"patch_scale":1.2},
            {"center":[3,4],"radius":1,"density":0,"length":[0.1,0.3],"seed":10,"width":0.03},
            {"template":"Cut","center":[5,6],"radius":4,"density":40,"length":[0.1,0.3],"seed":11,"width":0.03}
          ]
        }"#,
        )?)?;
        let base = original.to_json();
        let mut draft = Library::load(&original);
        assert!(draft.rename_group(0, "Cut").is_err());
        draft.rename_group(0, "Track")?;
        draft.rename_terrain(0, "Earth")?;
        draft.terrains[0].ground = "litter".into();
        let applied = load(&draft.history(&base)?)?;
        assert_eq!(applied.detail_meshes().collect::<Vec<_>>(), ["stone"]);
        assert!(applied.details().eq(original.details()));
        assert_eq!(applied.template(0), Some("Track"));
        assert_eq!(applied.template(2), Some("Cut"));
        assert_eq!(applied.strokes(), original.strokes());
        assert_eq!(
            applied.patch_scale(0).to_bits(),
            original.patch_scale(0).to_bits()
        );
        assert_eq!(applied.ground_at(0, [1., 2.]), Ground::Litter);
        assert_eq!(applied.ground_at(2, [5., 6.]), Ground::Litter);
        assert_eq!(
            applied.template_rows("Track").next(),
            Some(("Earth", 2, [2., 4.]))
        );
        Ok(())
    }

    #[test]
    fn renamed_terrain_keeps_incoming_edges_in_preview_and_save() -> Result<(), String> {
        use genos_foliage::grass::EdgePattern;

        let mut draft = Library::default();
        let shore = draft.create_terrain("Shore")?;
        let sand = draft.create_terrain("Sand")?;
        let group = draft.create_group("Beach", shore)?;
        draft.groups[group].rows.push(Row::new(sand));
        let coast = &mut draft.terrains[shore];
        coast.edge = Edge {
            blend: 0.5,
            pattern: EdgePattern::Dirty,
        };
        coast.edges.insert(
            sand,
            Edge {
                blend: 0.25,
                pattern: EdgePattern::Broken,
            },
        );
        let original = draft.preview(Some(group), shore, 1, 110, 0.25)?;
        let mut renamed = Library::load(&load(&original)?);
        renamed.rename_terrain(sand, "Dune")?;
        for history in [
            renamed.preview(Some(group), shore, 42, 110, 0.25)?,
            renamed.history(&original)?,
        ] {
            let restored = load(&history)?;
            let layer = &restored.terrain_layers(0)[0];
            assert_eq!(layer.edge(1), draft.terrains[shore].edges[&sand]);
            let reopened = Library::load(&restored);
            assert_eq!(reopened.terrains[sand].name, "Dune");
            assert_eq!(reopened.terrains[shore].edge, draft.terrains[shore].edge);
        }
        Ok(())
    }

    #[test]
    fn preview_does_not_stamp_the_map() -> Result<(), String> {
        let base = Grass::default().to_json();
        let mut draft = Library::default();
        assert!(draft.create_terrain("  ").is_err());
        let soil = draft.create_terrain("Soil")?;
        assert!(draft.create_terrain(" Soil ").is_err());
        draft.terrains[soil].coverage = 0.;
        draft.terrains[soil].ground = "dirt".into();
        let lawn = draft.create_terrain("Grass")?;
        let group = draft.create_group("Park", soil)?;
        draft.groups[group].rows.push(Row::new(lawn));
        let render = |group| load(&draft.preview(group, soil, 7, 110, 0.25)?);
        let isolated = render(None)?;
        assert!(isolated.contains_point(0, [15., -15.]));
        assert!(!isolated.contains_point(0, [17., 0.]));
        assert!(isolated.clumps().next().is_none());
        let mixed = render(Some(group))?;
        assert!(mixed.clumps().next().is_some());
        let saved = load(&draft.history(&base)?)?;
        assert!(saved.strokes().is_empty());
        assert!(Library::load(&saved) == draft);
        Ok(())
    }
}
