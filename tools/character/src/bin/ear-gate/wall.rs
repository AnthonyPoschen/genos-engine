use super::{index, median, number, Checks, Mesh, Outline, Point, Vec3};
pub struct Segment {
    pub start: Vec3,
    pub end: Vec3,
    pub ear: bool,
    pub back: bool,
}

fn slice(mesh: &Mesh, ear: &[bool], height: f64) -> Vec<Segment> {
    let mut segments = vec![];
    for face in &mesh.faces {
        let mut normal = Vec3::ZERO;
        let mut hits = vec![];
        for (&i, &j) in face.iter().zip(face.iter().cycle().skip(1)) {
            let (a, b) = (mesh.pos[i], mesh.pos[j]);
            normal += a.cross(b);
            if (a.y - height) * (b.y - height) < 0. {
                hits.push(a.lerp(b, (height - a.y) / (b.y - a.y)));
            }
        }
        if let &[start, end] = hits.as_slice() {
            normal = normal.normalize_or_zero();
            segments.push(Segment {
                start,
                end,
                ear: face.iter().all(|&i| ear[i]),
                back: normal.x < -0.3 || normal.z < -0.3,
            });
        }
    }
    segments
}
fn slope(points: &[Point]) -> f64 {
    let mut slopes = vec![];
    for (i, a) in points.iter().enumerate() {
        for b in &points[i + 1..] {
            slopes.push((b.y - a.y) / (b.x - a.x));
        }
    }
    median(slopes)
}
fn angles(segments: &[Segment], mark: Point, debug: bool) -> (f64, f64) {
    let mut skin = vec![];
    let mut back = vec![];
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    for s in segments {
        let count = index(s.start.distance(s.end) / 0.0002).max(1);
        for i in 0..=count {
            let p = s.start.lerp(s.end, number(i) / number(count));
            if s.ear {
                min = min.min(p.z);
                max = max.max(p.z);
                if s.back {
                    back.push(p);
                }
            } else if p.x > 0.03 {
                skin.push(p);
            }
        }
    }
    skin.retain(|p| {
        ((min - 0.012)..(min - 0.002)).contains(&p.z)
            || ((max + 0.002)..(max + 0.012)).contains(&p.z)
    });
    if skin.len() < 3 {
        return (f64::NAN, f64::NAN);
    }
    let center = skin.iter().sum::<Vec3>() / number(skin.len());
    let gradient = skin
        .iter()
        .map(|p| (p.x - center.x) * (p.z - center.z))
        .sum::<f64>()
        / skin.iter().map(|p| (p.z - center.z).powi(2)).sum::<f64>();
    let intercept = center.x - gradient * center.z;
    let axis = Point::new(1., -gradient).normalize();
    let points: Vec<_> = back
        .iter()
        .map(|p| {
            let local = Point::new(p.x - intercept, p.z);
            Point::new(axis.dot(local), local.perp_dot(axis))
        })
        .filter(|p| p.y >= -mark.x + 0.002)
        .collect();
    let mut envelope = vec![];
    for step in 1..64 {
        let offset = f64::from(step) * 0.0005;
        if let Some(y) = points
            .iter()
            .filter(|p| (p.x - offset).abs() < 0.0003)
            .map(|p| p.y)
            .max_by(f64::total_cmp)
        {
            envelope.push(Point::new(offset, y));
        }
    }
    if debug {
        println!("back line {mark:?} {envelope:.7?}");
    }
    if envelope.len() < 10 {
        return (f64::NAN, f64::NAN);
    }
    let far = envelope
        .iter()
        .rev()
        .max_by(|a, b| a.y.total_cmp(&b.y))
        .map_or(0., |p| p.x);
    let angle = |lo, hi| {
        1_f64
            .atan2(slope(
                &envelope
                    .iter()
                    .copied()
                    .filter(|p| (lo..=hi).contains(&p.x))
                    .collect::<Vec<_>>(),
            ))
            .to_degrees()
    };
    let inner = angle(0.003, 0.012);
    (inner, inner - angle(0.012_f64.max(far - 0.010), far))
}
pub fn measure(
    mesh: &Mesh,
    ear: &[bool],
    shape: &Outline,
    debug: bool,
    checks: &mut Checks,
) -> Vec<Vec<Segment>> {
    let mut sections = vec![];
    for name in ["cavum", "cymba"] {
        let mark = shape.marks[name];
        let segs = slice(mesh, ear, mark.y);
        let (angle, turn) = angles(&segs, mark, debug);
        if name == "cavum" {
            checks.check(
                "cranioconchal angle (cavum)",
                angle,
                (65.0..=115.).contains(&angle),
                "deg",
            );
            checks.check("scaphoconchal turn (cavum)", turn, turn >= 35., "deg");
        }
        sections.push(segs);
    }
    sections
}
