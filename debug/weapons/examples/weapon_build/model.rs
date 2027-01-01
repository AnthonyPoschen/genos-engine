use super::{json, read, root, Result, Value};
use num_traits::ToPrimitive;
use std::collections::HashSet;

pub(super) struct Model {
    pub commands: Vec<Value>,
    pub parts: HashSet<String>,
    high: bool,
    pub font: Value,
}
pub(super) fn round(x: f64) -> f64 {
    format!("{x:.6}").parse().unwrap_or(x)
}
pub(super) fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}
fn point(v: &Value) -> [f64; 3] {
    std::array::from_fn(|i| num(&v[i]))
}
fn rotation(axis: &Value) -> Result<[i32; 3]> {
    Ok(match axis.as_str() {
        Some("x") => [0, 0, -90],
        Some("-x") => [0, 0, 90],
        Some("z") => [90, 0, 0],
        Some("y") => [0; 3],
        _ => return Err(format!("invalid rotation {axis}").into()),
    })
}
pub(super) fn generate(family: &str, name: &str, lod: &str, photo: bool) -> Result<Vec<Value>> {
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("invalid model name".into());
    }
    let high = match lod {
        "hi" => true,
        "lo" => false,
        _ => return Err("LOD must be hi or lo".into()),
    };
    let source = root().join("assets/source");
    let recipe = read(source.join(format!("{family}/build/models/{name}.json")))?;
    let mut model = Model {
        commands: Vec::new(),
        parts: HashSet::new(),
        high,
        font: read(source.join("m4/build/font.json"))?,
    };
    for step in recipe.as_array().ok_or("expected a model array")? {
        let step = step
            .get(if photo { "photo" } else { "extended" })
            .unwrap_or(step);
        if step.get(if high { "lo" } else { "hi" }).is_some() {
            continue;
        }
        model.apply(step.get(lod).unwrap_or(step))?;
    }
    if !high {
        model
            .commands
            .push(json!({"command":"project_uvs","projection":"box","size":1}));
        model
            .commands
            .push(json!({"command":"pack_uvs","texture_size":4096,"gap":0.0005,"equalize":true}));
    }
    Ok(model.commands)
}
impl Model {
    pub fn add(&mut self, part: &str, primitive: Value, at: [f64; 3], rotate: Value) {
        let mut cmd = json!({"command":"add_primitive","at":at.map(round)});
        cmd["rotate"] = rotate;
        cmd["primitive"] = primitive;
        if self.parts.insert(part.into()) {
            cmd["part"] = json!(part);
            self.commands.push(cmd);
        } else {
            self.commands.push(cmd);
            self.commands
                .push(json!({"command":"part_add_verts","name":part}));
        }
    }
    pub fn cuboid(&mut self, part: &str, lo: [f64; 3], hi: [f64; 3]) {
        let size = [0, 1, 2].map(|i| round(hi[i] - lo[i]));
        let centre = [0, 1, 2].map(|i| f64::midpoint(lo[i], hi[i]));
        self.add(
            part,
            json!({"kind":"cuboid","size":size}),
            centre,
            json!([0, 0, 0]),
        );
    }
    fn apply(&mut self, step: &Value) -> Result<()> {
        if step.get("command").is_some() {
            self.commands.push(step.clone());
            return Ok(());
        }
        let (kind, p) = step
            .as_object()
            .and_then(|o| o.iter().next())
            .ok_or("expected a primitive")?;
        let part = p["part"].as_str().unwrap_or_default();
        match kind.as_str() {
            "primitive" => self.add(
                part,
                p["prim"].clone(),
                point(&p["at"]),
                p["rotate"].clone(),
            ),
            "box" | "bbox" => self.bevel_box(part, p)?,
            "prism" | "prism_xy" => {
                let side = kind == "prism";
                let mut depth = num(&p["depth"]);
                if self.high && side {
                    depth -= 2. * num(&p["sink"]);
                }
                let mut bevel = num(&p["bevel"]);
                if !self.high && bevel < 0.0008 {
                    bevel = 0.;
                }
                let seg = if bevel <= 0. {
                    1
                } else if self.high {
                    p["seg"].as_u64().unwrap_or(if side { 4 } else { 3 })
                } else if side && bevel >= 0.003 {
                    3
                } else {
                    2
                };
                let (at, rot) = if side {
                    ([num(&p["x"]), 0., 0.], [0, -90, 0])
                } else {
                    ([0., 0., num(&p["z0"]) + depth / 2.], [0; 3])
                };
                self.add(part,json!({"kind":"prism","outline":p["outline"],"depth":round(depth),"bevel":round(bevel),"segments":seg}),at,json!(rot));
            }
            "lathe" | "cyl" => {
                let mut seg = p["seg_hi"].as_u64().ok_or("expected u64")?;
                if !self.high {
                    seg = (seg / 2).max(p["seg_lo"].as_u64().ok_or("expected u64")?);
                }
                let mut profile = if kind == "lathe" {
                    p["profile"].clone()
                } else {
                    let (r, l, c) = (num(&p["r"]), num(&p["length"]), num(&p["chamfer"]));
                    if self.high && c > 0. {
                        json!([[0, 0], [r - c, 0], [r, c], [r, l - c], [r - c, l], [0, l]])
                    } else {
                        json!([[0, 0], [r, 0], [r, l], [0, l]])
                    }
                };
                for pair in profile.as_array_mut().ok_or("expected mut")? {
                    for x in pair.as_array_mut().ok_or("expected mut")? {
                        *x = json!(round(num(x)));
                    }
                }
                self.add(part,json!({"kind":"lathe","profile":profile,"segments":seg,"closed":p["closed"]==true}),point(&p["at"]),json!(rotation(&p["axis"])?));
            }
            "knurl_panel" => {
                for span in p["spans"].as_array().ok_or("expected array")? {
                    for j in 0..span[2].as_u64().ok_or("expected u64")? {
                        self.add(
                            part,
                            json!({"kind":"lathe","profile":p["profile"],"segments":4}),
                            [
                                num(&p["x"]),
                                num(&span[1]) + j.to_f64().unwrap_or_default() * num(&p["pitch"]),
                                num(&span[0]),
                            ],
                            p["rotate"].clone(),
                        );
                    }
                }
            }
            "stamp" => self.stamp(part, p)?,
            "engrave" => self.engrave(p)?,
            _ => return Err(format!("unknown shape {kind}").into()),
        }
        Ok(())
    }
    fn bevel_box(&mut self, part: &str, p: &Value) -> Result<()> {
        let (lo, hi) = (point(&p["lo"]), point(&p["hi"]));
        let bevel = p["bevel"].as_f64().unwrap_or_default();
        if bevel <= 0. {
            self.cuboid(part, lo, hi);
        } else {
            let span = [0, 1, 2].map(|i| hi[i] - lo[i]);
            let width = span.into_iter().fold(f64::INFINITY, f64::min);
            let (b, s) = if self.high {
                (
                    bevel.min(0.45 * width),
                    p["seg"].as_u64().ok_or("expected u64")?,
                )
            } else {
                (bevel.max(0.0005).min(0.3 * width), 1)
            };
            let outline = [
                [lo[2], lo[1]],
                [hi[2], lo[1]],
                [hi[2], hi[1]],
                [lo[2], hi[1]],
            ];
            self.add(part,json!({"kind":"prism","outline":outline,"depth":round(span[0]),"bevel":round(b),"segments":s}),[f64::midpoint(lo[0], hi[0]),0.,0.],json!([0,-90,0]));
        }
        Ok(())
    }
}

#[test]
fn the_game_rifle_gets_uvs_and_the_master_gets_engraving() -> Result<()> {
    let game = generate("m4", "m4_rifle", "lo", false)?;
    let master = generate("m4", "m4_rifle", "hi", false)?;
    let engraving = |op: &Value| op["part"] == "lower_receiver_engraving";
    assert!(master.iter().any(engraving));
    assert!(!game.iter().any(engraving));
    assert_eq!(game.last().ok_or("missing UV pack")?["command"], "pack_uvs");
    assert!(!master.iter().any(|op| op["command"] == "pack_uvs"));
    Ok(())
}

#[test]
fn photo_retracts_the_stock_by_one_position() -> Result<()> {
    let stock = |photo| -> Result<f64> {
        let list = generate("m4", "m4_rifle", "lo", photo)?;
        let cmd = list
            .iter()
            .find(|op| op["part"] == "stock")
            .ok_or("missing stock")?;
        Ok(num(&cmd["primitive"]["outline"][0][0]))
    };
    assert!((stock(true)? - stock(false)? - 0.059).abs() < 1e-8);
    Ok(())
}
