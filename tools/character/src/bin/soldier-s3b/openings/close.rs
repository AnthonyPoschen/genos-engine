use super::{
    array, bind, distances, frame, json, links, mirror, number, part_faces, points, roots, rows,
    smooth, swap, text, triangles, weights, BTreeMap, BTreeSet, HashMap, Mesh, Nearest, Opening,
    Result, Rim, ToPrimitive, Triangle, Value, Vec3, Vertices, Weights,
};
const GAP: f64 = 0.003;
const THICK: f64 = 0.003;
const BLEND: f64 = 0.06;
fn radial(r: &Rim, p: Vec3) -> Vec3 {
    (p - r.center).reject_from_normalized(r.axis)
}
fn unit(v: Vec3) -> Vec3 {
    v / (v.length() + 1e-12)
}
fn shrink(
    m: &Mesh,
    r: &Rim,
    ids: &Vertices,
    tri: &[Triangle],
    adj: &[Vertices],
) -> BTreeMap<usize, f64> {
    let mut full = BTreeMap::new();
    for &i in ids {
        let d = distances(tri, m.pos[i], -unit(radial(r, m.pos[i])))
            .filter(|&d| d < r.dia)
            .reduce(f64::min);
        if let Some(x) = d {
            full.insert(i, (x - GAP - THICK).max(0.));
        }
    }
    let hits = full.clone();
    if hits.is_empty() {
        return full;
    }
    for &i in ids {
        full.entry(i).or_insert_with(|| {
            let mut near = hits
                .iter()
                .map(|(&j, &d)| (m.pos[i].distance_squared(m.pos[j]), d))
                .collect::<Vec<_>>();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            near.truncate(4);
            near.iter().map(|x| x.1).sum::<f64>() / near.len().to_f64().unwrap_or(1.)
        });
    }
    for _ in 0..2 {
        let old = full.clone();
        for (&i, d) in &mut full {
            let neighbours = adj[i]
                .intersection(ids)
                .copied()
                .chain(std::iter::once(i))
                .collect::<Vec<_>>();
            *d = neighbours.iter().map(|j| old[j]).sum::<f64>()
                / neighbours.len().to_f64().unwrap_or(1.);
        }
    }
    let edge = full.clone();
    for (&i, d) in &mut full {
        if (m.pos[i] - r.center).dot(r.axis) < -0.002 {
            let dist = |j| m.pos[i].distance_squared(m.pos[j]);
            if let Some(j) = r
                .ring
                .iter()
                .filter(|j| ids.contains(j))
                .min_by(|&&a, &&b| dist(a).total_cmp(&dist(b)))
            {
                *d = edge[j];
                continue;
            }
        }
        if let Some(x) = hits.get(&i) {
            *d = d.min(*x);
        }
    }
    full
}
type Map = BTreeMap<u64, Weights>;
fn taper(
    mesh: &mut Mesh,
    spec: &Opening,
    r: &Rim,
    adj: &[Vertices],
    influences: &mut Map,
    touched: &mut Vertices,
) -> Result<Vec<Triangle>> {
    let (name, (garment, _, inside, _, _)) = spec;
    let cloth = &mesh.tree(garment)? - &r.band;
    let mut faces = Vertices::new();
    for part in inside {
        faces.extend(part_faces(mesh, part)?);
    }
    let mut near = &faces - &part_faces(mesh, garment)?;
    near.retain(|&i| mesh.pos[mesh.faces[i][0]].distance(r.center) < 0.3);
    let tri = triangles(mesh, &near);
    if name == "collar" {
        return Ok(tri);
    }
    let ids = cloth
        .iter()
        .copied()
        .filter(|&i| {
            (-0.04..=BLEND).contains(&(mesh.pos[i] - r.center).dot(r.axis))
                && radial(r, mesh.pos[i]).length() < 0.6 * r.dia + 0.02
        })
        .collect::<Vertices>();
    let inner = (&bind::group(mesh, inside, false)? - &cloth)
        .into_iter()
        .collect::<Vec<_>>();
    let pts = points(mesh, &inner);
    let tree = Nearest::new(&pts);
    let full = shrink(mesh, r, &ids, &tri, adj);
    let mut moved = 0;
    for i in ids {
        let t = 1. - smooth(0.01, BLEND, (mesh.pos[i] - r.center).dot(r.axis));
        if t <= 0. {
            continue;
        }
        let amount = full.get(&i).copied().unwrap_or_default() * t;
        if amount > 1e-5 && r.band.is_empty() {
            let direction = unit(radial(r, mesh.pos[i]));
            mesh.pos[i] -= direction * amount;
            moved += 1;
        }
        if garment == "gloves" {
            continue;
        }
        let id = mesh.ids[i];
        let j = mesh.ids[inner[tree.find(mesh.pos[i]).0]];
        let mixed = bind::blend(&influences[&id], &influences[&j], t);
        let mut sorted = mixed.into_iter().collect::<Vec<_>>();
        sorted.sort_by(|a, b| b.1.total_cmp(&a.1));
        sorted.truncate(4);
        let total = sorted.iter().map(|p| p.1).sum::<f64>();
        influences.insert(
            id,
            sorted.into_iter().map(|(k, x)| (k, x / total)).collect(),
        );
        touched.insert(i);
    }
    println!("{name}: {moved} vertices tapered");
    Ok(tri)
}
fn fit(r: &Rim, p: Vec3, tri: &[Triangle], mut depth: f64) -> Vec3 {
    let offset = radial(r, p);
    let direction = unit(offset);
    let room = offset.length() - THICK;
    loop {
        let origin = r.center + r.axis * ((p - r.center).dot(r.axis) + depth);
        let inner = distances(tri, origin, direction)
            .filter(|&d| d < room + 0.01)
            .fold(0., f64::max);
        if depth <= 0.0015 {
            return origin + direction * room.max(inner + GAP);
        }
        if inner + GAP <= room {
            return origin + direction * room;
        }
        depth *= 0.6;
    }
}
fn extend_parts(m: &mut Value, source: &BTreeMap<u64, u64>, spec: &Opening) -> Result<()> {
    let cfg = bind::config()?;
    for part in rows(&mut m["parts"])? {
        let key = text(&part["name"])?;
        if cfg.cover.iter().any(|(k, _)| k == key)
            || cfg.old_cover.iter().any(|k| k == key)
            || cfg.s2_slot.contains_key(key)
        {
            continue;
        }
        let mut ids: BTreeSet<u64> = serde_json::from_value(part["vertices"].clone())?;
        let old = ids.len();
        for (&new, parent) in source {
            if ids.contains(parent) {
                ids.insert(new);
            }
        }
        if ids.len() != old {
            part["vertices"] = json!(ids);
        }
    }
    rows(&mut m["parts"])?.push(json!({"name":format!("hem_{}",spec.0),"parent":spec.1.0,"vertices":source.keys().collect::<Vec<_>>(),"relation":{"kind":"unique"},"color":null,"material":null}));
    for c in rows(&mut m["correctives"])? {
        let deltas = rows(&mut c["deltas"])?;
        let map = deltas
            .iter()
            .filter_map(|d| Some((d[0].as_u64()?, d.clone())))
            .collect::<HashMap<_, _>>();
        for (&new, parent) in source {
            if let Some(old) = map.get(parent) {
                let mut row = old.clone();
                row[0] = json!(new);
                deltas.push(row);
            }
        }
    }
    Ok(())
}
fn add_band(
    raw: &mut Value,
    mesh: &mut Mesh,
    spec: &Opening,
    rim: &Rim,
    tri: &[Triangle],
    influences: &mut Map,
    touched: &mut Vertices,
) -> Result<()> {
    let mut vid = raw["next_vertex"].as_u64().ok_or("vertex counter")?;
    let mut fid = raw["next_face"].as_u64().ok_or("face counter")?;
    let mut source = BTreeMap::new();
    let mut lip = HashMap::new();
    for &i in &rim.ring {
        lip.insert(i, vid);
        for depth in [0.001, 0.02] {
            touched.insert(mesh.pos.len());
            mesh.pos.push(fit(rim, mesh.pos[i], tri, depth));
            mesh.index.insert(vid, mesh.ids.len());
            mesh.ids.push(vid);
            source.insert(vid, mesh.ids[i]);
            influences.insert(vid, influences[&mesh.ids[i]].clone());
            vid += 1;
        }
    }
    let mut uv = HashMap::new();
    for row in array(&raw["uvs"])? {
        uv.insert(
            (row[0].as_u64(), row[1].as_u64()),
            (number(&row[2])?, number(&row[3])?),
        );
    }
    let mut owner = HashMap::new();
    for (i, face) in mesh.faces.iter().enumerate() {
        for pair in links(face) {
            owner.insert(pair, raw["faces"][i][0].as_u64());
        }
    }
    for (i, j) in links(&rim.ring) {
        let start = mesh.ids[i];
        let end = mesh.ids[j];
        let left = lip[&i];
        let right = lip[&j];
        let face = owner.get(&(i, j)).copied().flatten();
        for quad in [
            [end, start, left, right],
            [right, left, left + 1, right + 1],
        ] {
            rows(&mut raw["faces"])?.push(json!([fid, quad]));
            if uv.contains_key(&(face, Some(start))) && uv.contains_key(&(face, Some(end))) {
                for v in quad {
                    let (u, t) = uv[&(face, Some(*source.get(&v).unwrap_or(&v)))];
                    let add = if v == start || v == end {
                        0.
                    } else if v == left || v == right {
                        0.002
                    } else {
                        0.006
                    };
                    rows(&mut raw["uvs"])?.push(json!([fid, v, u, t + add]));
                }
            }
            fid += 1;
        }
    }
    raw["next_vertex"] = json!(vid);
    raw["next_face"] = json!(fid);
    extend_parts(raw, &source, spec)?;
    let p = rows(&mut raw["parts"])?.last().ok_or("new part")?;
    mesh.parts.insert(text(&p["name"])?.to_owned(), p.clone());
    println!("{}: {} band vertices", spec.0, source.len());
    Ok(())
}
pub fn apply(doc: &mut Value, m: &mut Mesh, specs: &[Opening], adj: &[Vertices]) -> Result<()> {
    let mut w = weights(doc)?.into_iter().collect::<Map>();
    let mut touched = Vertices::new();
    for spec in specs.iter().filter(|s| s.1 .3) {
        let r = frame(m, adj, spec)?;
        let tri = taper(m, spec, &r, adj, &mut w, &mut touched)?;
        if r.band.is_empty() {
            add_band(&mut doc["mesh"], m, spec, &r, &tri, &mut w, &mut touched)?;
        } else {
            let pts = points(m, &r.ring);
            let tree = Nearest::new(&pts);
            for &i in &r.band {
                let j = r.ring[tree.find(m.pos[i]).0];
                w.insert(m.ids[i], w[&m.ids[j]].clone());
            }
            println!("{}: existing band weights copied", spec.0);
        }
    }
    let mut kit = Vertices::new();
    for (name, p) in &m.parts {
        if specs
            .iter()
            .any(|s| s.1 .0 == *name || p["parent"] == s.1 .0)
        {
            kit.extend(m.direct(name)?);
        }
    }
    let ids = kit
        .into_iter()
        .filter(|&i| m.pos[i].x.abs() > 1e-6)
        .collect::<Vec<_>>();
    let pts = points(m, &ids);
    let tree = Nearest::new(&pts);
    let root = roots(m, doc)?;
    let twins = pts
        .iter()
        .map(|&p| tree.find(mirror(p)))
        .collect::<Vec<_>>();
    for (n, &(k, dist)) in twins.iter().enumerate() {
        let i = ids[n];
        let j = ids[k];
        if dist <= 0.0025
            && twins[k].0 == n
            && root[i] == root[j]
            && i != j
            && m.pos[i].x > 0.
            && (touched.contains(&i) || touched.contains(&j))
        {
            w.insert(
                m.ids[j],
                w[&m.ids[i]].iter().map(|(k, v)| (swap(k), *v)).collect(),
            );
        }
    }
    let mut vertices = m.ids.iter().copied().zip(&m.pos).collect::<Vec<_>>();
    vertices.sort_by_key(|v| v.0);
    doc["mesh"]["vertices"] = Value::Array(
        vertices
            .iter()
            .map(|(id, p)| json!([id, p.x, p.y, p.z]))
            .collect(),
    );
    doc["mesh"]["weights"] = Value::Array(
        w.into_iter()
            .map(|(id, set)| {
                let mut pairs = set.into_iter().collect::<Vec<_>>();
                pairs.sort_by(|a, b| b.1.total_cmp(&a.1));
                json!([id, pairs])
            })
            .collect(),
    );
    Ok(())
}
