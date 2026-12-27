use super::super::{
    body::Body,
    math::{cross, dot, mix, sub, unit, Face, Point},
    motion, native, Result,
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    path::Path,
    process::Command,
};
const TOOL: &str = "target/release/examples/mesh_do";

fn query(path: &Path, commands: &Value) -> Result<Value> {
    let out = Command::new(genos_tools::root().join(TOOL))
        .current_dir(genos_tools::root())
        .arg(path)
        .arg(commands.to_string())
        .args(["--full", "--no-save"])
        .output()?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned().into());
    }
    Ok(serde_json::Deserializer::from_slice(&out.stdout)
        .into_iter()
        .next()
        .ok_or("missing reply")??)
}
#[test]
#[ignore = "requires release mesh_do and LFS originals"]
fn wardrobe() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("dunlin_clay.gmesh");
    let body = Body::build()?;
    let doc = body.document(&[], &motion::animate(&body.rig.bones))?;
    native(
        &doc,
        &genos_tools::root().join(TOOL),
        &path,
        body.faces.len(),
    )?;
    let mut commands = vec![];
    for (slot, option) in [
        ("helmet", "cap"),
        ("helmet", "none"),
        ("helmet", "covered"),
        ("armour", "none"),
        ("belt", "none"),
        ("gloves", "none"),
        ("boots", "none"),
        ("top", "rolled"),
        ("bottom", "none"),
        ("armour", "woodland"),
        ("belt", "webbing"),
    ] {
        commands.push(json!({"command":"set_active","slot":slot,"option":option}));
        commands.push(json!({"command":"worn"}));
    }
    let reply = query(&path, &json!(commands))?;
    let states = |i: usize| &reply["replies"][2 * i + 1]["regions"];
    for i in [0, 1] {
        assert!(states(i)["dust_goggles"].as_u64() > Some(0));
    }
    assert!(states(2)["dust_goggles"].is_null());
    for name in ["left_pouch", "right_pouch", "water_pack"] {
        assert!(states(3)[name].as_u64() > Some(0) && states(9)[name].is_null());
    }
    assert!(states(4)["utility"].as_u64() > Some(0) && states(10)["utility"].is_null());
    for name in ["forearms", "hands", "legs", "socks", "shorts"] {
        assert!(states(8)[name].is_null());
    }
    for top in ["blouse", "none", "rolled"] {
        let under = if top == "none" { "tee" } else { "coat" };
        let contact = query(
            &path,
            &json!({"command":"contact_check","parts":["shoulder"],"under":[under],"wear":{"top":top}}),
        )?;
        let pad = &contact["parts"][0];
        assert!(
            pad["judged"].as_u64() > Some(0)
                && pad["inside"] == 0
                && pad["max_gap"].as_f64().is_some_and(|v| v <= 0.002),
            "{contact}"
        );
        for yaw in [0, 180] {
            let img = dir.path().join("shoulders.png");
            query(
                &path,
                &json!([{"command":"set_active","slot":"top","option":top},{"command":"render_view","size":640,"center":[0,1.45,0],"extent":0.32,"yaw":yaw,"pitch":0,"worn":true,"hide_slots":["helmet","eyewear","armour"],"png":img}]),
            )?;
            shoulder_slope(&img)?;
        }
    }
    Ok(())
}

fn shoulder_slope(path: &Path) -> Result<()> {
    let mut reader = png::Decoder::new(File::open(path)?).read_info()?;
    let mut bytes = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut bytes)?;
    let width = info.color_type.samples();
    let pixel = |i: usize| &bytes[i * width..(i + 1) * width];
    for left in [true, false] {
        let mut outline = vec![];
        let mut previous = 0;
        for offset in 95..=210 {
            let col = if left { 320 - offset } else { 320 + offset };
            let row = (0..640)
                .find(|&y| pixel(y * 640 + col) != pixel(0))
                .ok_or("missing shoulder")?;
            assert!(row + 2 >= previous);
            previous = previous.max(row);
            outline.push(row);
        }
        assert!((25..56).contains(&(outline[115] - outline[0])));
    }
    Ok(())
}

