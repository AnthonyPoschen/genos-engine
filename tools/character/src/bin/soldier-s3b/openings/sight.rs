use super::{
    active, array, bounds, frame, intersect, json, list, part_faces, text, triangles, write,
    BTreeMap, HashMap, Mesh, Opening, Path, Result, Triangle, Value, Vec3, Vertices,
};
struct Tree {
    lo: Vec3,
    hi: Vec3,
    kind: Branch,
}
enum Branch {
    Leaf(Vec<Triangle>),
    Fork(Box<Tree>, Box<Tree>),
}
impl Tree {
    fn build(mut data: Vec<Triangle>) -> Self {
        let (lo, hi) = bounds(&data.iter().flat_map(|t| t.corners).collect::<Vec<_>>());
        let kind = if data.len() <= 12 {
            Branch::Leaf(data)
        } else {
            let axis = (hi - lo).max_position();
            let half = data.len() / 2;
            data.select_nth_unstable_by(half, |a, b| {
                a.corners[0][axis].total_cmp(&b.corners[0][axis])
            });
            let right = data.split_off(half);
            Branch::Fork(Box::new(Self::build(data)), Box::new(Self::build(right)))
        };
        Self { lo, hi, kind }
    }
    fn trace(&self, p: Vec3, d: Vec3, limit: f64, hits: &mut Vec<(f64, usize)>) {
        let mut low = 1e-6_f64;
        let mut high = limit;
        for k in 0..3 {
            if d[k].abs() < 1e-15 {
                if p[k] < self.lo[k] || p[k] > self.hi[k] {
                    return;
                }
                continue;
            }
            let a = (self.lo[k] - p[k]) / d[k];
            let b = (self.hi[k] - p[k]) / d[k];
            low = low.max(a.min(b));
            high = high.min(a.max(b));
            if high < low {
                return;
            }
        }
        match &self.kind {
            Branch::Leaf(data) => {
                for t in data {
                    if let Some(x) = intersect(p, d, t.corners).filter(|&x| x > 1e-6 && x < limit) {
                        hits.push((x, t.owner));
                    }
                }
            }
            Branch::Fork(a, b) => {
                a.trace(p, d, limit, hits);
                b.trace(p, d, limit, hits);
            }
        }
    }
    fn ray(&self, p: Vec3, d: Vec3, limit: f64) -> Vec<usize> {
        let mut hits = vec![];
        self.trace(p, d, limit, &mut hits);
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        hits.into_iter().map(|p| p.1).collect()
    }
}
struct Eye {
    escapes: Vec<Vec<usize>>,
    lines: Vec<Vec<usize>>,
}
pub struct Hits {
    pub name: String,
    garment: String,
    eyes: Vec<Eye>,
}
pub fn sample(mesh: &Mesh, specs: &[Opening], adj: &[Vertices]) -> Result<Vec<Hits>> {
    let mut out = vec![];
    let mut directions = vec![Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z];
    for x in [-1., 1.] {
        for y in [-1., 1.] {
            for z in [-1., 1.] {
                directions.push(Vec3::new(x, y, z).normalize());
            }
        }
    }
    for spec in specs {
        let rim = frame(mesh, adj, spec)?;
        let center = rim.center;
        let axis = rim.axis;
        let tree = |radius| {
            Tree::build(triangles(
                mesh,
                &mesh
                    .faces
                    .iter()
                    .enumerate()
                    .filter_map(|(i, f)| (mesh.pos[f[0]].distance(center) < radius).then_some(i))
                    .collect(),
            ))
        };
        let local = tree(0.45);
        let far = tree(1.45);
        let mut targets = vec![center];
        for fraction in [0.35, 0.7, 0.95] {
            for &i in rim.ring.iter().step_by((rim.ring.len() / 16).max(1)) {
                targets.push(center.lerp(mesh.pos[i], fraction));
            }
        }
        let u = axis
            .cross(if axis.x.abs() < 0.9 { Vec3::X } else { Vec3::Y })
            .normalize();
        let v = axis.cross(u);
        let mut eyes = vec![];
        for dist in [0.08, 0.2, 0.4] {
            for angle in [0_f64, 25., 50., 70.] {
                let turns = if angle == 0. { 1 } else { 12 };
                let tilt = angle.to_radians();
                for k in 0..turns {
                    let phi = std::f64::consts::TAU * f64::from(k) / f64::from(turns);
                    let origin = center
                        + dist
                            * (-axis * tilt.cos() + tilt.sin() * (phi.cos() * u + phi.sin() * v));
                    let lines = targets
                        .iter()
                        .map(|&p| local.ray(origin, (p - origin).normalize(), f64::INFINITY))
                        .filter(|line| !line.is_empty())
                        .collect();
                    let escapes = directions.iter().map(|&d| far.ray(origin, d, 1.)).collect();
                    eyes.push(Eye { escapes, lines });
                }
            }
        }
        out.push(Hits {
            name: spec.0.clone(),
            garment: spec.1 .0.clone(),
            eyes,
        });
    }
    Ok(out)
}
pub struct Outfit {
    pub parts: BTreeMap<String, String>,
    pub hides: BTreeMap<String, Vec<String>>,
    pub configs: Vec<Vec<String>>,
}
impl Outfit {
    pub fn new(doc: &Value) -> Result<Self> {
        let mut configs = vec![vec![]];
        let mut parts = BTreeMap::new();
        let mut hides = BTreeMap::new();
        for slot in array(&doc["mesh"]["slots"])? {
            let option = &slot["options"][active(slot)?];
            let name = text(&slot["name"])?;
            if !list(&option["parts"]).any(|k| k == "body") {
                configs.push(vec![name.to_owned()]);
            }
            for key in list(&option["parts"]) {
                parts.insert(key.to_owned(), name.to_owned());
            }
            hides.insert(
                name.to_owned(),
                list(&option["hides"]).map(str::to_owned).collect(),
            );
        }
        for (a, b) in [
            ("top", "bottom"),
            ("top", "gloves"),
            ("bottom", "boots"),
            ("top", "armour"),
        ] {
            configs.push(vec![a.into(), b.into()]);
        }
        Ok(Self {
            parts,
            hides,
            configs,
        })
    }
    pub fn visible(
        &self,
        mesh: &Mesh,
        hits: &[Hits],
        off: &[String],
        cache: &mut HashMap<String, Vertices>,
    ) -> Result<Vec<(String, Vertices, usize)>> {
        let mut gone = Vertices::new();
        let mut hidden = Vertices::new();
        for (slot, keys) in &self.hides {
            let disabled = off.contains(slot);
            let names = if disabled {
                self.parts
                    .iter()
                    .filter_map(|(k, s)| (s == slot).then_some(k))
                    .collect::<Vec<_>>()
            } else {
                keys.iter().collect()
            };
            for k in names {
                if !cache.contains_key(k) {
                    cache.insert(k.clone(), part_faces(mesh, k)?);
                }
                if disabled {
                    gone.extend(&cache[k]);
                } else {
                    hidden.extend(&cache[k]);
                }
            }
        }
        let mut found = vec![];
        for h in hits {
            if self.parts.get(&h.garment).is_some_and(|s| off.contains(s)) {
                continue;
            }
            let mut bad = Vertices::new();
            let mut count = 0;
            for eye in &h.eyes {
                if eye
                    .escapes
                    .iter()
                    .filter(|ray| ray.iter().all(|i| gone.contains(i) || hidden.contains(i)))
                    .take(4)
                    .count()
                    < 4
                {
                    continue;
                }
                for line in &eye.lines {
                    if let Some(&face) = line.iter().find(|i| !gone.contains(i)) {
                        if hidden.contains(&face) {
                            bad.insert(face);
                            count += 1;
                        }
                    }
                }
            }
            found.push((h.name.clone(), bad, count));
        }
        Ok(found)
    }
}
pub fn check(
    doc: &Value,
    mesh: &Mesh,
    specs: &[Opening],
    adj: &[Vertices],
    out: Option<&Path>,
) -> Result<()> {
    let hits = sample(mesh, specs, adj)?;
    let outfit = Outfit::new(doc)?;
    let mut cache = HashMap::new();
    let mut total = 0;
    let mut report = BTreeMap::<String, Vec<Value>>::new();
    for off in &outfit.configs {
        for (key, faces, count) in outfit.visible(mesh, &hits, off, &mut cache)? {
            if count == 0 {
                continue;
            }
            let label = if off.is_empty() {
                "default".to_string()
            } else {
                off.join("+")
            };
            total += count;
            report
                .entry(key)
                .or_default()
                .push(json!([label, count, faces.len()]));
        }
    }
    for h in &hits {
        let count = h.eyes.iter().map(|e| e.lines.len()).sum::<usize>();
        if let Some(bad) = report.get(&h.name) {
            println!(
                "FAIL {}: {count} lines hit something - {}",
                h.name,
                json!(bad)
            );
        } else {
            println!("PASS {}: {count} lines hit something", h.name);
        }
    }
    if let Some(path) = out {
        write(path, &json!(report))?;
    }
    println!(
        "{total} sight lines meet a hidden face first ({} outfits)",
        outfit.configs.len()
    );
    if total == 0 {
        Ok(())
    } else {
        Err("visible hidden faces".into())
    }
}
