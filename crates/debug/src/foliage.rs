use genos_foliage::{grass::Grass, tree::Tree, Wind};
use genos_math::f32_from_f64;
use genos_mcp::json::{array, bool, encode, float, int, object, string, Value};
use genos_scene::{EngineSettings, Vec3};

#[must_use]
pub fn catalogue() -> Value {
    use genos_foliage::{biome::BIOMES, catalogue::RECIPES};

    let profiles = BIOMES
        .iter()
        .map(|profile| {
            let candidates = profile
                .candidates()
                .iter()
                .map(|plant| {
                    object([
                        ("wcvp_id", int(plant.wcvp_id.into())),
                        ("name", string(plant.name)),
                        ("weight", int(plant.weight.into())),
                        ("height_m", float(plant.height_m.into())),
                        ("kind", string(RECIPES[plant.variants().start].kind.name())),
                        ("proxy_ids", array(plant.variants().map(count).collect())),
                    ])
                })
                .collect();
            object([
                ("id", string(profile.id)),
                ("candidates", array(candidates)),
            ])
        })
        .collect();
    object([
        ("recipes", count(RECIPES.len())),
        ("biomes", array(profiles)),
    ])
}

#[must_use]
pub fn count(n: usize) -> Value {
    int(i64::try_from(n).unwrap_or(i64::MAX))
}

#[must_use]
pub fn vector(v: Vec3) -> Value {
    array([v.x, v.y, v.z].map(|x| float(x.into())).to_vec())
}

/// # Errors
/// The named field must contain three finite numbers.
pub fn read_vec(args: &Value, key: &str) -> Result<Vec3, String> {
    let Some([x, y, z]) = args.get(key).and_then(Value::as_array) else {
        return Err(format!("{key} needs 3 coordinates"));
    };
    let component = |v: &Value| {
        v.as_f64()
            .map(f32_from_f64)
            .filter(|f| f.is_finite())
            .ok_or("invalid component")
    };
    Ok(Vec3::new(component(x)?, component(y)?, component(z)?))
}

/// # Errors
/// Reject the entire change if a field is invalid.
pub fn update_wind(wind: &mut Wind, args: &Value) -> Result<(), String> {
    let Value::Object(entries) = args else {
        return Err("expected wind fields".into());
    };
    let mut next = *wind;
    for (key, value) in entries {
        next.set_key(key, &encode(value))?;
    }
    *wind = next;
    Ok(())
}

fn species(batch: &genos_foliage::strand::Batch) -> Value {
    use genos_foliage::grass::meadow::{stand, Species};
    let mut fescue = 0;
    let mut rye = 0;
    let mut oats = 0;
    for root in batch.roots() {
        match stand(root.position).0 {
            Species::Fescue => fescue += 1,
            Species::Ryegrass => rye += 1,
            Species::WildOat => oats += 1,
        }
    }
    object([
        ("fescue", count(fescue)),
        ("ryegrass", count(rye)),
        ("wild_oat", count(oats)),
    ])
}

fn tiers(grass: &Grass) -> Value {
    let mut totals = std::collections::BTreeMap::new();
    for batch in grass.batches() {
        let [patches, roots, guides] = totals.entry(batch.spacing()).or_insert([0; 3]);
        *patches += 1;
        *roots += batch.roots().len();
        if batch.simulated() {
            *guides += 4;
        }
    }
    array(
        totals
            .into_iter()
            .map(|(width, [patches, roots, guides])| {
                object([
                    ("spacing_m", count(usize::from(width))),
                    (
                        "stems_per_root",
                        count(usize::from(genos_foliage::grass::meadow::stems(width))),
                    ),
                    ("patches", count(patches)),
                    ("roots", count(roots)),
                    ("guides", count(guides)),
                ])
            })
            .collect(),
    )
}

#[must_use]
pub fn stats(grass: &Grass, tree: Option<&Tree>, wind: &Wind, time_s: f32, dump: bool) -> Value {
    let parts = tree.map_or(&[][..], Tree::segments);
    let origin = parts.first().map_or(Vec3::ZERO, |p| p.start);
    let patches = grass.batches().len();
    let bend = grass
        .batches()
        .flat_map(genos_foliage::strand::Batch::offsets)
        .map(Vec3::length)
        .fold(0.0, f32::max);
    let mut values = vec![
        ("wind", string(wind.to_text())),
        ("sample_mps", vector(wind.sample(origin, time_s))),
        ("strokes", count(grass.strokes().len())),
        ("roots", count(grass.root_count())),
        ("patches", count(patches)),
        ("guides", count(grass.guide_count())),
        ("tiers", tiers(grass)),
        ("max_bend", float(bend.into())),
        ("segments", count(parts.len())),
        ("breaks", count(parts.iter().filter(|p| p.broken).count())),
        (
            "detached",
            count(parts.iter().filter(|p| p.detached).count()),
        ),
        ("crown", parts.get(3).map_or(Value::Null, |s| vector(s.end))),
    ];
    if dump {
        values.push(("paint", grass.to_json()));
        values.push((
            "bones",
            array(
                parts
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        object([
                            ("id", count(i)),
                            ("parent", p.parent.map_or(Value::Null, count)),
                            ("base", vector(p.start)),
                            ("tip", vector(p.end)),
                            ("radius", float(p.radius.into())),
                            ("damage", float(p.damage.into())),
                            ("break_ns", float(p.break_impulse().into())),
                            ("break_j", float(p.break_energy().into())),
                            ("cut_from", p.cut_from.map_or(Value::Null, count)),
                            ("broken", bool(p.broken)),
                            ("stump", bool(p.is_stump())),
                            ("detached", bool(p.detached)),
                        ])
                    })
                    .collect(),
            ),
        ));
        values.push((
            "batches",
            array(
                grass
                    .batches()
                    .map(|batch| {
                        object([
                            ("roots", count(batch.roots().len())),
                            ("species", species(batch)),
                            ("spacing_m", count(usize::from(batch.spacing()))),
                            ("simulated", bool(batch.simulated())),
                            ("corners", array(batch.corners().map(vector).to_vec())),
                            ("offsets", array(batch.offsets().map(vector).to_vec())),
                        ])
                    })
                    .collect(),
            ),
        ));
    }
    Value::Object(
        values
            .into_iter()
            .map(|(name, value)| (name.into(), value))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wind_edits_round_trip_and_invalid_updates_are_atomic() -> Result<(), String> {
        let mut wind = Wind::default();
        update_wind(&mut wind, &object([("x", float(-5.5)), ("seed", int(72))]))?;
        let saved = Wind::parse(&wind.to_text())?;
        assert_eq!(wind, saved);
        assert!(update_wind(
            &mut wind,
            &object([("x", float(6.0)), ("gust", float(1.1))])
        )
        .is_err());
        assert_eq!(wind, saved);
        Ok(())
    }
}
