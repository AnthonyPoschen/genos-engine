use genos_character_outfit::tex::{config, edge, edge_faces, islands, Edge, Ownership};
use genos_character_outfit::{
    args, edges, flag, id, json, list, read, save, BTreeMap, BTreeSet, Body, HashMap, HashSet,
    Result, Set, Vec3,
};
use std::{cmp::Reverse, collections::BinaryHeap, process::ExitCode};
type Graph = HashMap<usize, Vec<usize>>;
struct Island {
    boundary: Graph,
    interior: Graph,
    loops: HashMap<usize, usize>,
    count: usize,
}
impl Island {
    fn new(
        body: &Body,
        faces: &[usize],
        seams: &BTreeSet<Edge>,
        sides: &BTreeMap<Edge, Vec<usize>>,
    ) -> Self {
        let set: HashSet<_> = faces.iter().copied().collect();
        let mut boundary = Graph::new();
        let mut interior = Graph::new();
        let mut order = vec![];
        for &k in faces {
            for (i, j) in edges(&body.faces[k].1) {
                let e = edge(i, j);
                let fs = &sides[&e];
                let inside = fs.iter().filter(|v| set.contains(v)).count();
                let graph = if fs.len() == 1 || seams.contains(&e) && inside == 1 {
                    order.extend([e.0, e.1]);
                    &mut boundary
                } else if !seams.contains(&e) && inside == 2 {
                    &mut interior
                } else {
                    continue;
                };
                graph.entry(e.0).or_default().push(e.1);
                graph.entry(e.1).or_default().push(e.0);
            }
        }
        let mut loops = HashMap::new();
        let mut count = 0;
        for start in order {
            if loops.contains_key(&start) {
                continue;
            }
            let mut stack = vec![start];
            while let Some(i) = stack.pop() {
                if loops.insert(i, count).is_none() {
                    stack.extend(&boundary[&i]);
                }
            }
            count += 1;
        }
        Self {
            boundary,
            interior,
            loops,
            count,
        }
    }
    fn open(&self, body: &Body, normals: &[Vec3], seams: &mut BTreeSet<Edge>) -> usize {
        let mut joined = Set::from([0]);
        let mut source: Set = self
            .loops
            .iter()
            .filter_map(|(&i, &l)| (l == 0).then_some(i))
            .collect();
        while joined.len() < self.count {
            let mut dist: HashMap<_, _> = source.iter().map(|&v| (v, 0.)).collect();
            let mut prev = HashMap::new();
            let mut heap: BinaryHeap<_> = source.iter().map(|&i| Reverse((0u64, i))).collect();
            let mut hit = None;
            while let Some(Reverse((bits, i))) = heap.pop() {
                let d = f64::from_bits(bits);
                if d > dist[&i] {
                    continue;
                }
                if self.loops.get(&i).is_some_and(|l| !joined.contains(l)) {
                    hit = Some(i);
                    break;
                }
                let neighbors = self.interior.get(&i).into_iter().flatten().chain(
                    self.boundary
                        .get(&i)
                        .into_iter()
                        .flatten()
                        .filter(|v| joined.contains(&self.loops[v])),
                );
                for &j in neighbors {
                    let mid = (body.pos[i] + body.pos[j]) * 0.5;
                    let n = (normals[i] + normals[j]).normalize_or_zero();
                    let side = if mid.x.abs() > 0.04 {
                        -mid.x.signum() * n.x
                    } else {
                        0.
                    };
                    let hidden = (-0.8 * n.z).max(side).max(-n.y).clamp(0., 1.);
                    let cost = d + body.pos[i].distance(body.pos[j]) * (1. + 6. * (1. - hidden));
                    if cost < dist.get(&j).copied().unwrap_or(f64::INFINITY) {
                        dist.insert(j, cost);
                        prev.insert(j, i);
                        heap.push(Reverse((cost.to_bits(), j)));
                    }
                }
            }
            let Some(mut next) = hit else { break };
            let group = self.loops[&next];
            while let Some(&p) = prev.get(&next) {
                seams.insert(edge(next, p));
                source.insert(next);
                next = p;
            }
            joined.insert(group);
            source.extend(
                self.loops
                    .iter()
                    .filter_map(|(&i, &l)| (l == group).then_some(i)),
            );
        }
        joined.len() - 1
    }
}
fn main() -> Result<ExitCode> {
    let Some(mut a)=args("soldier-tex-seams DOC [--config PATH] [--keep-complete] (exit 10 if all faces already have UVs)")else{return Ok(ExitCode::SUCCESS)};
    let cfg = config(&mut a)?;
    let keep = flag(&mut a, "--keep-complete");
    let [path] = &a[..] else {
        return Err("expected doc".into());
    };
    let mut doc = read(path)?;
    let body = Body::parse(&doc)?;
    if keep {
        let faces = list(&doc["mesh"]["uvs"])?
            .iter()
            .map(|r| id(&r[0]))
            .collect::<Result<Set>>()?;
        if body.faces.iter().all(|(i, _)| faces.contains(i)) {
            println!("{}", json!({"kept_uvs":true}));
            return Ok(10.into());
        }
    }
    let owners = Ownership::new(&body)?;
    let groups: Vec<_> = (0..body.faces.len())
        .map(|k| owners.group(&cfg, k))
        .collect();
    let mut seams = BTreeSet::new();
    for row in list(&doc["mesh"]["seams"])? {
        seams.insert(edge(id(&row[0])?, id(&row[1])?));
    }
    let kept = seams.len();
    let sides = edge_faces(&body);
    for (&e, fs) in &sides {
        if fs.len() == 2 && groups[fs[0]] != groups[fs[1]] {
            seams.insert(e);
        }
    }
    let border = seams.len() - kept;
    let components = islands(&body, |e, _, _| sides[&e].len() == 2 && !seams.contains(&e));
    let normals = genos_character_outfit::tops::fan_normals(
        &body.pos,
        &body.faces.iter().map(|(_, f)| f.clone()).collect(),
    );
    let mut opened = 0;
    let mut joined = 0;
    for faces in &components {
        let island = Island::new(&body, faces, &seams, &sides);
        if island.count >= 2 {
            opened += 1;
            joined += island.open(&body, &normals, &mut seams);
        }
    }
    doc["mesh"]["seams"] = json!(seams);
    doc["mesh"]["uvs"] = json!([]);
    save(path, &doc)?;
    println!(
        "{}",
        json!({"seams_kept":kept,"group_border":border,"islands":components.len(),"opened":opened,"loop_joins":joined,"seams":seams.len()})
    );
    Ok(ExitCode::SUCCESS)
}