fn surface(body: &Body, ids: &[usize]) -> Vec<Face> {
    let mut on = vec![false; body.points.len()];
    for &i in ids {
        on[i] = true;
    }
    body.faces
        .iter()
        .copied()
        .filter(|face| face.iter().all(|&id| on[id]))
        .collect()
}

fn adjacency(points: &[Point], faces: &[Face]) -> HashMap<[usize; 2], f64> {
    let mut normals = HashMap::new();
    let mut angles = HashMap::new();
    for &[a, b, c] in faces {
        let normal = unit(cross(sub(points[b], points[a]), sub(points[c], points[a])));
        for mut edge in [[a, b], [b, c], [c, a]] {
            edge.sort_unstable();
            if let Some(other) = normals.insert(edge, normal) {
                angles.insert(edge, dot(other, normal).clamp(-1., 1.).acos().to_degrees());
            }
        }
    }
    angles
}

fn connected(faces: &[Face]) {
    let mut links = HashMap::new();
    for &[a, b, c] in faces {
        for (from, to) in [(a, b), (b, c), (c, a)] {
            links.entry(from).or_insert_with(Vec::new).push(to);
            links.entry(to).or_insert_with(Vec::new).push(from);
        }
    }
    let mut pending = vec![faces[0][0]];
    while let Some(i) = pending.pop() {
        if let Some(next) = links.remove(&i) {
            pending.extend(next);
        }
    }
    assert!(links.is_empty());
}

#[test]
fn lobe_and_finger_roots() -> Result<()> {
    let body = Body::build()?;
    let ids: HashSet<_> = ["face", "ear_l", "ear_r"]
        .iter()
        .flat_map(|name| body.parts[*name].iter().copied())
        .collect();
    let faces = surface(&body, &ids.iter().copied().collect::<Vec<_>>());
    connected(&faces);
    let angles = adjacency(&body.points, &faces);
    assert_eq!(angles.len() * 2, faces.len() * 3);
    assert_eq!(faces.len() + ids.len(), 2 + angles.len());
    let face: HashSet<_> = body.parts["face"].iter().copied().collect();
    for name in ["ear_l", "ear_r"] {
        let seam: HashSet<_> = body.parts[name]
            .iter()
            .filter(|i| face.contains(i))
            .copied()
            .collect();
        let mut lobe = 0;
        for (&[a, b], &turn) in &angles {
            if seam.contains(&a) && seam.contains(&b) {
                let [_, y, z] = mix(body.points[a], body.points[b], 0.5);
                if y < 1646. && z > 21. {
                    lobe += 1;
                    assert!(turn < 15.);
                }
                assert!(turn < 65.);
            }
        }
        assert!(lobe >= 4);
    }
    for name in ["hand_l", "hand_r", "glove_l", "glove_r"] {
        let palm = surface(&body, &body.parts[name]);
        let heads = [(117., 830.), (95., 828.), (73., 831.), (52., 836.)];
        for pair in heads.windows(2) {
            let (z1, y1) = pair[0];
            let (z2, y2) = pair[1];
            let z = f64::midpoint(z1, z2);
            let y = f64::midpoint(y1, y2);
            let section = |depth, height| cut(&body.points, &palm, depth, height);
            let end = (-12..12)
                .map(|i| section(z + f64::from(i) / 4., y).0)
                .fold(f64::NEG_INFINITY, f64::max);
            let relief = f64::midpoint(section(z1, y1).1, section(z2, y2).1) - section(z, y).1;
            assert!((9.0..16.).contains(&(y - end)) && (2.5..5.).contains(&relief));
        }
    }
    Ok(())
}

