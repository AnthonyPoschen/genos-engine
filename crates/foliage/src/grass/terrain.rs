//! World-space terrain patches. Keep the sampler in sync with grass coverage in GLSL.
use super::{mix, palette::Palette, Grass};
use genos_json::{array, float, int, object, Value};
use genos_math::{f32_from_f64, floor_i32};
use std::collections::BTreeMap;

/// Endpoints in sRGB bytes and the grain size in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    pub low: [u8; 3],
    pub high: [u8; 3],
    pub scale: f32,
}

impl Material {
    /// # Errors
    /// Requires two RGB triplets and a scale between 5 cm and 100 m.
    pub fn parse(value: &Value) -> Result<Self, String> {
        let rgb = |key: &str| -> Result<[u8; 3], String> {
            let error = || format!("expected {key} to contain three sRGB bytes");
            let channels = value
                .get(key)
                .and_then(Value::as_array)
                .filter(|v| v.len() == 3)
                .ok_or_else(error)?;
            let mut bytes = [0; 3];
            for (out, channel) in bytes.iter_mut().zip(channels) {
                *out = channel
                    .as_u64()
                    .and_then(|v| u8::try_from(v).ok())
                    .ok_or_else(error)?;
            }
            Ok(bytes)
        };
        Ok(Self {
            low: rgb("low")?,
            high: rgb("high")?,
            scale: number(value, "scale", 0.05, 100., None)?,
        })
    }

