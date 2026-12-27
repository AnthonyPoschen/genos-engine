//! Drape the open collar in radial sections around the tilted neck axis.
use super::{
    fs, load, move_points, number, read, save, BTreeSet, Mesh, Path, Result, Tree, Value, Vec3,
};
use genos_character::{
    document,
    geometry::{mean, Surface},
};
use glam::DVec2 as Point;
use serde_json::json;
use std::{
    collections::BTreeMap,
    f64::consts::{PI, TAU},
    process::Command,
};
const HALF: f64 = 0.0008;
const COUNT: usize = 72;

fn skin(mesh: &Mesh) -> Result<BTreeSet<usize>> {
    let mut ids = mesh.tree("body")?;
    for name in ["eyeball_l", "eyeball_r"] {
        for i in mesh.direct(name)? {
            ids.remove(&i);
        }
    }
    Ok(ids)
}
fn faces(mesh: &Mesh, ids: &BTreeSet<usize>, low: f64) -> Vec<Vec<usize>> {
    mesh.faces
        .iter()
        .filter(|face| face.iter().all(|i| ids.contains(i) && mesh.pos[*i].y > low))
        .cloned()
        .collect()
}
fn neckline(file: &Path) -> Result<()> {
    let mut mesh = load(file)?;
    let blouse = mesh.tree("blouse")?;
    let hem = mesh.tree("hem_collar")?;
    let body = Samples::new(&mesh, &faces(&mesh, &skin(&mesh)?, 0.))?;
    let mut shifts = BTreeMap::new();
    let mut links = vec![BTreeSet::new(); mesh.pos.len()];
    for face in faces(&mesh, &blouse, 0.) {
        for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
            links[a].insert(b);
            links[b].insert(a);
        }
    }
    let mut before = BTreeMap::new();
    for &i in blouse.difference(&hem) {
        let point = mesh.pos[i];
        if point.y <= 1.40 || point.x.abs() >= 0.22 {
            continue;
        }
        let (dist, closest) = body.distance(point);
        let target = 0.0055 + 0.002 * ((1.525 - point.y) / 0.08).clamp(0., 1.);
        let fade = ((point.y - 1.40) / 0.06).clamp(0., 1.);
        shifts.insert(
            i,
            (closest - point) * ((dist - target).max(0.) * fade / dist.max(1e-9)),
        );
        before.insert(i, dist);
    }
    for _ in 0..6 {
        let previous = shifts.clone();
        for (&i, v) in &mut shifts {
            let count = links[i].difference(&hem).count();
            let mut values = links[i].iter().filter_map(|j| previous.get(j)).peekable();
            if values.peek().is_some() {
                *v = v.midpoint(values.sum::<Vec3>() / number(count));
            }
        }
    }
    let tree = Tree::new(&mesh, shifts.keys().copied());
    for i in hem {
        let id = tree
            .nearest(mesh.pos[i], 1)
            .first()
            .ok_or("empty neckline")?
            .1;
        shifts.insert(i, shifts[&id]);
    }
    for (&i, &offset) in &shifts {
        mesh.pos[i] += offset;
    }
    let mut prior = vec![];
    let mut after = vec![];
    let mut min = f64::INFINITY;
    for (i, d) in before {
        let point = mesh.pos[i];
        let dist = body.distance(point).0;
        min = min.min(dist);
        if point.y > 1.50 {
            prior.push(d);
            after.push(dist);
        }
    }
    let median = |mut values: Vec<f64>| {
        values.sort_by(f64::total_cmp);
        let n = values.len();
        if n == 0 {
            f64::NAN
        } else {
            500. * (values[n / 2] + values[(n - 1) / 2])
        }
    };
    let max = shifts.values().map(|p| p.length()).fold(0., f64::max);
    println!(
        "neckline moved {} vertices, median {:.1} to {:.1} mm, minimum {:.1} mm, max move {:.1} mm",
        shifts.len(),
        median(prior),
        median(after),
        min * 1000.,
        max * 1000.
    );
    let mut doc = read(file)?;
    move_points(&mut doc, &mesh.pos)?;
    save(file, &doc)
}
fn boundary(mesh: &Mesh, faces: &[Vec<usize>]) -> Result<Vec<Vec3>> {
    let mut edges = BTreeMap::new();
    for face in faces {
        for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
            *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    }
    let mut links = BTreeMap::new();
    for ((a, b), count) in edges {
        if count == 1 {
            links.entry(a).or_insert_with(Vec::new).push(b);
            links.entry(b).or_insert_with(Vec::new).push(a);
        }
    }
    let mut best = vec![];
    while let Some((&i, _)) = links.first_key_value() {
        let mut pending = vec![i];
        let mut ring = vec![];
        while let Some(j) = pending.pop() {
            if let Some(next) = links.remove(&j) {
                ring.push(mesh.pos[j]);
                pending.extend(next);
            }
        }
        if mean(&ring).y > 1.45 && ring.len() > best.len() {
            best = ring;
        }
    }
    if best.is_empty() {
        return Err("missing blouse neckline boundary".into());
    }
    println!("neckline ring {}", best.len());
    Ok(best)
}
struct Section {
    origin: Vec3,
    up: Vec3,
    dir: Vec3,
    angle: f64,
    base: Point,
    stand: [Point; 4],
}
impl Section {
    fn world(&self, p: Point) -> Vec3 {
        self.origin + p.x * self.dir + p.y * self.up
    }
    fn fit(&mut self, neck: &Surface, helmet: &Samples) {
        let front = if self.angle.abs() < PI / 2. {
            (self.angle / 2.).cos().powi(2)
        } else {
            0.
        };
        let mut height = 0.020 - 0.008 * front;
        for _ in 0..12 {
            self.stand[0] = self.base - Point::new(0.0015, 0.004);
            for j in 1..4 {
                let h = self.base.y + height * number(j) / 3.;
                let hit = neck.ray(self.origin + h * self.up, self.dir);
                let mut radius = if hit > 0.3 { self.base.x } else { hit } + 0.0045 + HALF;
                if j == 1 {
                    radius = radius.max(self.base.x - 0.0035);
                }
                self.stand[j] = Point::new(radius, h);
            }
            let top = self.world(self.stand[3] + Point::new(0.003, 0.0025));
            if helmet.distance(top).0 >= 0.005 || height <= 0.004 {
                break;
            }
            height *= 0.85;
        }
    }
    fn path(&self, blouse: &Surface) -> Vec<(Point, f64)> {
        let mut points = vec![self.stand[3] + Point::new(0.0022, 0.0025)];
        points.extend(self.stand[1..].iter().rev().map(|&p| p + Point::X * HALF));
        let origin = self.origin + (self.base.y - 0.06) * self.up;
        for i in 0..78 {
            let (sine, cosine) = (4. + 1.5 * f64::from(i)).to_radians().sin_cos();
            let ray = cosine * self.up + sine * self.dir;
            let hit = blouse.ray(origin, ray);
            if hit > 0.35 {
                continue;
            }
            let offset = origin + ray * hit - self.origin;
            let p = Point::new(offset.dot(self.dir), offset.dot(self.up));
            if p.x >= self.base.x - 0.002 && p.y <= self.base.y + 0.003 && points.last() != Some(&p)
            {
                points.push(p);
            }
        }
        let mut path = vec![(points[0], 0.)];
        for i in 1..points.len() {
            let tangent =
                (points[(i + 1).min(points.len() - 1)] - points[i - 1]).normalize_or_zero();
            let point = points[i] + tangent.perp() * (0.0035 + HALF);
            path.push((point, path[i - 1].1 + point.distance(path[i - 1].0)));
        }
        path
    }
    fn fall(&self, blouse: &Surface, carrier: &Samples) -> [Vec3; 5] {
        let section = self.path(blouse);
        let angle = self.angle.to_degrees().abs();
        let mut length = if angle < 31. {
            0.055 - 0.01375 * ((31. - angle) / 4.).powi(2)
        } else if angle < 70. {
            0.040 + 0.015 * ((70. - angle) / 39.).powi(2)
        } else {
            0.040 - 0.004 * ((angle - 70.) / 60.).min(1.)
        };
        let spread = 0.005 * (1. - (angle - 31.).abs() / 18.).max(0.);
        let mut points = [Vec3::ZERO; 5];
        for _ in 0..10 {
            for (j, p) in points.iter_mut().enumerate() {
                let fraction = number(j) / 4.;
                let arc = length * fraction;
                let next = section
                    .partition_point(|v| v.1 < arc)
                    .clamp(1, section.len() - 1);
                let (a, lo) = section[next - 1];
                let (b, hi) = section[next];
                *p = self.world(
                    a.lerp(b, ((arc - lo) / (hi - lo)).clamp(0., 1.))
                        + Point::X * spread * fraction.powi(2),
                );
            }
            if length < 0.016 || points[1..].iter().all(|&p| carrier.distance(p).0 >= 0.008) {
                break;
            }
            length *= 0.88;
        }
        points
    }
}
fn sections(mesh: &Mesh, body: &BTreeSet<usize>) -> Result<Vec<[Vec3; 9]>> {
    let mut cloth = mesh.tree("blouse")?;
    for i in mesh.tree("hem_collar")? {
        cloth.remove(&i);
    }
    let ring = boundary(mesh, &faces(mesh, &cloth, 0.))?;
    let origin = mean(&ring);
    let (sine, cosine) = 12_f64.to_radians().sin_cos();
    let up = Vec3::new(0., cosine, sine);
    let forward = Vec3::X.cross(up);
    let mut bases = vec![];
    for p in ring {
        let local = p - origin;
        let angle = local.x.atan2(local.dot(forward));
        let height = local.dot(up);
        let base = Point::new((local - height * up).length(), height);
        for offset in [-TAU, 0., TAU] {
            bases.push((angle + offset, base));
        }
    }
    bases.sort_by(|a, b| a.0.total_cmp(&b.0));
    let neck = Surface::new(mesh, faces(mesh, body, 1.40));
    let blouse = Surface::new(mesh, faces(mesh, &cloth, 1.36));
    let carrier = Samples::new(mesh, &mesh.part_faces("armour")?.0)?;
    let mut chin = vec![];
    for name in ["chin_cup", "chin_strap", "chin_buckle"] {
        if mesh.parts.contains_key(name) {
            chin.extend(mesh.part_faces(name)?.0);
        }
    }
    let helmet = Samples::new(mesh, &chin)?;
    let mut result = vec![];
    let open = 27_f64.to_radians();
    for i in 0..COUNT {
        let angle =
            (open + (TAU - 2. * open) * number(i) / number(COUNT - 1) + PI).rem_euclid(TAU) - PI;
        let k = bases.partition_point(|v| v.0 < angle);
        let (lo, a) = bases[k - 1];
        let (hi, b) = bases[k];
        let base = a.lerp(b, (angle - lo) / (hi - lo));
        let dir = angle.sin() * Vec3::X + angle.cos() * forward;
        let mut section = Section {
            origin,
            up,
            dir,
            angle,
            base,
            stand: [Point::ZERO; 4],
        };
        section.fit(&neck, &helmet);
        result.push(section);
    }
    for _ in 0..2 {
        let rows: Vec<_> = result.iter().map(|s| s.stand).collect();
        for (i, s) in result.iter_mut().enumerate() {
            for j in 0..4 {
                s.stand[j] = 0.5 * rows[i][j]
                    + 0.25 * (rows[i.saturating_sub(1)][j] + rows[(i + 1).min(COUNT - 1)][j]);
            }
        }
    }
    let falls: Vec<_> = result.iter().map(|s| s.fall(&blouse, &carrier)).collect();
    Ok(result
        .iter()
        .enumerate()
        .map(|(i, s)| {
            std::array::from_fn(|k| {
                if k < 4 {
                    return s.world(s.stand[k]);
                }
                let j = k - 4;
                0.6 * falls[i][j]
                    + 0.2 * (falls[i.saturating_sub(1)][j] + falls[(i + 1).min(COUNT - 1)][j])
            })
        })
        .collect())
}
fn shell(mesh: &Mesh, mut doc: Value) -> Result<Value> {
    let body = skin(mesh)?;
    let rings = sections(mesh, &body)?;
    let mut vertices = vec![];
    let mut sides: Vec<[usize; 4]> = vec![];
    let row = 18;
    for (i, mid) in rings.iter().enumerate() {
        let prev = &rings[i.saturating_sub(1)];
        let next = &rings[(i + 1).min(COUNT - 1)];
        let mut inner = vec![];
        for k in 0_usize..9 {
            let tangent = mid[(k + 1).min(8)] - mid[k.saturating_sub(1)];
            let thick = (next[k] - prev[k]).cross(tangent).normalize_or_zero() * HALF;
            vertices.push(mid[k] + thick);
            inner.push(mid[k] - thick);
        }
        vertices.extend(inner.into_iter().rev());
        if i + 1 < COUNT {
            for k in 0..row {
                let start = i * row + k;
                let end = i * row + (k + 1) % row;
                sides.push([start, start + row, end + row, end]);
            }
        }
    }
    for i in [0, COUNT - 1] {
        for k in 0..8 {
            let mut face = [k, k + 1, row - 2 - k, row - 1 - k].map(|j| i * row + j);
            if i == 0 {
                face.reverse();
            }
            sides.push(face);
        }
    }
    let volume = sides
        .iter()
        .map(|f| {
            let [a, b, c, d] = f.map(|i| vertices[i]);
            a.dot(b.cross(c) + c.cross(d)) / 6.
        })
        .sum::<f64>();
    if volume < 0. {
        for face in &mut sides {
            face.reverse();
        }
    }
    let tree = Tree::new(mesh, body.into_iter().filter(|&i| mesh.pos[i].y > 1.35));
    let weights: BTreeMap<u64, Value> =
        serde_json::from_value::<Vec<_>>(doc["mesh"]["weights"].take())?
            .into_iter()
            .collect();
    let mut rows = vec![];
    for (i, &p) in vertices.iter().enumerate() {
        let id = tree.nearest(p, 1).first().ok_or("no skin")?.1;
        rows.push(json!([i + 1, weights[&mesh.ids[id]]]));
    }
    doc["key"] = Value::Null;
    for key in ["sockets", "clip_sets", "actions"] {
        doc[key] = json!([]);
    }
    let model = &mut doc["mesh"];
    for key in "uvs objects correctives seams parts part_seams saved_selections slots references mask checkpoints regions feature_lines clips".split_whitespace(){model[key]=json!([]);}
    for key in ["subject", "multires", "current_checkpoint"] {
        model[key] = Value::Null;
    }
    model["selection"] = json!({"mode":"vertex","vertices":[],"edges":[],"faces":[]});
    model["groups"] = json!({"list":[]});
    model["vertices"] = Value::Array(
        vertices
            .iter()
            .enumerate()
            .map(|(i, p)| json!([i + 1, p.x, p.y, p.z]))
            .collect(),
    );
    model["faces"] = Value::Array(
        sides
            .iter()
            .enumerate()
            .map(|(i, f)| json!([i + 1, f.map(|v| v + 1)]))
            .collect(),
    );
    model["weights"] = Value::Array(rows);
    model["next_vertex"] = json!(vertices.len() + 1);
    model["next_face"] = json!(sides.len() + 1);
    println!(
        "collar {} vertices, {} faces, volume {:.1} cm3",
        vertices.len(),
        sides.len(),
        volume.abs() * 1e6
    );
    Ok(doc)
}
fn seat(native: &Path, file: &Path) -> Result<()> {
    let replies = document::batch(
        native,
        &[
            json!({"command":"set_active","slot":"top","option":"blouse"}),
            json!({"command":"layer_check","reach":0.05,"poses":"rest"}),
        ],
        None,
    )?;
    let mut bad = BTreeMap::new();
    for pair in replies[1]["pairs"].as_array().ok_or("layer pairs")? {
        if pair["inner"] != "blouse" || pair["outer"] != "armour" {
            continue;
        }
        for id in pair["rest"]["sample"].as_array().into_iter().flatten() {
            bad.insert(
                id.as_u64().ok_or("vertex")?,
                pair["rest"]["max_depth"].as_f64().ok_or("depth")?,
            );
        }
    }
    if bad.is_empty() {
        println!("seat 0 vertices");
        return Ok(());
    }
    document::execute(native, &json!({"command":"save","path":file}), None)?;
    let mesh = load(file)?;
    let surface = Samples::new(&mesh, &faces(&mesh, &skin(&mesh)?, 0.))?;
    let tree = Tree::new(&mesh, mesh.tree("blouse")?);
    for (id, depth) in bad.clone() {
        let mut p = mesh.pos[mesh.index[&id]];
        p.x = -p.x;
        bad.entry(mesh.ids[tree.nearest(p, 1)[0].1])
            .or_insert(depth);
    }
    println!("seat {} vertices", bad.len());
    let mut doc = read(file)?;
    let corrective = doc["mesh"]["correctives"]
        .as_array_mut()
        .ok_or("correctives")?
        .iter_mut()
        .find(|c| c["name"] == "blouse_under_vest")
        .ok_or("missing blouse corrective")?;
    let mut deltas = BTreeMap::new();
    for (id, x, y, z) in
        serde_json::from_value::<Vec<(u64, f64, f64, f64)>>(corrective["deltas"].take())?
    {
        deltas.insert(id, Vec3::new(x, y, z));
    }
    for (id, depth) in bad {
        let delta = deltas.entry(id).or_default();
        let p = mesh.pos[mesh.index[&id]] + *delta;
        *delta += (surface.distance(p).1 - p).normalize_or_zero() * (depth + 0.001);
    }
    corrective["deltas"] = Value::Array(
        deltas
            .into_iter()
            .map(|(id, p)| json!([id, p.x, p.y, p.z]))
            .collect(),
    );
    save(file, &doc)?;
    document::execute(file, &json!({"command":"save","path":native}), None)?;
    Ok(())
}
pub fn build(doc: &Path, out: &Path, work: &Path) -> Result<()> {
    fs::create_dir_all(work)?;
    let dir = tempfile::tempdir_in(work.canonicalize()?)?;
    let native = dir
        .path()
        .join(out.file_name().ok_or("missing output name")?);
    let file = native.with_extension("json");
    let source = dir.path().join("collar_shell.json");
    let tool = std::env::current_exe()?.with_file_name("soldier-tops-fit");
    fs::copy(doc, &native)?;
    let export = json!({"command":"save","path":file});
    document::execute(&native, &export, None)?;
    let mesh = load(&file)?;
    let ids: Vec<_> = mesh
        .tree("collar")?
        .into_iter()
        .map(|i| mesh.ids[i])
        .collect();
    document::batch(
        &native,
        &[
            json!({"command":"select","by":"ids","vertices":ids}),
            json!({"command":"select_delete"}),
            json!({"command":"remove_part","name":"collar"}),
            export.clone(),
        ],
        None,
    )?;
    neckline(&file)?;
    if !Command::new(&tool)
        .arg("press")
        .arg(&file)
        .status()?
        .success()
    {
        return Err("blouse press failed".into());
    }
    let mut doc = read(&file)?;
    save(&source, &shell(&load(&file)?, doc.clone())?)?;
    for (key, rows) in [("next_vertex", "vertices"), ("next_face", "faces")] {
        let max = doc["mesh"][rows]
            .as_array()
            .ok_or("mesh rows")?
            .iter()
            .filter_map(|v| v[0].as_u64())
            .max()
            .ok_or("empty mesh")?;
        doc["mesh"][key] = json!(doc["mesh"][key].as_u64().unwrap_or_default().max(max + 1));
    }
    save(&file, &doc)?;
    let reply = document::batch(
        &file,
        &[
            json!({"command":"import_document","path":source,"part":"collar","parent":"blouse"}),
            json!({"command":"set_part_material","name":"collar","material":"ocp_fabric"}),
            json!({"command":"save","path":native}),
        ],
        None,
    )?;
    println!(
        "import {} unweighted {}",
        reply[0]["part"], reply[0]["unweighted"]
    );
    document::execute(&native, &export, None)?;
    if !Command::new(tool)
        .arg("refit")
        .arg(&native)
        .arg(&file)
        .status()?
        .success()
    {
        return Err("blouse refit failed".into());
    }
    seat(&native, &file)?;
    fs::copy(native, out)?;
    println!("out {}", out.display());
    Ok(())
}

