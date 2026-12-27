use crate::{centre, json, BTreeMap, Body, Commands, Result, Set, Vec3};
fn rim(name: &str, repeat: u32, scale: f64) -> Commands {
    vec![
        json!({"command":"select","mode":"edge","by":"boundary"}),
        json!({"command":"select","by":"part","name":name,"op":"intersect"}),
        json!({"command":"select_smooth_curve","boundary":true,"repeat":repeat,"factor":0.5}),
        json!({"command":"select","mode":"face","by":"part","name":name}),
        json!({"command":"select_smooth","mode":"taubin","scale":scale,"fade":0.01}),
    ]
}
fn shell(name: &str, faces: Set) -> Commands {
    let faces: Vec<_> = faces.into_iter().collect();
    let mut c = vec![
        json!({"command":"select","mode":"face","by":"ids","faces":faces}),
        json!({"command":"select_duplicate"}),
        json!({"command":"select_separate","name":name}),
        json!({"command":"select","mode":"face","by":"part","name":name}),
    ];
    let (offset, smooth, material, color) = match name {
        "trousers" => (0.010, 0.06, "ocp_fabric", [0.42, 0.40, 0.30]),
        "boots" => (0.016, 0.04, "suede_coyote", [0.45, 0.36, 0.25]),
        "coat" => (0.020, 0.06, "ocp_fabric", [0.45, 0.43, 0.33]),
        "gloves" => (0., 0., "glove_fabric", [0.40, 0.35, 0.27]),
        "hair" => (0.003, 0., "hair_short", [0.12, 0.09, 0.07]),
        "helmet" => (0.028, 0.10, "ocp_fabric", [0.42, 0.40, 0.31]),
        "eyewear" => (0.012, 0.05, "lens_clear", [0.75, 0.8, 0.85]),
        "eyewear_arms" => (0.0068, 0., "polymer_black", [0.; 3]),
        "armour" => (0.042, 0.1, "ocp_cordura", [0.40, 0.38, 0.29]),
        "belt" => (0.028, 0.06, "nylon_webbing", [0.5, 0.42, 0.3]),
        "knee_pads" => (0.026, 0.05, "polymer_black", [0.25, 0.22, 0.18]),
        "plate_front" | "plate_back" => (0.054, 0.08, "ocp_cordura", [0.; 3]),
        _ => (0.024, 0.05, "ocp_fabric", [0.; 3]),
    };
    let parent = match name {
        "eyewear_arms" => Some("eyewear"),
        "plate_front" | "plate_back" => Some("armour"),
        "cargo_pocket_l" | "cargo_pocket_r" => Some("trousers"),
        _ => None,
    };
    if let Some(p) = parent {
        c[2]["parent"] = json!(p);
    }
    if name != "gloves" {
        c.push(json!({"command":"select_subdivide"}));
        if name != "eyewear_arms" {
            c.push(json!({"command":"select_smooth","mode":"relax","repeat":1}));
        }
        c.push(json!({"command":"select_shrinkwrap","target":"body","offset":offset}));
        if smooth > 0. {
            c.push(json!({"command":"select_smooth","mode":"taubin","scale":smooth,"fade":0.01}));
        }
        if name == "eyewear_arms" {
            c.push(json!({"command":"select_solidify","thickness":0.002}));
        }
    }
    c.push(json!({"command":"set_part_material","name":name,"material":material}));
    if parent.is_none() {
        c.push(json!({"command":"set_part_color","name":name,"color":color}));
    }
    if name == "boots" {
        c.extend([json!({"command":"select","mode":"vertex","by":"box","min":[-0.3,-0.1,-0.2],"max":[0.3,0.008,0.4]}),json!({"command":"select","by":"part","name":"boots","op":"intersect"}),json!({"command":"select_scale","factor":[1,0,1],"pivot":[0,-0.025,0]})]);
    }
    let (edge, scale, thickness) = match name {
        "helmet" => (40, 0.1, 0.008),
        "eyewear" => (30, 0.06, 0.002),
        "armour" => (90, 0.12, 0.012),
        "belt" => (30, 0.06, 0.004),
        "knee_pads" => (20, 0.05, 0.01),
        "plate_front" | "plate_back" => (20, 0.08, 0.01),
        "cargo_pocket_l" | "cargo_pocket_r" => (10, 0.05, 0.004),
        _ => return c,
    };
    c.extend(rim(name, edge, scale));
    c.extend([
        json!({"command":"select","mode":"face","by":"part","name":name}),
        json!({"command":"select_solidify","thickness":thickness}),
    ]);
    c
}
fn leg_parts(body: &Body, centres: &BTreeMap<usize, Vec3>, part: &str) -> Result<Commands> {
    let mut cmds = vec![];
    let mut knees = Set::new();
    for (side, sign) in [("l", 1.), ("r", -1.)] {
        let vs = body.tree(&format!("leg_{side}"))?;
        let leg = body
            .faces
            .iter()
            .filter(|(_, face)| face.iter().all(|v| vs.contains(v)))
            .map(|(i, _)| *i)
            .collect::<Vec<_>>();
        let cargo = part == "budget_fill";
        let mid = centre(leg.iter().map(|i| centres[i]).filter(|v| {
            if cargo {
                v.y > 0.62 && v.y < 0.70
            } else {
                v.y > 0.44 && v.y < 0.50
            }
        }));
        let selected: Set = leg
            .into_iter()
            .filter(|i| {
                let p = centres[i];
                if cargo {
                    p.y > 0.56 && p.y < 0.74 && sign * (p.x - mid.x) > 0.035
                } else {
                    p.y > 0.41 && p.y < 0.55 && p.z > mid.z + 0.015 && (p.x - mid.x).abs() < 0.06
                }
            })
            .collect();
        if cargo {
            cmds.extend(shell(&format!("cargo_pocket_{side}"), selected));
        } else {
            knees.extend(selected);
        }
    }
    if part == "knee_pads_redo" {
        cmds.extend([
            json!({"command":"select","mode":"face","by":"part","name":"knee_pads"}),
            json!({"command":"select_delete"}),
            json!({"command":"remove_part","name":"knee_pads"}),
        ]);
    }
    if part != "budget_fill" {
        cmds.extend(shell("knee_pads", knees));
    }
    Ok(cmds)
}
/// # Errors
/// The requested cage or an input part is unavailable.
pub fn build(body: &Body, part: &str, finish: f64) -> Result<Commands> {
    if finish != 0. {
        return Ok(rim(part, 6, finish));
    }
    if part == "hair_rim" {
        return Ok(rim("hair", 30, 0.05));
    }
    if part == "coat_rim" {
        return Ok(rim("coat", 60, 0.03));
    }
    build_part(body, part)
}
fn build_part(body: &Body, part: &str) -> Result<Commands> {
    let centres: BTreeMap<_, _> = body.faces.iter().map(|(i, f)| (*i, body.mean(f))).collect();
    if matches!(part, "budget_fill" | "knee_pads" | "knee_pads_redo") {
        return leg_parts(body, &centres, part);
    }
    let inside = |name: &str| -> Result<Set> {
        let vs = body.tree(name)?;
        Ok(body
            .faces
            .iter()
            .filter(|(_, f)| f.iter().all(|v| vs.contains(v)))
            .map(|(i, _)| *i)
            .collect())
    };
    let skin = &(&inside("body")? - &inside("eyeball_l")?) - &inside("eyeball_r")?;
    let hands = &inside("hand_l")? | &inside("hand_r")?;
    let arms = &inside("arm_l")? | &inside("arm_r")?;
    let head = inside("head")?;
    let torso = &(&(&skin - &hands) - &arms) - &head;
    let touching = |vs: &Set| -> Set {
        body.faces
            .iter()
            .filter(|(_, f)| f.iter().any(|v| vs.contains(v)))
            .map(|(i, _)| *i)
            .collect()
    };
    let verts = |fs: &Set| -> Set {
        body.faces
            .iter()
            .filter(|(i, _)| fs.contains(i))
            .flat_map(|(_, f)| f.iter().copied())
            .collect()
    };
    let hand_touch = touching(&(&body.tree("hand_l")? | &body.tree("hand_r")?));
    let select = |set: &Set, filter: fn(Vec3) -> bool| -> Set {
        set.iter().copied().filter(|i| filter(centres[i])).collect()
    };
    let faces = match part {
        "trousers" => select(&(&(&skin - &hands) - &arms), |p| {
            p.y > 0.12 && p.y < 1.08 && p.x.abs() < 0.25
        }),
        "boots" => select(&skin, |p| p.y < 0.21 && p.x.abs() < 0.25),
        "coat" => select(&(&(&skin - &hand_touch) - &head), |p| {
            p.y > 0.975 && p.y < 1.515
        }),
        "gloves" => &touching(&verts(&hand_touch)) & &skin,
        "hair" => {
            let scalp = inside("scalp")?;
            &scalp | &select(&(&head & &touching(&verts(&scalp))), |p| p.y > 1.66)
        }
        "helmet" => select(&head, |p| {
            let edge = 1.64 + (p.z.clamp(-0.03, 0.17) + 0.03) / 0.20 * 0.075;
            p.y > if p.x.abs() > 0.07 && p.z < 0.06 {
                edge.max(1.70)
            } else {
                edge
            }
        }),
        "eyewear" => {
            let mut cmds = shell(
                part,
                select(&head, |p| {
                    p.y > 1.645 && p.y < 1.695 && p.x.abs() < 0.07 && p.z > 0.11
                }),
            );
            cmds.extend(shell(
                "eyewear_arms",
                select(&head, |p| {
                    p.y > 1.666 && p.y < 1.686 && p.x.abs() > 0.062 && p.z > -0.005 && p.z < 0.11
                }),
            ));
            return Ok(cmds);
        }
        "armour" => select(&torso, |p| {
            let ax = p.x.abs();
            p.y > 1.05 && p.y < (if ax < 0.15 { 1.32 } else { 1.24 }) && ax < 0.21
                || (1.32..1.4).contains(&p.y) && ax < 0.13
                || (1.4..1.47).contains(&p.y) && ax > 0.05 && ax < 0.13
        }),
        "belt" => select(&torso, |p| p.y > 0.985 && p.y < 1.045 && p.x.abs() < 0.22),
        "armour_parts" => {
            let mut cmds = shell(
                "plate_front",
                select(&torso, |p| {
                    p.y > 1.12 && p.y < 1.37 && p.x.abs() < 0.12 && p.z > 0.04
                }),
            );
            cmds.extend(shell(
                "plate_back",
                select(&torso, |p| {
                    p.y > 1.12 && p.y < 1.40 && p.x.abs() < 0.12 && p.z < -0.02
                }),
            ));
            return Ok(cmds);
        }
        _ => return Err(format!("unknown kit part {part}").into()),
    };
    Ok(shell(part, faces))
}
