use genos_character_outfit::{
    args, edges, flag, json, movement, num, option, percentile, plane_normal, ray_hits, round,
    save, BTreeMap, Body, Commands, Result, Set, Triangle, Vec3,
};
struct Mount {
    axis: Vec3,
    front: f64,
    triangles: Vec<Triangle>,
}
impl Mount {
    fn heights(&self, points: &[Vec3]) -> Vec<f64> {
        let origins: Vec<_> = points
            .iter()
            .map(|&p| p + self.axis * (self.front - p.dot(self.axis) + 0.003))
            .collect();
        ray_hits(
            &origins,
            &vec![-self.axis; points.len()],
            &self.triangles,
            0.4,
        )
        .0
        .iter()
        .map(|&h| self.front + 0.003 - h)
        .collect()
    }
    fn refine(
        &self,
        b: &Body,
        item: &str,
        heights: &BTreeMap<usize, f64>,
        threshold: f64,
        step: f64,
        c: &mut Commands,
    ) {
        let mut pick = vec![];
        let mut count = 0;
        for (id, f) in &b.faces {
            if !f
                .iter()
                .all(|i| heights.contains_key(i) && b.pos[*i].dot(self.axis) < threshold)
            {
                continue;
            }
            count += 1;
            let mean = f.iter().map(|i| heights[i]).sum::<f64>() / num(f.len());
            let mut samples = vec![b.mean(f)];
            samples.extend(edges(f).map(|(i, j)| (b.pos[i] + b.pos[j]) * 0.5));
            let h = self.heights(&samples);
            if h.iter().all(|v| v.is_finite()) && h.iter().any(|v| (v - mean).abs() > step) {
                pick.push(*id);
            }
        }
        println!("{item}: {} of {count} back faces cross a step", pick.len());
        if !pick.is_empty() {
            c.push(json!({"command":"select","mode":"face","by":"ids","faces":pick}));
            c.push(json!({"command":"select_subdivide"}));
        }
    }
}
fn main() -> Result {
    let Some(mut a)=args("soldier-s2-conform DOCUMENT OUT [--gap 0.003] [--flat 0.2] [--limit 0.04] [--refine] [--step 0.0025]") else{return Ok(())};
    let gap = option(&mut a, "--gap", 0.003)?;
    let flat = option(&mut a, "--flat", 0.2)?;
    let limit = option(&mut a, "--limit", 0.04)?;
    let refine = flag(&mut a, "--refine");
    let step = option(&mut a, "--step", 0.0025)?;
    let [input, out] = &a[..] else {
        return Err("expected document out".into());
    };
    let body = Body::load(input)?;
    let mut commands = vec![];
    for (item, mounts, axis) in [
        ("pouch_front_l", "armour", Vec3::Z),
        ("pouch_front_c", "armour", Vec3::Z),
        ("pouch_front_r", "armour", Vec3::Z),
        ("pouch_admin", "armour", Vec3::Z),
        ("pouch_side_l", "armour", Vec3::X),
        ("pouch_side_r", "armour", -Vec3::X),
        ("pouch_dump", "armour,belt,coat", -Vec3::Z),
        ("back", "armour", -Vec3::Z),
        ("holster", "trousers", -Vec3::X),
    ] {
        if !body.parts.contains_key(item) {
            continue;
        }
        let vs = &body.tree(item)? - &body.extras(item, false)?;
        let data: Vec<_> = vs.iter().map(|&i| body.pos[i]).collect();
        let axis = plane_normal(&data, axis);
        let front = data
            .iter()
            .map(|p| p.dot(axis))
            .fold(f64::NEG_INFINITY, f64::max);
        let back = data
            .iter()
            .map(|p| p.dot(axis))
            .fold(f64::INFINITY, f64::min);
        let depth = (front - back).max(1e-6);
        let mount = Mount {
            axis,
            front,
            triangles: body.mounts(&body.with_webbing(mounts), &Set::new())?,
        };
        let mut heights = mount.heights(&data);
        let finite: Vec<_> = heights.iter().copied().filter(|h| h.is_finite()).collect();
        if finite.is_empty() {
            println!("{item}: no mount under it");
            continue;
        }
        let missing = heights.len() - finite.len();
        let median = percentile(finite, 0.5);
        for v in &mut heights {
            if !v.is_finite() {
                *v = median;
            }
        }
        if refine {
            mount.refine(
                &body,
                item,
                &vs.into_iter().zip(heights).collect(),
                back + flat * depth,
                step,
                &mut commands,
            );
            continue;
        }
        let mut moved = 0;
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        for (i, h) in vs.into_iter().zip(heights) {
            let target = (h + gap).clamp(back - limit, back + limit);
            low = low.min(target - back);
            high = high.max(target - back);
            let u = body.pos[i].dot(axis);
            let delta = target + (u - back - flat * depth).max(0.) / (1. - flat) - u;
            if delta.abs() > 1e-6 {
                movement(&mut commands, i, round(axis * delta));
                moved += 1;
            }
        }
        println!("{item}: {moved} vertices, back face shift {:.1} to {:.1} mm, {missing} without a mount",low*1000.,high*1000.);
    }
    save(out, &json!(commands))
}
