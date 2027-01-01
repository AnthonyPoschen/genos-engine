use genos_character_outfit::tops::{Samples, VEST};
use genos_character_outfit::{json, list, nearest, BTreeMap, Body, Commands, Result, Value, Vec3};
const POCKET: &str = "shoulder_pocket_r";
fn socket(body: &Body, name: &str, part: &str, p: Vec3) -> Result<Value> {
    let (_, q, n) = Samples::new(&body.triangles(part)?, 0.003)?.closest(p);
    let h = if name == POCKET {
        0.002
    } else {
        (p - q).dot(n)
    };
    Ok(
        json!({"command":"set_socket","name":name,"surface":{"near":q,"part":part,"offset":[0,0,h]}}),
    )
}
pub fn commands(doc: &Value, original: &Body, moved: &BTreeMap<usize, Vec3>) -> Result<Commands> {
    let body = Body::parse(doc)?;
    let shift = |part: &str, p: Vec3| -> Result<Vec3> {
        let vs: Vec<_> = body.tree(part)?.into_iter().collect();
        let i = nearest(&original.pos, &vs, p, 1)[0];
        Ok(p + moved.get(&i).copied().unwrap_or_default())
    };
    let mut positions = BTreeMap::<&str, Vec3>::new();
    for s in list(&doc["sockets"])? {
        positions.insert(
            s["name"].as_str().ok_or("missing socket name")?,
            serde_json::from_value(s["position"].clone())?,
        );
    }
    let mut cmds = vec![];
    for name in VEST.into_iter().chain(["mag_pouch_l", "pouch_dump"]) {
        let part = if name == "pouch_dump" {
            "belt"
        } else {
            "armour"
        };
        let p = *positions
            .get(name)
            .ok_or_else(|| format!("missing socket {name}"))?;
        cmds.push(socket(&body, name, part, shift(part, p)?)?);
    }
    let pocket = *positions.get(POCKET).ok_or("missing shoulder socket")?;
    cmds.push(socket(&body, POCKET, "body", pocket)?);
    for part in super::TOPS.into_iter().chain(["armour"]) {
        let (slot, opt) = if part == "armour" {
            ("armour", "msv")
        } else {
            ("top", part)
        };
        let value = list(&doc["mesh"]["slots"])?
            .iter()
            .find(|s| s["name"] == slot)
            .ok_or("unknown slot")?;
        let option = list(&value["options"])?
            .iter()
            .find(|o| o["name"] == opt)
            .ok_or("unknown option")?;
        let mut others = vec![];
        let mut p = pocket;
        for s in list(&option["sockets"]).unwrap_or_default() {
            if s["name"] == POCKET {
                p = serde_json::from_value(s["position"].clone())?;
            } else {
                others.push(s.clone());
            }
        }
        if slot == "armour" {
            p = shift(part, p)?;
        }
        let mut cmd = socket(&body, POCKET, part, p)?;
        cmd.as_object_mut()
            .ok_or("invalid command")?
            .remove("command");
        others.push(cmd);
        cmds.push(
            json!({"command":"set_option_effects","slot":slot,"option":opt,"sockets":others}),
        );
    }
    Ok(cmds)
}
