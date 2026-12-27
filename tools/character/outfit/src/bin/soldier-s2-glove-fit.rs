use genos_character_outfit::{
    args, json, movement, nearest, option, points, ray_hits, save, tris, vertex_normals, Body,
    Result, Vec3,
};
fn main() -> Result {
    let Some(mut a)=args("soldier-s2-glove-fit DOCUMENT OUT [--part gloves] [--offset 0.004] [--floor 0.0026] [--spread 0.008] [--passes 8]") else{return Ok(())};
    let part = option(&mut a, "--part", String::from("gloves"))?;
    let offset = option(&mut a, "--offset", 0.004_f64)?;
    let floor = option(&mut a, "--floor", 0.0026_f64)?;
    let spread = option(&mut a, "--spread", 0.008)?;
    let passes = option(&mut a, "--passes", 8usize)?;
    let [input, out] = &a[..] else {
        return Err("expected document out".into());
    };
    let b = Body::load(input)?;
    let (faces, vs) = b.surface("body")?;
    let (glove, gs) = b.surface(&part)?;
    let (body, ns) = vertex_normals(&b.pos, &faces, &vs);
    let mut normal = vec![Vec3::ZERO; b.pos.len()];
    for (&i, &n) in body.iter().zip(&ns) {
        normal[i] = n;
    }
    let under: Vec<_> = gs
        .iter()
        .map(|&g| nearest(&b.pos, &body, b.pos[g], 1)[0])
        .collect();
    let distance = gs
        .iter()
        .zip(&under)
        .map(|(&i, &j)| b.pos[i].distance(b.pos[j]))
        .fold(0., f64::max);
    if distance > 1e-6 {
        return Err(format!(
            "the glove has moved off the skin ({:.2} mm); run on the unmoved glove",
            distance * 1000.
        )
        .into());
    }
    let mut t = vec![offset; gs.len()];
    let mut hits = vec![0; body.len()];
    let mut work = b.pos.clone();
    for pass in 1..=passes {
        for (j, (&g, &i)) in gs.iter().zip(&under).enumerate() {
            let n = normal[i];
            let side = n.cross(Vec3::new(0.31, 0.95, 0.17)).normalize_or_zero();
            work[g] = b.pos[i] + n * t[j] + side * 3e-5;
        }
        let starts: Vec<_> = body.iter().map(|&i| work[i]).collect();
        let (fwd, back) = ray_hits(&starts, &ns, &points(&work, &tris(&glove)), 0.05);
        let (mut through, mut short) = (0, 0);
        for (k, &i) in body.iter().enumerate() {
            if back[k] < fwd[k] {
                through += 1;
                hits[k] += 1;
                for (j, &g) in gs.iter().enumerate() {
                    if b.pos[i].distance(b.pos[g]) <= spread {
                        t[j] = if hits[k] <= 5 {
                            floor.max(t[j] * 0.8)
                        } else {
                            0.007_f64.min(t[j] * 1.2)
                        }
                    }
                }
            } else if fwd[k] < floor - 1e-6 {
                short += 1;
            }
        }
        println!("pass {pass}: through {through}, under floor {short}");
        if through == 0 {
            break;
        }
    }
    let mut c = vec![];
    for g in gs {
        movement(
            &mut c,
            g,
            (work[g] - b.pos[g]).map(|x| (x * 1e10).round_ties_even() / 1e10),
        );
    }
    println!("wrote {} moves", c.len() / 2);
    save(out, &json!(c))
}
