use super::{
    array, json, load, mirror, part, read, roots, sorted, swap, weights, Config, HashMap, Mesh,
    Nearest, Path, Result, Value, Vertices, Weights, FINGERS,
};
pub struct Fit<'a> {
    pub cfg: &'a Config,
    pub doc: Value,
    pub m: Mesh,
    pub w: Vec<Weights>,
    pub rigid: Vertices,
    pub body: Vertices,
    pub skin: Vec<usize>,
    pub near: Vec<usize>,
    finger: Vec<Option<(&'static str, &'static str)>>,
    opposite: Vec<Option<&'static str>>,
    pairs: Vec<(usize, usize)>,
    lonely: usize,
}
pub fn normalized(w: &Weights, n: usize) -> Vec<(String, f64)> {
    let mut sorted = w
        .iter()
        .filter(|(_, x)| **x > 1e-9)
        .map(|(k, v)| (k.clone(), *v))
        .collect::<Vec<_>>();
    sorted.sort_by(|a, b| b.1.total_cmp(&a.1));
    sorted.truncate(n);
    let sum = sorted.iter().map(|p| p.1).sum::<f64>();
    for pair in &mut sorted {
        pair.1 /= sum;
    }
    sorted
}
pub fn norm(w: &Weights) -> Weights {
    normalized(w, 4).into_iter().collect()
}
pub fn blend(a: &Weights, b: &Weights, t: f64) -> Weights {
    a.keys()
        .chain(b.keys())
        .map(|k| {
            (
                k.clone(),
                a.get(k).unwrap_or(&0.) * (1. - t) + b.get(k).unwrap_or(&0.) * t,
            )
        })
        .collect()
}
fn flip(w: &Weights) -> Weights {
    w.iter().map(|(k, x)| (swap(k), *x)).collect()
}
fn gap(a: &Weights, b: &Weights) -> f64 {
    let other = flip(b);
    a.keys()
        .chain(other.keys())
        .map(|k| (a.get(k).unwrap_or(&0.) - other.get(k).unwrap_or(&0.)).abs())
        .fold(0., f64::max)
}
fn symmetric(w: &Weights) -> Weights {
    let mut mixed = blend(w, &flip(w), 0.5);
    while mixed.len() > 4 {
        let Some((key, _)) = mixed.iter().min_by(|a, b| a.1.total_cmp(b.1)) else {
            break;
        };
        let key = key.clone();
        mixed.remove(&swap(&key));
        mixed.remove(&key);
    }
    norm(&mixed)
}
impl<'a> Fit<'a> {
    pub fn new(cfg: &'a Config, path: &Path) -> Result<Self> {
        let doc = read(path)?;
        let m = load(path)?;
        let mut w = vec![Weights::new(); m.ids.len()];
        for (id, x) in weights(&doc)? {
            w[m.index[&id]] = x;
        }
        let mut rigid = Vertices::new();
        for (p, _, desc) in &cfg.locks {
            rigid.extend(part(&m, p, *desc)?);
        }
        let body = m.tree("body")?;
        let mut skin = body.clone();
        for key in ["eyeball_l", "eyeball_r"] {
            for i in m.direct(key)? {
                skin.remove(&i);
            }
        }
        let skin = sorted(&m, &skin)
            .iter()
            .map(|id| m.index[id])
            .collect::<Vec<_>>();
        let pts = skin.iter().map(|&i| m.pos[i]).collect::<Vec<_>>();
        let tree = Nearest::new(&pts);
        let near = m
            .pos
            .iter()
            .map(|&p| skin[tree.find(p).0])
            .collect::<Vec<_>>();
        let mut finger = vec![None; m.ids.len()];
        let mut opposite = vec![None; m.ids.len()];
        for (side, other) in [("l", "_r"), ("r", "_l")] {
            for digit in FINGERS {
                let key = format!("hand_{side}_{digit}");
                if m.parts.contains_key(&key) {
                    for i in m.direct(&key)? {
                        finger[i] = Some((side, digit));
                    }
                }
            }
            for key in ["arm", "hand", "leg"] {
                for i in m.tree(&format!("{key}_{side}"))? {
                    opposite[i] = Some(other);
                }
            }
        }
        if m.parts.contains_key("feet") {
            for i in m.direct("feet")? {
                opposite[i] = Some(if m.pos[i].x > 0. { "_r" } else { "_l" });
            }
        }
        for i in 0..m.ids.len() {
            if !body.contains(&i) {
                finger[i] = finger[near[i]];
                opposite[i] = opposite[near[i]];
            }
        }
        let root = roots(&m, &doc)?;
        let kit = (0..m.ids.len())
            .filter(|i| !body.contains(i) && m.pos[*i].x.abs() > 1e-6)
            .collect::<Vec<_>>();
        let points = kit.iter().map(|&i| m.pos[i]).collect::<Vec<_>>();
        let tree = Nearest::new(&points);
        let matches = points
            .iter()
            .map(|&p| tree.find(mirror(p)))
            .collect::<Vec<_>>();
        let mut pairs = vec![];
        let mut lonely = 0;
        for (n, &(k, d)) in matches.iter().enumerate() {
            let i = kit[n];
            let j = kit[k];
            if d > cfg.twin_tol || root[i] != root[j] || matches[k].0 != n {
                lonely += 1;
            } else if i == j || m.pos[i].x > 0. {
                pairs.push((i, j));
            }
        }
        Ok(Self {
            cfg,
            doc,
            m,
            w,
            rigid,
            body,
            skin,
            near,
            finger,
            opposite,
            pairs,
            lonely,
        })
    }
    fn same(&self, i: usize, j: usize) -> bool {
        self.finger[i].map(|p| p.1) == self.finger[j].map(|p| p.1)
    }
    fn filter(&mut self) -> Result<usize> {
        let gloves = self.m.tree("gloves")?;
        let mut straps = HashMap::new();
        for (key, bones) in
            std::iter::once((&self.cfg.carrier.0, &self.cfg.carrier.1)).chain(&self.cfg.straps)
        {
            for i in self.m.tree(key)? {
                straps.insert(i, bones);
            }
        }
        let mut changed = 0;
        for (i, old) in self.w.iter_mut().enumerate() {
            if self.body.contains(&i) || self.rigid.contains(&i) || old.is_empty() {
                continue;
            }
            let mut w = old.clone();
            if let Some((side, digit)) = self.finger[i].filter(|_| gloves.contains(&i)) {
                let hand = format!("hand_{side}");
                w.retain(|k, _| *k == hand || (1..=3).any(|n| *k == format!("{digit}_{n}_{side}")));
                if w.is_empty() {
                    w.insert(hand, 1.);
                }
            }
            if let Some(suffix) = self.opposite[i] {
                if w.keys().any(|k| !k.ends_with(suffix)) {
                    w.retain(|k, _| !k.ends_with(suffix));
                }
            }
            if let Some(bones) = straps.get(&i) {
                w.retain(|k, _| bones.contains(k));
                if w.is_empty() {
                    w.insert(bones[0].clone(), 1.);
                }
            }
            let new = norm(&w);
            if *old != new {
                *old = new;
                changed += 1;
            }
        }
        Ok(changed)
    }
    pub fn adjust(&mut self, rim: f64, torso: bool, bend: &str) -> Result<()> {
        let changed = self.filter()?;
        self.carrier(rim)?;
        let mut worst = 0_f64;
        for &(i, j) in &self.pairs {
            worst = worst.max(gap(&self.w[i], &self.w[j]));
            if i == j {
                self.w[i] = symmetric(&self.w[i]);
            } else if self.same(i, j) {
                self.w[j] = flip(&self.w[i]);
            }
        }
        let footprint = self.footprints(torso, bend)?;
        for (&i, (bone, share)) in &footprint {
            let w = &mut self.w[i];
            let mut moved = 0.;
            for (key, x) in w.iter_mut() {
                if !torso || bone != "chest" || self.cfg.torso_below.contains(key) {
                    moved += *x * share;
                    *x *= 1. - share;
                }
            }
            *w.entry(bone.clone()).or_default() += if torso && bone == "chest" {
                moved
            } else {
                *share
            };
            *w = norm(w);
        }
        println!(
            "footprints: {} vertices under rigid kit ({} skin)",
            footprint.len(),
            footprint.keys().filter(|i| self.body.contains(i)).count()
        );
        self.waist()?;
        let mut again = 0;
        let empty = (String::new(), 0.);
        for &(i, j) in &self.pairs {
            let a = footprint.get(&i).unwrap_or(&empty);
            let b = footprint.get(&j).unwrap_or(&empty);
            if i == j {
                self.w[i] = symmetric(&self.w[i]);
            } else if ((a.1 - b.1).abs() < 0.05 || (!a.0.is_empty() && !b.0.is_empty()))
                && (a.0.is_empty() || swap(&a.0) == b.0 || a.0 == b.0)
                && self.same(i, j)
            {
                self.w[j] = flip(&self.w[i]);
                again += 1;
            }
        }
        let mut ids = weights(&self.doc)?
            .into_iter()
            .map(|p| p.0)
            .collect::<Vec<_>>();
        ids.sort_unstable();
        self.doc["mesh"]["weights"] = Value::Array(
            ids.iter()
                .map(|id| json!([id, normalized(&self.w[self.m.index[id]], 4)]))
                .collect(),
        );
        println!("mirror again: {again} twin pairs\nrules: {changed} kit vertices changed; {} twin pairs (worst weight gap {worst:.3} before the mirror), {} kit vertices with no twin",self.pairs.len(),self.lonely);
        Ok(())
    }
    fn constraints(&self, mut line: impl FnMut(bool, String)) -> Result<()> {
        let n = self.w.iter().filter(|w| !w.is_empty()).count();
        line(
            n == self.w.len(),
            format!("weighted: {n} of {} vertices", self.w.len()),
        );
        let most = self.w.iter().map(Weights::len).max().unwrap_or_default();
        let off = self
            .w
            .iter()
            .map(|w| (w.values().sum::<f64>() - 1.).abs())
            .fold(0., f64::max);
        line(
            most <= 4 && off < 1e-6,
            format!("influences: at most {most}, sums off by at most {off:.1e}"),
        );
        let mut bad = vec![];
        for (p, b, desc) in &self.cfg.locks {
            if part(&self.m, p, *desc)?
                .iter()
                .any(|&i| self.w[i] != Weights::from([(b.clone(), 1.)]))
            {
                bad.push(p);
            }
        }
        line(
            bad.is_empty(),
            format!("rigid: {} parts, violations {bad:?}", self.cfg.locks.len()),
        );
        Ok(())
    }
    pub fn report(&self) -> Result<()> {
        let mut ok = true;
        let mut line = |good: bool, msg: String| {
            ok &= good;
            println!("{} {msg}", if good { "PASS" } else { "FAIL" });
        };
        self.constraints(&mut line)?;
        let foot = self.footprints(false, "1.06,1.16")?;
        for (key, bones) in &self.cfg.straps {
            let stray = self
                .m
                .tree(key)?
                .iter()
                .filter(|&&i| {
                    !foot.contains_key(&i) && self.w[i].keys().any(|b| !bones.contains(b))
                })
                .count();
            line(stray == 0, format!("strap {key}: {stray} stray"));
        }
        let cross = self
            .m
            .tree("gloves")?
            .iter()
            .filter(|&&i| {
                self.finger[i].is_some_and(|(_, digit)| {
                    self.w[i].keys().any(|k| {
                        k.split('_')
                            .next()
                            .is_some_and(|p| FINGERS.contains(&p) && p != digit)
                    })
                })
            })
            .count();
        line(cross == 0, format!("gloves: {cross} wrong fingers"));
        let side = self
            .w
            .iter()
            .enumerate()
            .filter(|(i, w)| {
                !self.body.contains(i)
                    && self.opposite[*i].is_some_and(|s| w.keys().any(|k| k.ends_with(s)))
            })
            .count();
        line(side == 0, format!("limb side: {side} wrong sides"));
        let mut worst = 0_f64;
        let mut one = 0;
        let mut matched = 0;
        for &(i, j) in &self.pairs {
            if !self.same(i, j) {
                continue;
            }
            if foot.get(&i).cloned() != foot.get(&j).map(|(k, x)| (swap(k), *x)) {
                one += 1;
                continue;
            }
            worst = worst.max(gap(&self.w[i], &self.w[j]));
            matched += 1;
        }
        line(
            worst < 1e-3,
            format!(
                "mirror: {matched} twin pairs, worst {worst:.1e}; {} unpaired, {one} one-sided",
                self.lonely
            ),
        );
        let sockets = array(&self.doc["sockets"])?;
        line(
            sockets
                .iter()
                .all(|s| s["bone"].as_str().is_some_and(|n| !n.is_empty()))
                && ["weapon", "holster", "back", "helmet", "eyewear"]
                    .iter()
                    .all(|key| sockets.iter().any(|s| s["name"] == *key)),
            format!(
                "sockets: {}",
                sockets
                    .iter()
                    .map(|s| format!("{}->{}", s["name"], s["bone"]))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
        if ok {
            println!("report: PASS");
            Ok(())
        } else {
            Err("report: FAIL".into())
        }
    }
}
