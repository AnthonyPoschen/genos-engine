use genos_character_outfit::tops::{wear, TOOL};
use genos_character_outfit::{
    args, id, ids, json, list, mesh, option, replies, BTreeMap, Result, Set, Value, Vec3,
};
fn main() -> Result {
    let Some(mut a) =
        args("soldier-tops-layers DOC [slot=option ...] [--contact GEAR,...:UNDER,...]")
    else {
        return Ok(());
    };
    let mut contacts = vec![];
    while a.iter().any(|s| s == "--contact") {
        let spec = option(&mut a, "--contact", String::new())?;
        let (gear, under) = spec.split_once(':').ok_or("expected GEAR:UNDER")?;
        contacts.push(json!({"command":"contact_check","parts":gear.split(',').collect::<Vec<_>>(),"under":under.split(',').collect::<Vec<_>>(),"reach":0.05}));
    }
    let [doc, rest @ ..] = &a[..] else {
        return Err("expected doc".into());
    };
    let mut cmds: Vec<_> = wear(rest.iter().map(String::as_str), true)?
        .into_iter()
        .map(|(slot, opt)| json!({"command":"set_active","slot":slot,"option":opt}))
        .collect();
    let k = cmds.len();
    cmds.push(json!({"command":"layer_check","reach":0.05,"poses":"rest"}));
    cmds.extend(contacts);
    let reps = replies(&mesh(TOOL, doc, &json!(cmds), false)?)?;
    let check = &reps[k];
    let mut bad: Vec<_> = list(&check["pairs"])?
        .iter()
        .filter(|p| p["rest"]["vertices"].as_u64().unwrap_or(0) > 0)
        .collect();
    let depth = |p: &Value| p["rest"]["max_depth"].as_f64().unwrap_or(0.);
    bad.sort_by(|a, b| depth(b).total_cmp(&depth(a)));
    let mut vertices = Set::new();
    for p in &bad {
        vertices.extend(ids(&p["rest"]["sample"])?.into_iter().take(3));
    }
    let mut positions = BTreeMap::new();
    if !vertices.is_empty() {
        let response = replies(&mesh(
            TOOL,
            doc,
            &json!([{"command":"probe","vertices":vertices}]),
            false,
        )?)?;
        for v in list(&response[0]["vertices"]).unwrap_or_default() {
            let pos: Vec3 = serde_json::from_value(v["position"].clone())?;
            positions.insert(
                id(&v["id"])?,
                json!(pos.map(|x| (x * 1000.).round_ties_even() / 1000.)),
            );
        }
    }
    println!("failing {}/{}", check["failing"], check["checked"]);
    for p in bad {
        let samples: Vec<_> = ids(&p["rest"]["sample"])?
            .into_iter()
            .take(3)
            .map(|v| positions.get(&v).cloned().unwrap_or(json!(v)))
            .collect();
        println!(
            "  {} under {}: {} v, {:.1} mm  {}",
            p["inner"].as_str().unwrap_or(""),
            p["outer"].as_str().unwrap_or(""),
            p["rest"]["vertices"],
            depth(p) * 1000.,
            json!(samples)
        );
    }
    for rep in &list(&reps)?[k + 1..] {
        println!(
            "contact {}",
            rep.to_string().chars().take(600).collect::<String>()
        );
    }
    Ok(())
}
