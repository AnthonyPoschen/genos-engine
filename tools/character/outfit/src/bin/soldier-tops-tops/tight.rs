use genos_character_outfit::tops::{array, newell, ray};
use genos_character_outfit::{
    edges, id, json, list, num, points, tris, BTreeMap, Body, Faces, Result, Set, Triangle, Value,
    Vec3,
};
fn loops(faces: &Faces) -> Faces {
    let mut count = BTreeMap::new();
    for (i, j) in faces.iter().flat_map(|f| edges(f)) {
        *count.entry((i.min(j), i.max(j))).or_insert(0) += 1;
    }
    let boundary: Vec<_> = faces
        .iter()
        .flat_map(|f| edges(f))
        .filter(|&(i, j)| count[&(i.min(j), i.max(j))] == 1)
        .collect();
    let successor: BTreeMap<_, _> = boundary.iter().copied().collect();
    let mut seen = Set::new();
    let mut result = vec![];
    for (mut i, _) in boundary {
        if seen.contains(&i) {
            continue;
        }
        let mut row = vec![];
        while let Some(&next) = successor.get(&i) {
            if !seen.insert(i) {
                break;
            }
            row.push(i);
            i = next;
        }
        result.push(row);
    }
    result
}
fn selection(body: &Body, mesh: &Value, combat: bool) -> Result<(Set, Set, Set)> {
    let mut bone = BTreeMap::<&str, (Vec3, Vec3)>::new();
    for row in list(&mesh["bones"])? {
        bone.insert(
            row["name"].as_str().ok_or("unnamed bone")?,
            (
                serde_json::from_value(row["position"].clone())?,
                serde_json::from_value(row["tail"].clone())?,
            ),
        );
    }
    let hands = body.union(&["hands", "hand_l", "hand_r"])?;
    let skip = &hands
        | &body.union(&[
            "head",
            "leg_l",
            "leg_r",
            "arm_l",
            "arm_r",
            "feet",
            "eyeball_l",
            "eyeball_r",
        ])?;
    let mut selected = &body.tree("body")? - &skip;
    selected.retain(|&i| body.pos[i].y >= 1.);
    let mut sleeve = Set::new();
    let mut collar = Set::new();
    for side in ["l", "r"] {
        let arm = &body.tree(&format!("arm_{side}"))? - &hands;
        let first = *arm.first().ok_or("empty arm")?;
        let mut rings = BTreeMap::<usize, Vec<usize>>::new();
        for i in arm {
            rings.entry((i - first) / 24).or_default().push(i);
        }
        let upper = bone
            .get(format!("upper_arm_{side}").as_str())
            .ok_or("missing upper arm")?;
        let fore = bone
            .get(format!("forearm_{side}").as_str())
            .ok_or("missing forearm")?;
        for ring in rings.values() {
            let t = ring
                .iter()
                .map(|&i| {
                    let along = |&(start, end): &(Vec3, Vec3)| {
                        (body.pos[i] - start).dot(end - start) / (end - start).length_squared()
                    };
                    let v = along(upper);
                    if v <= 1. {
                        v
                    } else {
                        1. + along(fore)
                    }
                })
                .sum::<f64>()
                / num(ring.len());
            if t < if combat { 1.84 } else { 0.5 } {
                sleeve.extend(ring);
            }
        }
    }
    if combat {
        collar = body.tree("head")?;
        collar.retain(|&i| body.pos[i].y < 1.552 - 0.2 * body.pos[i].z);
    }
    selected.extend(&sleeve);
    selected.extend(&collar);
    Ok((selected, sleeve, collar))
}
struct Writer<'a> {
    mesh: &'a mut Value,
    next: &'a mut [usize; 2],
    weights: BTreeMap<usize, Value>,
}
impl Writer<'_> {
    fn vertex(&mut self, i: usize, p: Vec3) -> Result<usize> {
        let v = self.next[0];
        self.next[0] += 1;
        array(&mut self.mesh["vertices"])?.push(json!([v, p.x, p.y, p.z]));
        array(&mut self.mesh["weights"])?
            .push(json!([v, self.weights.get(&i).ok_or("missing weight")?]));
        Ok(v)
    }
    fn face(&mut self, face: &[usize]) -> Result {
        array(&mut self.mesh["faces"])?.push(json!([self.next[1], face]));
        self.next[1] += 1;
        Ok(())
    }
}
pub fn build(
    body: &Body,
    mesh: &mut Value,
    name: &str,
    lower: &[Triangle],
    next: &mut [usize; 2],
) -> Result {
    let combat = name == "combat_shirt";
    let (selected, sleeve, collar) = selection(body, mesh, combat)?;
    let faces = body.within(&selected);
    let normals = genos_character_outfit::tops::fan_normals(&body.pos, &body.surface("body")?.0);
    let used: Set = faces.iter().flatten().copied().collect();
    let nb = super::neighbors::adjacent(&faces);
    let mut req = BTreeMap::new();
    let mut lifted = 0;
    let base = |i: &usize| {
        if !combat {
            0.0025_f64
        } else if sleeve.contains(i) {
            0.0035
        } else {
            0.003
        }
    };
    for &i in &used {
        let distance = ray(lower, body.pos[i] + normals[i] * 1e-4, normals[i], 0.05);
        if distance.is_some() {
            lifted += 1;
        }
        req.insert(i, base(&i).max(distance.unwrap_or(0.) + 0.0025));
    }
    let mut off = req.clone();
    for _ in 0..2 {
        off = used
            .iter()
            .map(|&i| {
                (
                    i,
                    req[&i].max(nb[&i].iter().map(|j| off[j]).sum::<f64>() / num(nb[&i].len())),
                )
            })
            .collect();
    }
    let boundaries = loops(&faces);
    let edge: Set = boundaries.iter().flatten().copied().collect();
    let mut weights = BTreeMap::new();
    for row in list(&mesh["weights"])? {
        weights.insert(id(&row[0])?, row[1].clone());
    }
    let mut writer = Writer {
        mesh,
        next,
        weights,
    };
    let mut map = BTreeMap::new();
    let mut pos = body.pos.clone();
    for &i in &used {
        pos[i] += normals[i] * (off[&i] + if edge.contains(&i) { 0.0015 } else { 0. });
        map.insert(i, writer.vertex(i, pos[i])?);
    }
    for f in &faces {
        writer.face(&f.iter().map(|i| map[i]).collect::<Vec<_>>())?;
    }
    let mut lips = vec![];
    for lp in &boundaries {
        let mut lip = BTreeMap::new();
        for &i in lp {
            let under = if req[&i] > base(&i) {
                req[&i] - 0.0025
            } else {
                0.
            };
            let v = writer.vertex(i, body.pos[i] + normals[i] * (under + 0.001))?;
            lip.insert(i, v);
            lips.push(v);
        }
        for (i, j) in edges(lp) {
            writer.face(&[map[&j], map[&i], lip[&i], lip[&j]])?;
        }
    }
    let mut vertices: Vec<_> = map.values().copied().collect();
    vertices.extend(&lips);
    let parts = array(&mut writer.mesh["parts"])?;
    parts.push(json!({"name":name,"parent":null,"vertices":vertices,"material":"cotton_jersey"}));
    if combat {
        trim(body, parts, name, &map, &nb, &sleeve, &collar)?;
    }
    lips.extend(edge.iter().map(|v| map[v]));
    parts.push(json!({"name":format!("hem_{name}"),"parent":name,"vertices":lips,"material":null}));
    let mut region = &used - &edge;
    let top = points(&pos, &tris(&faces));
    let mut dropped = 0;
    for f in &faces {
        if f.iter().all(|i| region.contains(i))
            && ray(&top, body.mean(f), newell(&body.pos, f), 0.05).is_none()
        {
            for i in f {
                region.remove(i);
            }
            dropped += 1;
        }
    }
    parts.push(json!({"name":format!("{name}_skin"),"parent":"body","vertices":region}));
    println!("{name} faces {} verts {} lifted {lifted} loops {:?} region {} kept_drawn {dropped} max_offset_mm {:.1}",faces.len(),used.len(),boundaries.iter().map(Vec::len).collect::<Vec<_>>(),region.len(),off.values().copied().fold(0.,f64::max)*1000.);
    Ok(())
}
fn trim(
    body: &Body,
    parts: &mut Vec<Value>,
    name: &str,
    map: &BTreeMap<usize, usize>,
    nb: &BTreeMap<usize, Vec<usize>>,
    sleeve: &Set,
    collar: &Set,
) -> Result {
    for side in ["l", "r"] {
        let arm = body.tree(&format!("arm_{side}"))?;
        let vs: Vec<_> = map
            .keys()
            .filter(|i| sleeve.contains(i) && arm.contains(i))
            .map(|i| map[i])
            .collect();
        parts.push(json!({"name":format!("{name}_sleeve_{side}"),"parent":name,"vertices":vs,"material":"ocp_fabric"}));
    }
    if !collar.is_empty() {
        let ring: Set = collar
            .iter()
            .flat_map(|i| nb.get(i).into_iter().flatten().copied())
            .collect();
        let vs: Vec<_> = map
            .keys()
            .filter(|i| collar.contains(i) || ring.contains(i))
            .map(|i| map[i])
            .collect();
        parts.push(json!({"name":format!("{name}_collar"),"parent":name,"vertices":vs,"material":"ocp_fabric"}));
    }
    Ok(())
}