fn cut(points: &[Point], faces: &[Face], depth: f64, height: f64) -> (f64, f64) {
    let mut low = f64::INFINITY;
    let mut peak = 0_f64;
    for face in faces {
        let [a, b, c] = face.map(|i| points[i]);
        let mut start: Option<Point> = None;
        for (left, right) in [(a, b), (b, c), (c, a)] {
            if (left[2] > depth) != (right[2] > depth) {
                let end = mix(left, right, (depth - left[2]) / (right[2] - left[2]));
                low = low.min(end[1]);
                if let Some(first) = start {
                    if (first[1] > height) != (end[1] > height) {
                        peak = peak.max(
                            mix(first, end, (height - first[1]) / (end[1] - first[1]))[0].abs(),
                        );
                    }
                }
                start = Some(end);
            }
        }
    }
    (low, peak)
}
use super::super::math::{average, len, mul, number};

fn frame(path: &Path, clip: &str, time: f64) -> Result<Vec<Point>> {
    let reply = query(
        path,
        &json!({"command":"sample_clip","name":clip,"time":time}),
    )?;
    let vertices = reply["vertices"].as_array().ok_or("missing pose")?;
    let mut points = vec![[0.; 3]; vertices.len()];
    for v in vertices {
        let i: usize = serde_json::from_value(v["id"].clone())?;
        points[i - 1] = mul(serde_json::from_value(v["position"].clone())?, 1000.);
    }
    Ok(points)
}
fn distance(point: Point, [a, b, c]: [Point; 3]) -> (f64, f64) {
    let normal = unit(cross(sub(b, a), sub(c, a)));
    let signed = dot(normal, sub(point, a));
    let mut outside = false;
    let mut nearest = f64::INFINITY;
    for (start, end) in [(a, b), (b, c), (c, a)] {
        let edge = sub(end, start);
        let offset = sub(point, start);
        outside |= dot(normal, cross(edge, offset)) < 0.;
        let t = (dot(offset, edge) / dot(edge, edge)).clamp(0., 1.);
        nearest = nearest.min(len(sub(offset, mul(edge, t))));
    }
    (
        if outside { nearest } else { signed.abs() },
        signed.signum(),
    )
}
fn pad_gap(points: &[Point], thumb: &[Face], index: &[Face]) -> f64 {
    let mut result = f64::INFINITY;
    for (source, target) in [(thumb, index), (index, thumb)] {
        let mut closest = f64::INFINITY;
        let mut near = f64::INFINITY;
        let ids: HashSet<_> = source.iter().flatten().copied().collect();
        for i in ids {
            let mut depth = f64::INFINITY;
            for tri in target {
                let (gap, sign) = distance(points[i], tri.map(|id| points[id]));
                if gap < depth.abs() {
                    depth = sign * gap;
                }
            }
            if depth.abs() < closest.abs() {
                closest = depth;
            }
            if depth.abs() < 3. {
                near = near.min(depth);
            }
        }
        result = result.min(closest).min(near);
    }
    result
}
fn turns(body: &Body, name: &str, frames: &[Vec<Point>]) {
    let mut ids = body.parts[name].clone();
    if name.starts_with("hand") {
        ids.extend(
            body.parts["forearms"]
                .iter()
                .filter(|&&i| (body.points[i][0] > 0.) == name.ends_with("_l")),
        );
    }
    let faces = surface(body, &ids);
    connected(&faces);
    for frame in frames {
        assert!(adjacency(frame, &faces).values().all(|&v| v < 100.));
    }
}

fn count(body: &Body, path: &Path) -> Result<()> {
    let frames = [1.2, 1.75, 2.25, 2.8, 3.56]
        .map(|t| frame(path, "count", t))
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    turns(body, "sleeve_l", &frames);
    for name in ["hand_l", "glove_l"] {
        turns(body, name, &frames);
        let mut span = vec![];
        for (k, pose) in frames.iter().enumerate() {
            let row = |bone: &str| {
                body.parts[name]
                    .iter()
                    .filter(|&&i| {
                        body.rig.weights[i]
                            .iter()
                            .any(|(b, w)| b == bone && *w >= 1.)
                    })
                    .map(|&i| pose[i])
                    .collect::<Vec<_>>()
            };
            span.push(len(sub(
                average(&row("thumb_3_l")),
                average(&row("index_3_l")),
            )));
            for (i, digit) in ["index", "middle", "ring", "pinky"].iter().enumerate() {
                let tip = row(&format!("{digit}_3_l"))
                    .iter()
                    .map(|p| p[1])
                    .fold(f64::NEG_INFINITY, f64::max);
                let base = average(&row(&format!("{digit}_1_l")))[1];
                assert_eq!(tip - base > 34., i <= k, "{name} {digit} {k}");
            }
        }
        assert!(span[4] - span[3] > 25.);
    }
    Ok(())
}