    #[must_use]
    pub fn to_json(self) -> Value {
        let rgb = |bytes: [u8; 3]| array(bytes.map(|v| int(v.into())).to_vec());
        object([
            ("low", rgb(self.low)),
            ("high", rgb(self.high)),
            ("scale", float(self.scale.into())),
        ])
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ground {
    Grass,
    Litter,
    Dirt,
    Custom(Material),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgePattern {
    Smooth,
    Broken,
    Dirty,
    Patches,
}

/// Appearance on the source terrain's side of a transition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub blend: f32,
    pub pattern: EdgePattern,
}
impl Default for Edge {
    fn default() -> Self {
        Self {
            blend: 0.18,
            pattern: EdgePattern::Smooth,
        }
    }
}
impl Edge {
    /// # Errors
    /// Rejects out-of-range blends and unknown patterns.
    pub fn parse(value: &Value) -> Result<Self, String> {
        let blend = value
            .get("blend")
            .and_then(Value::as_f64)
            .filter(|b| (0.0..=1.0).contains(b))
            .ok_or("expected edge blend from 0 to 1")?;
        let pattern = match value.get("pattern").map(Value::as_str) {
            None | Some(Some("smooth")) => EdgePattern::Smooth,
            Some(Some("broken")) => EdgePattern::Broken,
            Some(Some("dirty")) => EdgePattern::Dirty,
            Some(Some("patches")) => EdgePattern::Patches,
            _ => return Err("expected smooth, broken, dirty or patches edge".into()),
        };
        Ok(Self {
            blend: f32_from_f64(blend),
            pattern,
        })
    }
    #[must_use]
    pub fn to_json(self) -> Value {
        let name = match self.pattern {
            EdgePattern::Smooth => "smooth",
            EdgePattern::Broken => "broken",
            EdgePattern::Dirty => "dirty",
            EdgePattern::Patches => "patches",
        };
        genos_json::object([
            ("blend", genos_json::float(self.blend.into())),
            ("pattern", genos_json::string(name)),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct TerrainLayer {
    pub ground: Ground,
    pub weight: f32,
    pub variance: f32,
    pub region: f32,
    pub clump: [f32; 2],
    pub seed: u32,
    pub coverage: f32,
    split: Option<Box<Planting>>,
    pub(super) palette: Palette,
    pub(super) detail: Option<Detail>,
    edges: [Edge; 16],
}

// Sum four uniform bytes for an approximately normal corner value.
// Normalise the interpolated variance so grid intersections do not stand out.
pub(super) fn noise(point: [f32; 2], size: f32, seed: u32) -> f32 {
    let grid = point.map(|x| x / size);
    let [x, z] = grid.map(|x| floor_i32(f64::from(x)).cast_unsigned());
    let [along, across] = grid.map(|x| {
        let t = x - x.floor();
        t * t * (3. - 2. * t)
    });
    let corner = |i: u32, j: u32| {
        let h = mix(i.wrapping_mul(0x9e37_79b9) ^ j.wrapping_mul(0x85eb_ca6b) ^ seed);
        let sum = h.to_le_bytes().into_iter().map(u16::from).sum::<u16>();
        (f32::from(sum) - 510.) / 147.8
    };
    let row = |j| corner(x, j) * (1. - along) + corner(x.wrapping_add(1), j) * along;
    let variance = |t: f32| t * t + (1. - t) * (1. - t);
    (row(z) * (1. - across) + row(z.wrapping_add(1)) * across)
        / (variance(along) * variance(across)).sqrt()
}

impl TerrainLayer {
    /// Rules are resolved in group row order once when loading the library.
    #[must_use]
    pub fn edge(&self, neighbor: usize) -> Edge {
        self.edges[neighbor]
    }

    /// Relative weight at a world position, before sampling individual clumps.
    #[must_use]
    pub fn local_weight(&self, point: [f32; 2]) -> f32 {
        if self.variance == 0. {
            return self.weight;
        }
        let bias = noise(point, self.region, self.seed ^ 0x713b_4a25) * 0.5;
        self.weight * (1. + self.variance * bias.clamp(-1., 1.)).max(0.001)
    }

    fn score(&self, point: [f32; 2]) -> f32 {
        let [small, large] = self.clump;
        let mut n = noise(point, large, self.seed);
        if small < large {
            n = (n + noise(point, small, self.seed ^ 0xa511_e9b3))
                * std::f32::consts::FRAC_1_SQRT_2;
        }
        // Approximate the normal CDF with a logistic curve, then draw an
        // exponential time per terrain. The lowest time wins in proportion to weight.
        (1. + (-n * (1.5976 + 0.07056 * n * n)).exp()).ln() / self.local_weight(point)
    }
}

#[derive(Clone, Debug)]
struct Row {
    name: String,
    weight: u32,
    layer: TerrainLayer,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Library {
    pub litter: BTreeMap<String, super::litter::LitterRule>,
    definitions: Vec<(String, Value)>,
    materials: BTreeMap<String, Material>,
    groups: BTreeMap<String, Vec<Row>>,
    formations: BTreeMap<String, super::RockFormation>,
    plant_groups: std::collections::BTreeSet<String>,
}

#[derive(Clone, Debug)]
pub(super) struct Stamp {
    pub name: String,
    pub scale: f32,
    pub layers: Vec<TerrainLayer>,
}

fn fields<'a>(doc: &'a Value, key: &str) -> Result<&'a [(String, Value)], String> {
    match doc.get(key) {
        None => Ok(&[]),
        Some(Value::Object(entries)) => Ok(entries),
        _ => Err(format!("expected {key} object")),
    }
}

pub(super) fn number(
    doc: &Value,
    key: &str,
    min: f32,
    max: f32,
    default: Option<f32>,
) -> Result<f32, String> {
    let Some(value) = doc.get(key) else {
        return default.ok_or_else(|| format!("missing {key}"));
    };
    value
        .as_f64()
        .map(f32_from_f64)
        .filter(|v| (min..=max).contains(v))
        .ok_or_else(|| format!("expected {key} in {min}..{max}"))
}

#[derive(Clone, Debug)]
pub(super) struct Detail {
    pub spread: f32,
    pub grass_scale: f32,
    pub density: f32,
    pub palette: Palette,
}

impl Detail {
    fn parse(value: &Value) -> Result<Self, String> {
        let density = number(value, "density", 0., 16., None)?;
        let mix = super::parse_mix(value)?;
        if mix.is_empty() {
            return Err("expected nonempty detail mix".into());
        }
        Ok(Self {
            grass_scale: number(value, "grass_scale", 0.01, 1., Some(1.))?,
            spread: number(value, "spread", 0., 20., Some(0.))?,
            density,
            palette: Palette::new(mix, super::palette::scales(value)?, 1.)?,
        })
    }
}

impl Library {
    pub fn read(doc: &Value) -> Result<Self, String> {
        let mut library = Self { litter: super::litter::read(fields(doc,"litter")?)?, ..Self::default() };
        for (name, value) in fields(doc, "materials")? {
            if name.trim().is_empty()
                || matches!(name.as_str(), "grass" | "litter" | "dirt")
                || library.materials.contains_key(name)
            {
                return Err(format!("empty, reserved or duplicate material '{name}'"));
            }
            let material = Material::parse(value).map_err(|e| format!("material {name}: {e}"))?;
            library.materials.insert(name.clone(), material);
        }
        let mut terrains = BTreeMap::new();
        let mut rules = BTreeMap::new();
        let mut rocks = BTreeMap::new();
        let definitions = fields(doc, "terrains")?;
        for (name, value) in definitions {
            let mut overrides = BTreeMap::new();
            let edge = value
                .get("edge")
                .map(Edge::parse)
                .transpose()?
                .unwrap_or_default();
            for (neighbor, rule) in fields(value, "edges")? {
                if neighbor == name || !definitions.iter().any(|(target, _)| target == neighbor) {
                    return Err(format!("terrain {name}: invalid edge target {neighbor}"));
                }
                if overrides.insert(neighbor, Edge::parse(rule)?).is_some() {
                    return Err(format!("terrain {name}: duplicate edge target {neighbor}"));
                }
            }
            rules.insert(name, (edge, overrides));
            if name.trim().is_empty() || terrains.contains_key(name) {
                return Err(format!("empty or duplicate terrain '{name}'"));
            }
            let ground = match value.get("ground").and_then(Value::as_str) {
                Some("dirt") => Ground::Dirt,
                Some("grass") => Ground::Grass,
                Some("litter") => Ground::Litter,
                Some(id) => Ground::Custom(
                    *library
                        .materials
                        .get(id)
                        .ok_or_else(|| format!("terrain {name}: unknown material '{id}'"))?,
                ),
                None => return Err(format!("terrain {name}: expected ground material")),
            };
            let coverage = number(value, "coverage", 0., 1., Some(1.))?;
            let palette =
                Palette::new(super::parse_mix(value)?, super::palette::scales(value)?, 1.)?;
            let split =
                if value.get("grass_density").is_some() || value.get("plant_density").is_some() {
                    let grass = palette.subset(true);
                    let plants = palette.subset(false);
                    let density = |key, group: &Palette| {
                        number(value, key, 0., 1., None).map(|d| {
                            if group.meshes().next().is_some() {
                                d
                            } else {
                                0.
                            }
                        })
                    };
                    Some(Box::new(Planting {
                        grass_density: density("grass_density", &grass)?,
                        plant_density: density("plant_density", &plants)?,
                        grass,
                        plants,
                    }))
                } else {
                    None
                };
            let detail = value
                .get("detail")
                .map(Detail::parse)
                .transpose()
                .map_err(|e| format!("terrain {name} detail: {e}"))?;
            if let Some(settings) = value.get("formation") {
                rocks.insert(name.as_str(), super::RockFormation::from_json(settings)?);
            }
            terrains.insert(name.clone(), (ground, coverage, palette, detail, split));
        }
        for (name, value) in fields(doc, "templates")? {
            if name.trim().is_empty() || library.groups.contains_key(name) {
                return Err(format!("empty or duplicate template '{name}'"));
            }
            let mut rows = Vec::new();
            for item in value
                .as_array()
                .filter(|a| (1..=16).contains(&a.len()))
                .ok_or_else(|| format!("template {name}: expected 1 to 16 terrains"))?
            {
                let terrain = item
                    .get("terrain")
                    .and_then(Value::as_str)
                    .ok_or("expected terrain name")?;
                let (ground, coverage, palette, detail, split) = terrains
                    .get(terrain)
                    .ok_or_else(|| format!("template {name}: unknown terrain {terrain}"))?;
                let weight = item
                    .get("weight")
                    .and_then(Value::as_u64)
                    .and_then(|v| u32::try_from(v).ok())
                    .filter(|&v| v > 0)
                    .ok_or("expected positive terrain weight")?;
                let clump =
                    super::zone::pair(item.get("clump").ok_or("expected terrain clump range")?)?;
                if !(clump[0] >= 1. && clump[0] <= clump[1] && clump[1] <= 10000.) {
                    return Err(format!(
                        "terrain {terrain}: expected ascending clump sizes in 1..10000 m"
                    ));
                }
                if rows.iter().any(|r: &Row| r.name == terrain) {
                    return Err(format!("template {name}: repeated terrain {terrain}"));
                }
                let seed = terrain.bytes().fold(0x811c_9dc5u32, |a, b| {
                    (a ^ u32::from(b)).wrapping_mul(0x0100_0193)
                });
                rows.push(Row {
                    name: terrain.into(),
                    weight,
                    layer: TerrainLayer {
                        ground: *ground,
                        coverage: *coverage,
                        split: split.clone(),
                        weight: f32_from_f64(weight.into()),
                        variance: number(item, "variance", 0., 1., Some(0.))?,
                        region: number(item, "region", 1., 100_000., Some(100.))?,
                        clump,
                        seed,
                        palette: palette.clone(),
                        detail: detail.clone(),
                        edges: [Edge::default(); 16],
                    },
                });
            }
            for i in 0..rows.len() {
                let (default, overrides) = &rules[&rows[i].name];
                let mut edges = [*default; 16];
                for (edge, target) in edges.iter_mut().zip(&rows) {
                    if let Some(e) = overrides.get(&target.name) {
                        *edge = *e;
                    }
                }
                rows[i].layer.edges = edges;
            }
            if let [row] = rows.as_slice() {
                if let Some(settings) = rocks.get(row.name.as_str()) {
                    library.formations.insert(name.clone(), *settings);
                }
            }
            library.groups.insert(name.clone(), rows);
        }
        // Older maps identify plant templates only by their surveyed zones.
        // Keep the classification even after the last zone is deleted.
        let marked = doc
            .get("plant_templates")
            .and_then(Value::as_array)
            .unwrap_or_default()
            .iter()
            .filter_map(Value::as_str);
        let surveyed = doc
            .get("strokes")
            .and_then(Value::as_array)
            .unwrap_or_default()
            .iter()
            .filter(|v| v.get("plants").is_some())
            .filter_map(|v| v.get("template").and_then(Value::as_str));
        library.plant_groups = marked
            .chain(surveyed)
            .chain(library.formations.keys().map(String::as_str))
            .filter(|name| library.groups.contains_key(*name))
            .map(str::to_owned)
            .collect();
        for key in ["materials", "terrains", "templates", "litter"] {
            if let Some(value) = doc.get(key) {
                library.definitions.push((key.into(), value.clone()));
            }
        }
        Ok(library)
    }

    pub fn write(&self, doc: &mut Value) {
        if let Value::Object(entries) = doc {
            entries.extend(self.definitions.iter().cloned());
            if !self.plant_groups.is_empty() {
                entries.push((
                    "plant_templates".into(),
                    array(
                        self.plant_groups
                            .iter()
                            .cloned()
                            .map(Value::String)
                            .collect(),
                    ),
                ));
            }
        }
    }
}

impl Grass {
    #[must_use]
    pub fn terrain_definition(&self, name: &str) -> Option<&Value> {
        self.library
            .definitions
            .iter()
            .find(|(key, _)| key == "terrains")?
            .1
            .get(name)
    }

    /// Custom ground materials by name, excluding the built-in surfaces.
    pub fn materials(&self) -> impl Iterator<Item = (&str, Material)> {
        self.library
            .materials
            .iter()
            .map(|(id, m)| (id.as_str(), *m))
    }

    /// Weight variation and unscaled region size in template row order.
    pub fn template_regions(&self, name: &str) -> impl Iterator<Item = (f32, f32)> + '_ {
        self.library
            .groups
            .get(name)
            .into_iter()
            .flatten()
            .map(|r| (r.layer.variance, r.layer.region))
    }

    pub fn template_detail_meshes(&self, name: &str) -> impl Iterator<Item = &str> {
        self.library
            .groups
            .get(name)
            .into_iter()
            .flatten()
            .filter_map(|row| row.layer.detail.as_ref())
            .flat_map(|detail| detail.palette.meshes())
            .chain(self.library.litter.values().flat_map(|rule|rule.palette.meshes()))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
    }

    pub fn detail_meshes(&self) -> impl Iterator<Item = &str> {
        self.stamps
            .values()
            .flat_map(|stamp| &stamp.layers)
            .filter_map(|layer| layer.detail.as_ref())
            .flat_map(|detail| detail.palette.meshes())
            .chain(self.library.litter.values().flat_map(|rule|rule.palette.meshes()))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
    }

    #[must_use]
    pub fn rock_formation(&self, name: &str) -> Option<super::RockFormation> {
        self.library.formations.get(name).copied()
    }

    pub(super) fn rock_palette(&self, name: &str) -> &Palette {
        self.library.groups[name][0].layer.planting(Stream::Trees).0
    }

    #[must_use]
    pub fn is_plant_template(&self, name: &str) -> bool {
        self.library.plant_groups.contains(name)
    }

    pub fn template_names(&self) -> impl Iterator<Item = &str> {
        self.library.groups.keys().map(String::as_str)
    }

    pub fn template_rows(&self, name: &str) -> impl Iterator<Item = (&str, u32, [f32; 2])> {
        self.library
            .groups
            .get(name)
            .into_iter()
            .flatten()
            .map(|r| (r.name.as_str(), r.weight, r.layer.clump))
    }

    #[must_use]
    pub fn template(&self, id: usize) -> Option<&str> {
        self.stamps.get(&id).map(|s| s.name.as_str())
    }
    #[must_use]
    pub fn patch_scale(&self, id: usize) -> f32 {
        self.stamps.get(&id).map_or(1., |s| s.scale)
    }
    #[must_use]
    pub fn has_terrain(&self, id: usize) -> bool {
        self.stamps.contains_key(&id)
    }
    #[must_use]
    pub fn terrain_layers(&self, id: usize) -> &[TerrainLayer] {
        self.stamps.get(&id).map_or(&[], |s| &s.layers)
    }

    /// Resolve one candidate stroke before importing its mesh assets.
    /// # Errors
    /// Unknown templates or invalid mesh lists.
    pub fn stroke_meshes(&self, value: &Value) -> Result<Vec<String>, String> {
        if let Some(name) = value.get("template") {
            let group = self
                .library
                .groups
                .get(name.as_str().ok_or("expected template name")?)
                .ok_or("unknown grass template")?;
            return Ok(group
                .iter()
                .flat_map(|row| row.layer.palette.meshes().map(str::to_owned))
                .collect());
        }
        Ok(super::parse_mix(value)?
            .into_iter()
            .map(|(name, _)| name)
            .collect())
    }

    pub(super) fn bind(
        &mut self,
        id: usize,
        value: &Value,
        stroke: super::Stroke,
    ) -> Result<(), String> {
        let Some(name) = value.get("template") else {
            if value.get("patch_scale").is_some() {
                return Err("patch_scale needs a template".into());
            }
            return Ok(());
        };
        if value.get("ground").is_some() || value.get("mix").is_some() {
            return Err("template supplies ground and mix".into());
        }
        let name = name.as_str().ok_or("expected template name")?;
        let group = self
            .library
            .groups
            .get(name)
            .ok_or_else(|| format!("unknown grass template {name}"))?;
        let scale = number(value, "patch_scale", 0.1, 10., Some(1.))?;
        let layers: Vec<_> = group
            .iter()
            .map(|r| {
                let mut layer = r.layer.clone();
                layer.seed ^= stroke.seed;
                layer.region *= scale;
                layer.clump = layer.clump.map(|s| s * scale);
                layer
            })
            .collect();
        let palette = Palette::combined(&layers, stroke.length[1])?;
        self.mixes.insert(id, palette);
        self.stamps.insert(
            id,
            Stamp {
                name: name.into(),
                scale,
                layers,
            },
        );
        Ok(())
    }

    /// Index in the template at this world point, before later strokes mask it.
    #[must_use]
    pub fn layer_index(&self, id: usize, point: [f32; 2]) -> Option<usize> {
        winner(self.terrain_layers(id), point)
    }

    /// Ground inside a particular stroke, before later paint masks it.
    #[must_use]
    pub fn ground_at(&self, id: usize, point: [f32; 2]) -> Ground {
        if let Some(i) = self.layer_index(id, point) {
            self.terrain_layers(id)[i].ground
        } else if self.is_litter(id) {
            Ground::Litter
        } else {
            Ground::Grass
        }
    }
}

fn patch_grain(point: [f32; 2], seed: u32) -> f32 {
    0.51 * noise(point, 0.36, seed ^ 0x5585)
        + 0.28 * noise(point, 0.105, seed ^ 0xe87)
        + 0.12 * noise(point, 0.035, seed ^ 0x1fc3)
}

fn winner(layers: &[TerrainLayer], point: [f32; 2]) -> Option<usize> {
    if layers.len() < 2 {
        return (!layers.is_empty()).then_some(0);
    }
    let mut scores = [0.; 16];
    let mut source = 0;
    for (i, layer) in layers.iter().enumerate() {
        scores[i] = layer.score(point);
        if scores[i] < scores[source] {
            source = i;
        }
    }
    let mut selected = source;
    let mut strongest = 0.;
    let mut local = None;
    for (i, layer) in layers.iter().enumerate() {
        let edge = layers[source].edge(i);
        if i == source || edge.pattern != EdgePattern::Patches || edge.blend == 0. {
            continue;
        }
        let gap = (scores[i] - scores[source]) / scores[i].max(1e-20);
        if gap >= edge.blend {
            continue;
        }
        let base = *local.get_or_insert_with(|| patch_grain(point, layers[source].seed));
        let t = gap / edge.blend;
        let strength = (patch_grain(point, layer.seed) - base) * (1. - t * t) - t;
        if strength > strongest {
            strongest = strength;
            selected = i;
        }
    }
    Some(selected)
}

#[derive(Clone, Debug)]
struct Planting {
    grass: Palette,
    plants: Palette,
    grass_density: f32,
    plant_density: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Stream {
    Ground,
    Shrubs,
    Trees,
}

impl TerrainLayer {
    #[must_use]
    pub fn grass_density(&self) -> f32 {
        if let Some(split) = &self.split {
            return split.grass_density;
        }
        let mut total = 0.;
        let mut grass = 0.;
        for (mesh, weight, _) in self.palette.entries() {
            total += f64::from(weight);
            if mesh.starts_with("grass:") {
                grass += f64::from(weight);
            }
        }
        if total == 0. {
            self.coverage
        } else {
            self.coverage * f32_from_f64(grass / total)
        }
    }

    pub(super) fn planting(&self, stream: Stream) -> (&Palette, f32) {
        match (&self.split, stream) {
            (Some(s), Stream::Ground) => (&s.grass, s.grass_density),
            (Some(s), _) => (&s.plants, s.plant_density),
            (None, Stream::Shrubs) => (&self.palette, 0.),
            (None, _) => (&self.palette, self.coverage),
        }
    }
}

pub(super) fn planted(
    layers: &[TerrainLayer],
    point: [f32; 2],
    hash: u32,
    stream: Stream,
) -> Option<&Palette> {
    let layer = &layers[winner(layers, point)?];
    let (palette, density) = layer.planting(stream);
    (super::meadow::random(hash ^ 0x328f_921b) < density).then_some(palette)
}
