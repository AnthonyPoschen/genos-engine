use super::rules::{blend, norm, normalized, Fit};
use super::{array, bounds, part, smooth, text, BTreeMap, Nearest, Result, Vec3, Weights};
fn sum(w: &Weights, keys: &[&str]) -> f64 {
    w.iter()
        .filter(|(k, _)| keys.iter().any(|p| k.starts_with(p)))
        .map(|(_, x)| x)
        .sum()
}
fn bend_factor(pos: Vec3, kit: &[Vec3], bend: &str, reach: f64) -> Result<f64> {
    if bend == "none" {
        return Ok(1.);
    }
    let (lo, hi) = bend.split_once(',').ok_or("bend requires two values")?;
    let hi = hi.parse::<f64>()?;
    if lo == "edge" {
        let bottom = kit
            .iter()
            .filter(|p| (pos.x - reach..pos.x + reach).contains(&p.x))
            .map(|p| p.y)
            .reduce(f64::min)
            .unwrap_or_else(|| bounds(kit).0.y);
        Ok(smooth(bottom - hi, bottom, pos.y))
    } else {
        Ok(smooth(lo.parse()?, hi, pos.y))
    }
}
impl Fit<'_> {
    fn order(&self) -> Result<Vec<i64>> {
        let mut order = vec![i64::MAX; self.m.ids.len()];
        for slot in array(&self.doc["mesh"]["slots"])? {
            let options = array(&slot["options"])?;
            let key = slot.get("active").unwrap_or(&slot["default"]);
            let opt = options
                .iter()
                .find(|o| o["name"] == *key)
                .or(options.first())
                .ok_or("no options")?;
            let level = slot["order"].as_i64().ok_or("order")?;
            for p in opt["parts"].as_array().into_iter().flatten() {
                for i in self.m.tree(text(p)?)? {
                    order[i] = order[i].min(level);
                }
            }
        }
        Ok(order)
    }
    pub fn footprints(&self, torso: bool, bend: &str) -> Result<BTreeMap<usize, (String, f64)>> {
        let cfg = self.cfg;
        let mesh = &self.m;
        let order = self.order()?;
        let mut free = vec![];
        let mut keep = vec![1.; mesh.ids.len()];
        let eye = ["eyeball_l", "eyeball_r"]
            .into_iter()
            .map(|key| part(mesh, key, false))
            .collect::<Result<Vec<_>>>()?;
        for (i, &level) in order.iter().enumerate() {
            if level != i64::MAX && !self.rigid.contains(&i) && eye.iter().all(|e| !e.contains(&i))
            {
                free.push(i);
            }
        }
        if !torso {
            for &i in &self.skin {
                keep[i] = 1.
                    - smooth(
                        cfg.arm_fade[0],
                        cfg.arm_fade[1],
                        sum(&self.w[i], &["upper_arm", "clavicle", "forearm"]),
                    );
            }
        }
        let carrier = mesh.tree(&cfg.carrier.0)?;
        let mut out = BTreeMap::new();
        for (key, bone, desc) in &cfg.locks {
            let ids = part(mesh, key, *desc)?;
            let top = ids
                .iter()
                .map(|&i| if order[i] == i64::MAX { 99 } else { order[i] })
                .min()
                .ok_or("empty lock")?;
            let segment = match bone.as_str() {
                "head" => mesh.tree("head")?,
                "thigh_l" => mesh.tree("leg_l")?,
                "thigh_r" => mesh.tree("leg_r")?,
                _ => part(mesh, "body", false)?,
            };
            let points = ids.iter().map(|&i| mesh.pos[i]).collect::<Vec<_>>();
            let tree = Nearest::new(&points);
            let mut share = vec![0.; mesh.ids.len()];
            for i in segment {
                if keep[i] <= 0. || eye.iter().any(|e| e.contains(&i)) {
                    continue;
                }
                let dist = tree.find(mesh.pos[i]).1;
                if dist >= cfg.foot + cfg.foot_fade {
                    continue;
                }
                share[i] = (1. - smooth(cfg.foot, cfg.foot + cfg.foot_fade, dist)) * keep[i];
                if bone == "chest" {
                    share[i] *= bend_factor(mesh.pos[i], &points, bend, cfg.edge_reach)?;
                }
            }
            for &i in &free {
                let x = share[self.near[i]];
                if x > 0.
                    && (order[i] < top || (torso && bone == "chest" && carrier.contains(&i)))
                    && out.get(&i).is_none_or(|entry: &(String, f64)| entry.1 < x)
                {
                    out.insert(i, (bone.clone(), x));
                }
            }
        }
        Ok(out)
    }
    pub fn carrier(&mut self, rim_share: f64) -> Result<()> {
        let cfg = self.cfg;
        let mesh = &self.m;
        let side = &mesh.tree("side_panel_l")? | &mesh.tree("side_panel_r")?;
        let cloth = &(&mesh.tree("armour")? - &self.rigid) - &side;
        let rim = self
            .body
            .iter()
            .filter(|&&i| {
                mesh.pos[i].y > 1.3 && (0.3..=0.7).contains(&sum(&self.w[i], &["upper_arm"]))
            })
            .map(|&i| mesh.pos[i])
            .collect::<Vec<_>>();
        if rim.is_empty() {
            println!("carrier: no arm root found");
            return Ok(());
        }
        let tree = Nearest::new(&rim);
        let mut count = 0;
        let points = cloth.iter().map(|&i| mesh.pos[i]).collect::<Vec<_>>();
        for i in cloth {
            let d = tree.find(mesh.pos[i]).1 - cfg.rim_standoff;
            if d < cfg.rim_reach {
                self.w[i] = blend(
                    &self.w[i],
                    &self.w[self.near[i]],
                    rim_share * (1. - smooth(0., cfg.rim_reach, d)),
                );
                count += 1;
            }
            self.w[i] = norm(&self.w[i]);
        }
        let carrier = Nearest::new(&points);
        let mut coat = 0;
        for i in &mesh.tree("coat")? - &self.rigid {
            let d = tree.find(mesh.pos[i]).1 - cfg.rim_standoff;
            if d > cfg.rim_reach
                || carrier.find(mesh.pos[i]).1 > 0.025
                || sum(&self.w[i], &["upper_arm", "forearm"]) > 0.5
            {
                continue;
            }
            self.w[i] = norm(&blend(
                &self.w[i],
                &Weights::from([("chest".into(), 1.)]),
                smooth(0., cfg.rim_reach, d),
            ));
            coat += 1;
        }
        println!(
            "carrier: {} rim vertices; {count} carrier vertices, {coat} coat vertices",
            rim.len()
        );
        Ok(())
    }
    pub fn waist(&mut self) -> Result<()> {
        let [lo, hi, fade] = self.cfg.waist;
        let mut count = 0;
        for layer in ["trousers", "coat", "belt", "armour"] {
            for i in &self.m.tree(layer)? - &self.rigid {
                let p = self.m.pos[i];
                if !(lo - fade..=hi + fade).contains(&p.y) {
                    continue;
                }
                count += 1;
                let first = self.near[i];
                if sum(&self.w[first], &["upper_arm", "forearm", "hand"]) > 0.5 {
                    continue;
                }
                let cutoff = p.distance(self.m.pos[first]) + self.cfg.waist_reach;
                let mut near = self
                    .skin
                    .iter()
                    .filter_map(|&j| {
                        let d = p.distance_squared(self.m.pos[j]);
                        (d <= cutoff * cutoff).then(|| (j, d.sqrt()))
                    })
                    .collect::<Vec<_>>();
                near.sort_by(|a, b| a.1.total_cmp(&b.1));
                let mut skin = Weights::new();
                for (j, d) in near.into_iter().take(self.cfg.waist_k) {
                    for (key, x) in &self.w[j] {
                        *skin.entry(key.clone()).or_default() += x / (d + 0.005);
                    }
                }
                let torso = |k: &str| {
                    !["upper_arm", "forearm", "hand", "clavicle"]
                        .iter()
                        .any(|prefix| k.starts_with(prefix))
                };
                if skin.keys().any(|k| torso(k)) {
                    skin.retain(|k, _| torso(k));
                }
                let t = smooth(0., fade, (p.y - lo + fade).min(hi + fade - p.y));
                self.w[i] = norm(&blend(
                    &self.w[i],
                    &normalized(&skin, 6).into_iter().collect(),
                    t,
                ));
            }
        }
        println!("waist: {count} soft layer vertices");
        Ok(())
    }
}