fn walk(body: &Body, path: &Path) -> Result<()> {
    for (side, offset) in [("l", 0.), ("r", 0.5)] {
        let ids = &body.parts[&format!("boot_{side}")];
        let ball: Vec<_> = ids
            .iter()
            .copied()
            .filter(|&i| body.points[i][1] < 0.1 && body.points[i][2] > 100.)
            .collect();
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        for phase in [0.13, 0.26, 0.37, 0.49, 0.56, 0.76] {
            let pose = frame(path, "walk_f", ((phase + offset) % 1.) * 1.08)?;
            let floor = ids
                .iter()
                .map(|&i| pose[i][1])
                .fold(f64::INFINITY, f64::min);
            if phase < 0.6 {
                assert!(floor.abs() < 1.25);
                let anchor = ball.iter().map(|&i| pose[i][2]).sum::<f64>() / number(ball.len())
                    + 1280. * phase;
                low = low.min(anchor);
                high = high.max(anchor);
            } else {
                assert!(floor > 35.);
            }
        }
        assert!(high - low < 1.25);
    }
    Ok(())
}
#[test]
#[ignore = "requires release mesh_do and installed LFS character"]
fn motion() -> Result<()> {
    let body = Body::build()?;
    let path = genos_tools::root().join("assets/characters/dunlin/dunlin.gmesh");
    let frames = [
        frame(&path, "precision", 1.16)?,
        frame(&path, "precision", 2.)?,
    ];
    turns(&body, "sleeve_r", &frames);
    for name in ["hand_r", "glove_r"] {
        turns(&body, name, &frames);
        let pad = |bone: &str| {
            surface(
                &body,
                &body.parts[name]
                    .iter()
                    .copied()
                    .filter(|&i| {
                        body.rig.weights[i]
                            .iter()
                            .any(|(b, w)| b == bone && *w >= 1.)
                    })
                    .collect::<Vec<_>>(),
            )
        };
        let index = pad("index_3_r");
        let thumb = pad("thumb_3_r");
        assert!(breadth(&body.points, &thumb) > 1.19 * breadth(&body.points, &index));
        assert!(pad_gap(&frames[0], &thumb, &index) > 24.);
        assert!(pad_gap(&frames[1], &thumb, &index).abs() < 0.95);
    }
    count(&body, &path)?;
    walk(&body, &path)
}

// Try each facet and in-plane edge as axes of a tight oriented box.
// The middle dimension measures the pad across its local frame.
fn breadth(points: &[Point], faces: &[Face]) -> f64 {
    let ids: HashSet<_> = faces.iter().flatten().copied().collect();
    let mut smallest = f64::INFINITY;
    let mut width = 0.;
    for face in faces {
        let [a, b, c] = face.map(|i| points[i]);
        let normal = unit(cross(sub(b, a), sub(c, a)));
        for axis in [sub(b, a), sub(c, a), sub(c, b)].map(unit) {
            let mut size = [normal, axis, cross(normal, axis)].map(|dir| {
                let mut low = f64::INFINITY;
                let mut high = f64::NEG_INFINITY;
                for &i in &ids {
                    let value = dot(points[i], dir);
                    low = low.min(value);
                    high = high.max(value);
                }
                high - low
            });
            size.sort_by(f64::total_cmp);
            let volume = size.iter().product();
            if volume < smallest {
                smallest = volume;
                width = size[1];
            }
        }
    }
    width
}
