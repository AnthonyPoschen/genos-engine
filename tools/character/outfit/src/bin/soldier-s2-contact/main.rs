use genos_character_outfit::{
    args, closest, facing_hits, json, movement, num, option, percentile, plane_normal, points,
    ray_hits, rim_height, round, save, tris, vertex_normals, BTreeMap, Body, Commands, Faces,
    Result, Set, Triangle, Value, Vec3,
};
use std::process::ExitCode;
struct Options {
    contact: f64,
    share: f64,
    max: f64,
    floor: f64,
    reach: f64,
    worst: usize,
    fix_lo: f64,
    seat: f64,
    falloff: f64,
    window: Option<[f64; 2]>,
    fix: Option<Commands>,
}
struct Sample {
    index: usize,
    pos: Vec3,
    normal: Vec3,
    hit: f64,
    own: f64,
    face: bool,
}
fn samples(
    body: &Body,
    vertices: &Set,
    faces: &Faces,
    mount: &[Triangle],
    reach: f64,
) -> Vec<Sample> {
    let (ids, ns) = vertex_normals(&body.pos, faces, vertices);
    let positions: Vec<_> = ids.iter().map(|&i| body.pos[i]).collect();
    let surface = points(&body.pos, &tris(faces));
    let trace = |normals: &[Vec3]| {
        let hit = facing_hits(&positions, normals, mount, reach).0;
        let origins: Vec<_> = positions
            .iter()
            .zip(normals)
            .map(|(p, n)| *p + *n * 1e-4)
            .collect();
        let own = ray_hits(&origins, normals, &surface, reach).0;
        let face: Vec<_> = hit
            .iter()
            .zip(&own)
            .map(|(&h, &o)| h.is_finite() && o + 1e-4 >= h)
            .collect();
        let count = face.iter().filter(|&&f| f).count();
        (hit, own, face, count)
    };
    let (hit, own, face, count) = trace(&ns);
    let reverse: Vec<_> = ns.iter().map(|n| -*n).collect();
    let (back, _, other, n) = trace(&reverse);
    let (hit, face, ns) = if n > count {
        (back, other, reverse)
    } else {
        (hit, face, ns)
    };
    ids.into_iter()
        .enumerate()
        .map(|(k, index)| Sample {
            index,
            pos: positions[k],
            normal: ns[k],
            hit: hit[k],
            own: own[k],
            face: face[k],
        })
        .collect()
}
fn select(body: &Body, item: &str, rule: &str, s: &mut [Sample]) -> Result {
    match rule {
        "own_sides" => {
            let kids = body.extras(item, true)?;
            let own: Set = body.part(item)?.iter().copied().collect();
            for v in s {
                v.face &= own.contains(&v.index)
                    && !kids.contains(&v.index)
                    && v.pos.x.abs() > 0.15
                    && v.pos.y > 1.06;
            }
        }
        "hanging" => {
            let parent = body.parent.get(item).map_or(item, String::as_str);
            let mut vs: Set = body.part(parent)?.iter().copied().collect();
            for i in body.part(item)? {
                vs.remove(i);
            }
            let top = vs
                .iter()
                .map(|&i| body.pos[i].y)
                .fold(f64::NEG_INFINITY, f64::max);
            let faces: Faces = body
                .faces
                .iter()
                .filter(|(_, f)| f.iter().all(|v| vs.contains(v)))
                .map(|(_, f)| f.clone())
                .collect();
            let holster = points(&body.pos, &tris(&faces));
            let belt = body.triangles("belt")?;
            for v in s.iter_mut().filter(|v| v.face) {
                let gap = closest(v.pos, &holster, 0.006).0;
                v.face = v.hit < 0.010
                    && gap >= 0.
                    && (v.pos.y < top - 0.03
                        || gap < 0.006
                        || closest(v.pos, &belt, 0.006).0.abs() < 0.006);
            }
        }
        "ear_l" | "ear_r" => {
            let back = s.iter().map(|v| v.pos.z).fold(f64::INFINITY, f64::min);
            for v in s {
                v.face &= v.pos.z < back + 0.03;
            }
        }
        "pads" | "below_shell" => {
            let pads = rule == "pads";
            let other = body.mounts(
                if pads {
                    "eyewear_lens"
                } else {
                    "temple_l,temple_r"
                },
                &Set::new(),
            )?;
            let limit = if pads { 0.004 } else { 0.006 };
            for v in s.iter_mut().filter(|v| v.face) {
                v.face = (pads || v.pos.y < rim_height(v.pos - Vec3::Z * 0.060) - 0.010)
                    && closest(v.pos, &other, limit).0.abs() >= limit;
            }
        }
        "" if !item.starts_with("strap_") && s.iter().any(|v| v.face) => {
            let dir = s
                .iter()
                .filter(|v| v.face)
                .map(|v| v.normal)
                .sum::<Vec3>()
                .normalize_or_zero();
            for v in &mut *s {
                v.face = v.normal.dot(dir) > 40_f64.to_radians().cos() && v.own + 1e-4 >= v.hit;
            }
            let data: Vec<_> = s.iter().map(|v| v.pos).collect();
            let axis = plane_normal(&data, s.iter().filter(|v| v.face).map(|v| v.normal).sum());
            let front = data
                .iter()
                .map(|p| p.dot(axis))
                .fold(f64::NEG_INFINITY, f64::max);
            let back = data
                .iter()
                .map(|p| p.dot(axis))
                .fold(f64::INFINITY, f64::min);
            if front - back > 0.015 {
                for v in s {
                    v.face &= v.pos.dot(axis) >= front - 0.35 * (front - back);
                }
            }
        }
        "wrap" | "" => (),
        _ => return Err(format!("unknown rule {rule}").into()),
    }
    Ok(())
}
struct Contact {
    index: usize,
    pos: Vec3,
    gap: f64,
    dir: Vec3,
}
impl Options {
    fn moves(&mut self, body: &Body, vs: &Set, gaps: &[Contact]) {
        let Some(fix) = &mut self.fix else { return };
        let [lo, hi] = self.window.unwrap_or([self.fix_lo, self.contact]);
        let seat = if self.window.is_some() {
            f64::midpoint(lo, hi)
        } else {
            self.seat
        };
        let mut moves = BTreeMap::<usize, Vec3>::new();
        for g in gaps
            .iter()
            .filter(|v| v.gap < self.reach && !(lo..=hi).contains(&v.gap))
        {
            let delta = g.dir * (g.gap - seat);
            if self.window.is_none() {
                movement(fix, g.index, round(delta));
                continue;
            }
            for &i in vs {
                let d = g.pos.distance(body.pos[i]);
                if d > self.falloff {
                    continue;
                }
                let candidate =
                    delta * 0.5 * (1. + (std::f64::consts::PI * d / self.falloff).cos());
                let old = moves.entry(i).or_default();
                if candidate.length_squared() > old.length_squared() {
                    *old = candidate;
                }
            }
        }
        for (id, d) in moves {
            movement(fix, id, round(d));
        }
    }
    fn judge(&mut self, body: &Body, item: &str, mounts: &str, rule: &str) -> Result<Value> {
        if !body.parts.contains_key(item) {
            println!("{item:15} missing");
            return Ok(json!({"item":item,"missing":true}));
        }
        let (mut faces, mut vs) = body.surface(item)?;
        let strap = item.starts_with("strap_");
        if !strap {
            let extras = body.extras(item, false)?;
            faces.retain(|f| !f.iter().all(|i| extras.contains(i)));
            vs = &vs - &extras;
        }
        let names = body.with_webbing(mounts);
        let mount = body.mounts(&names, &vs)?;
        let mut data = samples(body, &vs, &faces, &mount, self.reach);
        select(body, item, rule, &mut data)?;
        let mut gaps = vec![];
        for v in data.iter().filter(|v| v.face) {
            let (gap, q) = closest(v.pos, &mount, self.reach);
            let dir = if gap > 0. && q.distance(v.pos) > 1e-6 {
                (q - v.pos).normalize()
            } else {
                v.normal
            };
            gaps.push(Contact {
                index: v.index,
                pos: v.pos,
                gap: gap.min(self.reach),
                dir,
            });
        }
        if gaps.is_empty() {
            println!("{item:15} FAIL  no face looks at {mounts}");
            return Ok(json!({"item":item,"mount":names,"facing":0,"pass":false}));
        }
        self.moves(body, &vs, &gaps);
        let floor = if strap {
            self.floor.min(0.0002)
        } else {
            self.floor
        };
        let [lo, hi] = self.window.unwrap_or([floor, self.contact]);
        let raw = num(gaps
            .iter()
            .filter(|g| g.gap >= lo - 1e-9 && g.gap <= hi)
            .count())
            / num(gaps.len());
        let share = (raw * 1000.).round_ties_even() / 1000.;
        let median = percentile(gaps.iter().map(|v| v.gap).collect(), 0.5);
        let min = gaps
            .iter()
            .min_by(|a, b| a.gap.total_cmp(&b.gap))
            .ok_or("empty")?;
        let max = gaps.iter().map(|g| g.gap).fold(f64::NEG_INFINITY, f64::max);
        let pass = raw >= self.share
            && if self.window.is_some() {
                max <= hi + 0.002 && min.gap >= lo - 0.001
            } else {
                max <= self.max && min.gap >= floor
            };
        let mut sorted: Vec<_> = gaps.iter().collect();
        let error = |v: &Contact| (v.gap - hi).max(lo - v.gap);
        sorted.sort_by(|a, b| error(b).total_cmp(&error(a)));
        sorted.truncate(self.worst.max(3));
        sorted.push(min);
        let worst: Vec<_> = sorted
            .iter()
            .map(|v| {
                let p = v.pos.map(|x| (x * 1000.).round_ties_even() / 1000.);
                [p.x, p.y, p.z, (v.gap * 1e4).round_ties_even() / 10.]
            })
            .collect();
        let [low, mid, high] = [min.gap, median, max].map(|v| (v * 1e5).round_ties_even() / 100.);
        println!("{item:15} {}  in contact {:5.1} %  gap min {low:6.1}  median {mid:5.1}  max {high:5.1} mm  ({} vertices)",if pass{"ok  "}else{"FAIL"},share*100.,gaps.len());
        if !pass && self.worst > 0 {
            println!("    worst (x, y, z, gap mm): {worst:?}");
        }
        Ok(
            json!({"item":item,"mount":names,"facing":gaps.len(),"share":share,"min_mm":low,"median_mm":mid,"max_mm":high,"worst":worst,"pass":pass}),
        )
    }
}
fn main() -> Result<ExitCode> {
    let Some(mut a)=args("soldier-s2-contact DOCUMENT [--only ITEMS] [--contact 0.002] [--share 0.90] [--max 0.004] [--floor 0.0005] [--reach 0.06] [--worst [3]] [--json OUT] [--fix OUT] [--fix-lo 0.001] [--seat 0.0015] [--falloff 0.015]") else{return Ok(ExitCode::SUCCESS)};
    let only = option(&mut a, "--only", String::new())?;
    let output = option(&mut a, "--json", String::new())?;
    let fix = option(&mut a, "--fix", String::new())?;
    if let Some(i) = a.iter().position(|v| v == "--worst") {
        if a.get(i + 1).is_none_or(|v| v.starts_with("--")) {
            a.insert(i + 1, "3".to_string());
        }
    }
    let mut opt = Options {
        contact: option(&mut a, "--contact", 0.002)?,
        share: option(&mut a, "--share", 0.90)?,
        max: option(&mut a, "--max", 0.004)?,
        floor: option(&mut a, "--floor", 0.0005)?,
        reach: option(&mut a, "--reach", 0.06)?,
        worst: option(&mut a, "--worst", 0)?,
        fix_lo: option(&mut a, "--fix-lo", 0.001)?,
        seat: option(&mut a, "--seat", 0.0015)?,
        falloff: option(&mut a, "--falloff", 0.015)?,
        window: None,
        fix: (!fix.is_empty()).then(Vec::new),
    };
    let [input] = &a[..] else {
        return Err("expected document".into());
    };
    let body = Body::load(input)?;
    let items: Vec<Value> = serde_json::from_str(include_str!("../../../recipes/contact.json"))?;
    let mut rows = vec![];
    for row in items {
        let item = row[0].as_str().ok_or("missing item")?;
        if !only.is_empty() && !only.split(',').any(|n| n == item) {
            continue;
        }
        opt.window = serde_json::from_value(row[3].clone())?;
        rows.push(opt.judge(
            &body,
            item,
            row[1].as_str().ok_or("missing mounts")?,
            row[2].as_str().unwrap_or(""),
        )?);
    }
    if !output.is_empty() {
        save(output, &json!(rows))?;
    }
    if let Some(c) = opt.fix {
        save(fix, &json!(c))?;
        println!("fix: {} vertices moved", c.len() / 2);
    }
    let count = rows.iter().filter(|r| r["missing"] != true).count();
    let pass = rows.iter().filter(|r| r["pass"] == true).count();
    println!("contact: {pass} of {count} items pass");
    Ok(if pass == count {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
