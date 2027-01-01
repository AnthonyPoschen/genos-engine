//! Project-defined debris. Source overrides classify surveyed models without
//! giving them a physics rig or changing how procedural plants are sampled.
use super::{palette, terrain::number, Clump, Grass};
use genos_json::Value;
use genos_math::f32_from_f64;
use std::collections::BTreeMap;

pub(super) const KINDS: [&str; 4] = ["trees", "shrubs", "rocks", "grass"];

#[derive(Clone, Debug)]
pub(super) struct LitterRule {
    pub ratio: f32,
    pub radius: [f32; 2],
    pub count: [u32; 2],
    pub palette: palette::Palette,
    sources: std::collections::BTreeSet<String>,
}

pub(super) fn read(entries: &[(String, Value)]) -> Result<BTreeMap<String, LitterRule>, String> {
    let mut rules = BTreeMap::new();
    let mut seen = std::collections::BTreeSet::new();
    for (key, v) in entries {
        if !KINDS.contains(&key.as_str()) || rules.contains_key(key) {
            return Err(format!("unknown or duplicate litter category {key}"));
        }
        let pair = |name: &str| {
            v.get(name)
                .and_then(Value::as_array)
                .filter(|a| a.len() == 2)
                .ok_or_else(|| format!("litter {key}: expected {name} pair"))
        };
        let radii = pair("radius")?;
        let radius_at = |i: usize| {
            radii[i]
                .as_f64()
                .filter(|v| (0.0..=8.).contains(v))
                .map(f32_from_f64)
                .ok_or("litter radius must be 0..8 m")
        };
        let radius = [radius_at(0)?, radius_at(1)?];
        let counts = pair("count")?;
        let count_at = |i: usize| {
            counts[i]
                .as_u64()
                .filter(|n| (1..=64).contains(n))
                .and_then(|n| u32::try_from(n).ok())
                .ok_or("litter count must be 1..64")
        };
        let count = [count_at(0)?, count_at(1)?];
        let mix = super::parse_mix(v)?;
        if radius[0] > radius[1] || count[0] > count[1] || mix.is_empty() {
            return Err(format!(
                "litter {key}: expected ordered ranges and nonempty mix"
            ));
        }
        let mut sources = std::collections::BTreeSet::new();
        if let Some(ids) = v.get("sources") {
            for id in ids.as_array().ok_or("expected litter source list")? {
                let id = id
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .ok_or("expected litter source mesh")?;
                if !seen.insert(id) {
                    return Err(format!("duplicate litter source {id}"));
                }
                sources.insert(id.to_owned());
            }
        }
        rules.insert(
            key.clone(),
            LitterRule {
                ratio: number(v, "ratio", 0., 1., None)?,
                radius,
                count,
                palette: palette::Palette::new(mix, palette::scales(v)?, 1.)?,
                sources,
            },
        );
    }
    Ok(rules)
}

impl Grass {
    #[must_use]
    pub fn litter_kind(&self, plant: &Clump) -> &'static str {
        if plant.is_rock() {
            return "rocks";
        }
        let Some(id) = plant.mesh.as_deref() else {
            return "grass";
        };
        for key in KINDS {
            if self
                .library
                .litter
                .get(key)
                .is_some_and(|r| r.sources.contains(id))
            {
                return key;
            }
        }
        if self.is_tree_mesh(id) {
            "trees"
        } else if id.starts_with("grass:") {
            "grass"
        } else {
            "shrubs"
        }
    }
}

impl Grass {
    /// Expected organic and mineral deposits on a three-metre lattice.
    /// A single tree leaves a thin fringe. Overlapping crowns fill the bed.
    /// Only surveyed roots need this extra field. Brush trees already supply
    /// canopy density through their terrain layer.
    #[must_use]
    pub fn deposits(&self) -> BTreeMap<[i32; 2], [u8; 2]> {
        let mut sites = BTreeMap::<[i32; 2], [f32; 2]>::new();
        if self.library.litter.is_empty() {
            return BTreeMap::new();
        }
        for root in self.planted_instances() {
            let kind = self.litter_kind(&root);
            let Some(rule) = self.library.litter.get(kind) else {
                continue;
            };
            if rule.ratio == 0. || kind == "grass" {
                continue;
            }
            let channel = usize::from(kind == "rocks");
            let strength =
                rule.ratio * f32_from_f64(f64::from(rule.count[0] + rule.count[1])) * 0.008;
            let reach = rule.radius[1].max(1.);
            let [x, z] = [root.root.x, root.root.z];
            let start = [x, z].map(|v| genos_math::floor_i32(f64::from((v - reach) / 3.)));
            let end = [x, z].map(|v| genos_math::floor_i32(f64::from((v + reach) / 3.)));
            for i in start[0]..=end[0] {
                for j in start[1]..=end[1] {
                    let [a, b] = [i, j].map(|v| f32_from_f64(f64::from(v) * 3.));
                    let d = ((x - a).powi(2) + (z - b).powi(2)) / reach.powi(2);
                    if d < 1. {
                        sites.entry([i, j]).or_default()[channel] += strength * (1. - d).powi(2);
                    }
                }
            }
        }
        sites
            .into_iter()
            .filter_map(|(cell, values)| {
                let p = cell.map(|v| f32_from_f64(f64::from(v) * 3.));
                if self
                    .exclusions
                    .as_ref()
                    .is_some_and(|e| e.blocks(p, 0.55, false))
                {
                    return None;
                }
                let bytes = values.map(|v| {
                    u8::try_from(genos_math::floor_i32(
                        255. * f64::from(1. - (-v).exp()) + 0.5,
                    ))
                    .unwrap_or(255)
                });
                (bytes != [0, 0]).then_some((cell, bytes))
            })
            .collect()
    }
}
