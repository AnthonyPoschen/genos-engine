use genos_json::{array, float, object, Value};
use genos_terrain::collision::Obstacles;

pub(super) fn run(path: &str, rules: &str, class: &str, xyz: &[String]) -> Result<(), String> {
    let rules = genos_json::parse(&std::fs::read_to_string(rules).map_err(|e| e.to_string())?)?;
    let profile = rules
        .get(class)
        .ok_or_else(|| format!("no surface rules for {class}"))?;
    let position = |values: &[String]| -> Result<Value, String> {
        let coords = values
            .iter()
            .map(|v| v.parse::<f64>().map(float).map_err(|e| e.to_string()));
        Ok(array(coords.collect::<Result<_, _>>()?))
    };
    let query = object([
        ("from", position(&xyz[..3])?),
        ("to", position(&xyz[3..])?),
        ("profile", profile.clone()),
    ]);
    let mut scene = Obstacles::default();
    scene.add_model(&genos_load::load_gltf_file(path).map_err(|e| e.to_string())?)?;
    scene.build();
    println!("{}", genos_json::encode(&scene.trace_query(&query)?));
    Ok(())
}
