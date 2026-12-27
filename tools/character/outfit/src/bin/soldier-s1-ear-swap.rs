use genos_character_outfit::{
    args, doc::Doc, edges, json, round, save, BTreeMap, BTreeSet, Body, Result, Set, Value, Vec3,
};
fn nearest(body: &Body, point: Vec3, tol: f64) -> Result<usize> {
    let dist = |i: usize| body.pos[i].distance_squared(point);
    body.vertices
        .iter()
        .copied()
        .min_by(|&i, &j| dist(i).total_cmp(&dist(j)))
        .filter(|&i| dist(i) <= tol * tol)
        .ok_or_else(|| format!("no match for {point} within {tol}").into())
}
fn ring(body: &Body, side: &str) -> Result<Vec<usize>> {
    let mut cage = [52, 53, 61, 69, 68, 60];
    if side == "r" {
        for i in &mut cage {
            *i = nearest(body, body.pos[*i] * Vec3::new(-1., 1., 1.), 1e-6)?;
        }
    }
    let mut neighbours = vec![Set::new(); body.pos.len()];
    for (_, face) in &body.faces {
        for (i, j) in edges(face) {
            neighbours[i].insert(j);
            neighbours[j].insert(i);
        }
    }
    let mut out = vec![];
    for (i, j) in edges(&cage) {
        let common = &neighbours[i] & &neighbours[j];
        if common.len() != 1 {
            return Err(format!("ambiguous ring edge {i} {j}").into());
        }
        out.push(i);
        out.extend(common);
    }
    Ok(out)
}
fn inside(body: &Body, ring: &[usize]) -> Set {
    let ordered = |(i, j): (usize, usize)| (i.min(j), i.max(j));
    let border: BTreeSet<_> = edges(ring).map(ordered).collect();
    let mut by_edge = BTreeMap::<_, Vec<usize>>::new();
    let mut pending = vec![];
    let mid = body.mean(ring);
    let distance = |p: Vec3| {
        let d = p - mid;
        d.y.hypot(d.z)
    };
    for (index, (_, face)) in body.faces.iter().enumerate() {
        for edge in edges(face).map(ordered) {
            by_edge.entry(edge).or_default().push(index);
            if border.contains(&edge)
                && distance(body.mean(face)) < distance((body.pos[edge.0] + body.pos[edge.1]) * 0.5)
            {
                pending.push(index);
            }
        }
    }
    let mut seen = Set::new();
    while let Some(i) = pending.pop() {
        if seen.insert(i) {
            for edge in edges(&body.faces[i].1).map(ordered) {
                if !border.contains(&edge) {
                    pending.extend(&by_edge[&edge]);
                }
            }
        }
    }
    seen
}
fn parts(body: &Body) -> Result<Value> {
    let mut cmds = vec![];
    for side in ["l", "r"] {
        let old = format!("ear_new_{side}");
        let name = format!("ear_{side}");
        let mut vs = body.part(&old)?.to_vec();
        vs.sort_unstable();
        for part in ["body", "head"] {
            cmds.push(json!({"command":"part_add_verts","name":part,"vertices":vs}));
        }
        cmds.push(json!({"command":"rename_part","name":old,"to":name}));
        cmds.push(json!({"command":"set_part_parent","name":name,"parent":"head"}));
    }
    cmds.push(json!({"command":"remove_part","name":"ears_new"}));
    Ok(Value::Array(cmds))
}
fn main() -> Result {
    let help = "soldier-s1-ear-swap BODY OLD TEMPLATE EARDOC OUT | --parts DOC OUT";
    let Some(a) = args(help) else { return Ok(()) };
    if let [flag, input, out] = a.as_slice() {
        if flag == "--parts" {
            return save(out, &parts(&Body::load(input)?)?);
        }
    }
    let [body, old, template, ears, out] = a.as_slice() else {
        return Err(help.into());
    };
    let body = Body::load(body)?;
    let old = Body::load(old)?;
    let template = Body::load(template)?;
    let place = |p: Vec3| p * Vec3::new(1.06, 1., 1.) + Vec3::new(0., 1.535, 0.0599);
    let mut doc = Doc::default();
    let mut deleted = vec![];
    let mut weld = vec![];
    for side in ["l", "r"] {
        let old_ring = ring(&old, side)?;
        let new_ring = ring(&template, side)?;
        let mapped = old_ring
            .iter()
            .map(|&i| nearest(&body, place(old.pos[i]), 0.006))
            .collect::<Result<Vec<_>>>()?;
        if mapped.iter().collect::<BTreeSet<_>>().len() != mapped.len() {
            return Err("ring maps onto body twice".into());
        }
        let map: BTreeMap<_, _> = new_ring
            .iter()
            .copied()
            .zip(mapped.iter().copied())
            .collect();
        let previous = inside(&body, &mapped);
        let next = inside(&template, &new_ring);
        let used: Set = next
            .iter()
            .flat_map(|&i| template.faces[i].1.iter().copied())
            .collect();
        let index: BTreeMap<_, _> = used
            .iter()
            .copied()
            .enumerate()
            .map(|(i, v)| (v, i))
            .collect();
        let pts: Vec<_> = used
            .iter()
            .map(|v| {
                map.get(v)
                    .map_or_else(|| place(template.pos[*v]), |&i| body.pos[i])
            })
            .collect();
        let faces: Vec<_> = next
            .iter()
            .map(|&i| template.faces[i].1.iter().map(|v| index[v]).collect())
            .collect();
        doc.add(&format!("ear_new_{side}"), &pts, &faces, None, None, None);
        deleted.extend(previous.iter().map(|&i| body.faces[i].0));
        weld.extend(mapped.iter().map(|&i| body.pos[i]));
        println!(
            "side {side}: old ear {} faces, new ear {} faces, ring {} vertices",
            previous.len(),
            next.len(),
            mapped.len()
        );
    }
    save(ears, &doc.document("7d41c0e2a95b3f18"))?;
    deleted.sort_unstable();
    let mut commands = vec![
        json!({"command":"select","mode":"face","by":"ids","faces":deleted}),
        json!({"command":"select_delete"}),
        json!({"command":"import_document","path":ears,"part":"ears_new"}),
    ];
    for p in weld {
        commands.push(json!({"command":"select","mode":"vertex","by":"sphere","center":round(p),"radius":0.0002}));
        commands.push(json!({"command":"select_weld","distance":0.0003}));
    }
    save(out, &Value::Array(commands))
}
