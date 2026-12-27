use super::{
    array, bounds, edges, index, json, mean, number, positions, run, sample, text, BTreeSet, Model,
    Result, Vec3, Weights,
};
use num_traits::ToPrimitive;
impl Model<'_> {
    pub(super) fn probe(&self, requests: &[String], detail: bool) -> Result<()> {
        let mesh = &self.m;
        let mut leaf = vec![""; mesh.ids.len()];
        let mut parts: Vec<_> = mesh.parts.keys().collect();
        parts.sort_by_key(|k| {
            std::cmp::Reverse(mesh.parts[*k]["vertices"].as_array().map_or(0, Vec::len))
        });
        for k in parts {
            for i in mesh.direct(k)? {
                leaf[i] = k;
            }
        }
        let mut adj = vec![vec![]; mesh.ids.len()];
        for (i, j) in edges(&mesh.faces) {
            adj[i].push(j);
            adj[j].push(i);
        }
        let empty = Weights::new();
        let weight = |i: usize| self.w.get(&mesh.ids[i]).unwrap_or(&empty);
        for name in requests {
            let reply = run(
                self.tool,
                self.path,
                &[
                    self.clip(name)?,
                    json!({"command":"layer_check","poses":"clips"}),
                    sample(name),
                ],
                false,
            )?;
            let posed = positions(mesh, &reply[2])?;
            let mut normals = vec![Vec3::ZERO; posed.len()];
            for face in &mesh.faces {
                let n = face
                    .iter()
                    .zip(face.iter().cycle().skip(1))
                    .map(|(&a, &b)| posed[a].cross(posed[b]))
                    .sum::<Vec3>();
                for &i in face {
                    normals[i] += n;
                }
            }
            println!("{name}: {} failing pairs", reply[1]["failing"]);
            for pair in array(&reply[1]["pairs"])? {
                let hit = &pair["worst_clip"];
                if hit["vertices"].as_u64().unwrap_or_default() == 0 {
                    continue;
                }
                let ids = array(&hit["sample"])?
                    .iter()
                    .map(|v| index(mesh, v))
                    .collect::<Result<Vec<_>>>()?;
                let points = |p: &[Vec3]| ids.iter().map(|&i| p[i]).collect::<Vec<_>>();
                let rest = points(&mesh.pos);
                let (lo, hi) = bounds(&rest);
                let mut influence = Weights::new();
                for &i in &ids {
                    for (key, v) in weight(i) {
                        *influence.entry(key.clone()).or_default() +=
                            v / ids.len().to_f64().ok_or("count")?;
                    }
                }
                let mut sorted: Vec<_> = influence.iter().collect();
                sorted.sort_by(|a, b| b.1.total_cmp(a.1));
                sorted.truncate(4);
                println!("{} under {}: {} v, {:.1} mm; ids {}\nrest centre {:.4} span {:.3}; posed centre {:.4}; posed normal {:.2}; bones {sorted:.2?}",pair["inner"],pair["outer"],hit["vertices"],1000.*number(&hit["max_depth"])?,hit["sample"],mean(&rest),hi-lo,mean(&points(&posed)),mean(&points(&normals)).normalize_or_zero());
                if !detail {
                    continue;
                }
                let outer = mesh.tree(text(&pair["outer"])?)?;
                for i in ids {
                    let dist = |j: usize| posed[i].distance(posed[j]);
                    let &j = outer
                        .iter()
                        .min_by(|&&a, &&b| dist(a).total_cmp(&dist(b)))
                        .ok_or("empty outer")?;
                    let jump = adj[i]
                        .iter()
                        .map(|&k| {
                            let a = weight(i);
                            let b = weight(k);
                            a.keys()
                                .chain(b.keys())
                                .collect::<BTreeSet<_>>()
                                .iter()
                                .map(|&key| {
                                    (a.get(key).unwrap_or(&0.) - b.get(key).unwrap_or(&0.)).abs()
                                })
                                .sum::<f64>()
                        })
                        .fold(0., f64::max);
                    println!("{} ({}): rest {:.3} n {:.2} {:?}; nearest outer {} ({}) {:.1} mm; weight jump {jump:.2}",mesh.ids[i],leaf[i],mesh.pos[i],normals[i].normalize_or_zero(),weight(i),mesh.ids[j],leaf[j],1000.*dist(j));
                }
            }
        }
        Ok(())
    }
}