// Match the 4 mm sampling grid used to tune the blouse and neck clearances.
// Using a continuous nearest point here changes the drape and vest contact.
struct Samples(Tree);
impl Samples {
    fn new(mesh: &Mesh, faces: &[Vec<usize>]) -> Result<Self> {
        use num_traits::ToPrimitive;
        let mut points = vec![];
        for face in super::tris(faces) {
            let [origin, end, third] = face.map(|i| mesh.pos[i]);
            let length = origin
                .distance(end)
                .max(origin.distance(third))
                .max(end.distance(third));
            let steps = (length / 0.004)
                .ceil()
                .to_usize()
                .ok_or("invalid sample count")?
                .max(1);
            for i in 0..=steps {
                for j in 0..=steps - i {
                    let pos = origin
                        + number(i) / number(steps) * (end - origin)
                        + number(j) / number(steps) * (third - origin);
                    points.push((points.len(), pos));
                }
            }
        }
        let mut tree = Tree::from_points(points);
        for (i, pair) in tree.0.iter_mut().enumerate() {
            pair.0 = i;
        }
        Ok(Self(tree))
    }
    fn distance(&self, p: Vec3) -> (f64, Vec3) {
        self.0
            .nearest(p, 1)
            .first()
            .map_or((f64::INFINITY, p), |&(d, i)| (d.sqrt(), self.0 .0[i].1))
    }
}
