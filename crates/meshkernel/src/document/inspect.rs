//! Document commands: inspect.

#[allow(clippy::wildcard_imports, reason = "handlers share the parent's helpers")]
use super::*;

/// The evaluator's faults as JSON.
pub(super) fn fault_values(faults: &[crate::surface_quality::Fault]) -> Value {
    array(
        faults
            .iter()
            .map(|f| {
                object([
                    ("kind", string(f.kind)),
                    ("at", array(f.at.iter().map(|x| float(*x)).collect())),
                    ("part", f.part.clone().map_or(Value::Null, string)),
                    ("vertices", size(f.vertices)),
                    ("length", float(f.length)),
                    ("peak_degrees", float(f.peak_degrees)),
                    ("severity", string(f.severity)),
                ])
            })
            .collect(),
    )
}

/// A surface-quality profile's thresholds; an unlimited count is null.
pub(super) fn thresholds(p: &crate::surface_quality::Profile) -> Value {
    let limit = |n: usize| {
        if n == usize::MAX {
            Value::Null
        } else {
            size(n)
        }
    };
    object([
        ("rough_degrees", float(p.rough_degrees)),
        ("p95_degrees", float(p.p95_degrees)),
        ("max_ridges", limit(p.max_ridges)),
        ("max_crescents", limit(p.max_crescents)),
        ("max_bumps", limit(p.max_bumps)),
        ("lines_allowed", genos_json::bool(p.lines_allowed)),
        ("band_p95_degrees", float(p.band_p95_degrees)),
        ("max_bands", limit(p.max_bands)),
    ])
}

/// The heat-map PNG for `surface_quality`, when `png` is given.
pub(super) fn quality_heat(
    mesh: &Mesh,
    command: &Value,
    profile: &crate::surface_quality::Profile,
    scope: &crate::surface_quality::Scope,
) -> Result<(), String> {
    if let Some(path) = command.get("png").and_then(Value::as_str) {
        let (yaw, pitch) = (number(command, "yaw", 0.0)?, number(command, "pitch", 0.0)?);
        let mut camera = mesh.frame(&std::collections::BTreeSet::new(), yaw, pitch);
        if command.get("center").is_some() {
            camera.center = vec3(command, "center", [0.0; 3])?;
            camera.extent = number(command, "extent", camera.extent)?;
        }
        let size = usize::try_from(count(command, "size", 768)?).unwrap_or(768);
        let (values, top) = match command.get("heat").and_then(Value::as_str) {
            None | Some("lumps") => (
                mesh.roughness_at(scope.scale, scope.laplacian),
                profile.rough_degrees * 3.0,
            ),
            Some("bands") => (
                mesh.band_relief(scope.band_scale),
                profile.band_p95_degrees.min(30.0) * 3.0,
            ),
            Some(other) => return Err(format!("heat is lumps or bands, not {other}")),
        };
        let png = mesh.heat_png(&camera, size.clamp(64, 2048), &values, top);
        std::fs::write(path, png).map_err(|e| format!("could not write {path}: {e}"))?;
    }
    Ok(())
}

/// The opt-in surface-quality evaluator: a profile (organic, stylised or
/// `hard_surface`), any threshold overridden, scoped by part, excluded
/// parts and the mask.
/// Narrow a quality check to the selection (`selection: true`) and/or a
/// ball (`ball: {center, radius}`), on top of any part, so a pass on one
/// feature is judged on that feature and not watered down by the whole mesh.
pub(super) fn quality_region(
    mesh: &Mesh,
    command: &Value,
    only: Option<std::collections::BTreeSet<u64>>,
) -> Result<Option<std::collections::BTreeSet<u64>>, String> {
    let mut only = only;
    let mut narrow = |set: std::collections::BTreeSet<u64>| {
        only = Some(match only.take() {
            Some(old) => old.intersection(&set).copied().collect(),
            None => set,
        });
    };
    if command.get("selection").and_then(Value::as_bool) == Some(true) {
        if mesh.selection.vertices.is_empty() {
            return Err("selection: true, but nothing is selected".into());
        }
        narrow(mesh.selection.vertices.clone());
    }
    if let Some(name) = command.get("group").and_then(Value::as_str) {
        narrow(mesh.group_members(name)?);
    }
    if let Some(ball) = command.get("ball") {
        let center = vec3(ball, "center", [0.0; 3])?;
        let radius = ball.get("radius").and_then(Value::as_f64).ok_or("ball is {center, radius}")?;
        narrow(
            mesh.model
                .vertices
                .iter()
                .filter(|(_, p)| crate::vec3::length(crate::vec3::sub(**p, center)) <= radius)
                .map(|(v, _)| *v)
                .collect(),
        );
    }
    Ok(only)
}

/// A list of `[right, up]` view offsets under `key`.
pub(super) fn view_points(command: &Value, key: &str) -> Result<Vec<[f64; 2]>, String> {
    command
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{key} is a list of [right, up] points"))?
        .iter()
        .map(|p| match p.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).as_deref() {
            Some(&[x, y]) => Ok([x, y]),
            _ => Err(format!("each {key} point is [right, up]")),
        })
        .collect()
}

/// Points traced for an outline: `[right, up]` in the view given by yaw,
/// pitch and center, or, with `region`, pixels on that region's reference
/// image carried into its view; with `mirror`, one half of each (the
/// outline from the centre line round one side back to it, the parting from
/// one end to the centre line), the other half mirrored.
pub(super) struct Traced {
    pub(super) camera: crate::shade::Camera,
    pub(super) outline: Vec<[f64; 2]>,
    pub(super) parting: Option<Vec<[f64; 2]>>,
}

pub(super) fn traced_points(mesh: &Mesh, command: &Value) -> Result<Traced, String> {
    let mirror = command.get("mirror").and_then(Value::as_bool) == Some(true);
    let stored = command.get("region").and_then(Value::as_str).and_then(|n| mesh.regions.get(n)).and_then(|r| r.outline.as_ref());
    let mut outline = match (command.get("outline"), stored) {
        (None, Some(s)) => s.points.clone(),
        _ => view_points(command, "outline")?,
    };
    let mut parting = if command.get("parting").is_some() { Some(view_points(command, "parting")?) } else { None };
    let camera = if let Some(name) = command.get("region").and_then(Value::as_str) {
        let region = mesh.regions.get(name).ok_or_else(|| format!("no region {name}"))?;
        let path = region.reference.as_deref().ok_or_else(|| format!("region {name} has no reference image"))?;
        let size = crate::trace::image_size(path)?;
        let carry = |pts: &[[f64; 2]]| pts.iter().map(|p| crate::trace::pixel_to_view(region, size, *p)).collect::<Vec<_>>();
        outline = carry(&outline);
        parting = parting.map(|p| carry(&p));
        crate::shade::Camera { yaw: region.yaw, pitch: region.pitch, center: region.center, extent: region.radius }
    } else {
        crate::shade::Camera {
            yaw: number(command, "yaw", 0.0)?,
            pitch: number(command, "pitch", 0.0)?,
            center: vec3(command, "center", [0.0; 3])?,
            extent: 1.0,
        }
    };
    if mirror {
        outline = crate::trace::mirror_outline(&outline);
        parting = parting.map(|p| crate::trace::mirror_line(&p));
    }
    Ok(Traced { camera, outline, parting })
}

/// The faces whose silhouette `outline_fit` measures: a part's, else the
/// selected faces, else the faces wholly inside the selected vertices.
pub(super) fn fit_faces(mesh: &Mesh, command: &Value) -> Result<std::collections::BTreeSet<u64>, String> {
    let within = |set: &std::collections::BTreeSet<u64>| -> std::collections::BTreeSet<u64> {
        mesh.model.faces.iter().filter(|(_, c)| c.iter().all(|v| set.contains(v))).map(|(f, _)| *f).collect()
    };
    let faces = if let Some(name) = command.get("part").and_then(Value::as_str) {
        within(&mesh.parts.get(name).ok_or_else(|| format!("no part {name}"))?.vertices)
    } else if mesh.selection.faces.is_empty() {
        within(&mesh.selection.vertices)
    } else {
        mesh.selection.faces.clone()
    };
    if faces.is_empty() {
        return Err("the feature needs faces: select them or name a part".into());
    }
    Ok(faces)
}

pub(super) fn outline_fit_command(mesh: &Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "region", "outline", "mirror", "part", "visible", "strict", "radius", "grid", "png", "size", "yaw", "pitch", "center"])?;
    let traced = traced_points(mesh, command)?;
    let region = command.get("region").and_then(Value::as_str).and_then(|n| mesh.regions.get(n));
    let radius = region.map_or(number(command, "radius", 0.1)?, |r| r.radius);
    let mut faces = fit_faces(mesh, command)?;
    if command.get("visible").and_then(Value::as_bool) == Some(true) {
        faces = mesh.visible_faces(&traced.camera, &faces);
    }
    // A selection that is the lasso of this very outline fits it by
    // construction: the number says nothing about the mesh.
    let lassoed = mesh.lasso_faces(&traced.camera, &traced.outline);
    let shared = faces.intersection(&lassoed).count();
    let union = faces.union(&lassoed).count().max(1);
    let circular = command.get("part").is_none() && shared * 10 >= union * 9;
    if circular && command.get("strict").and_then(Value::as_bool) == Some(true) {
        return Err("the selected faces are the lasso of this same outline, so the fit is circular: fit a part (`part`, with `visible` for what shows) or faces picked another way".into());
    }
    let grid = usize::try_from(count(command, "grid", 256)?).unwrap_or(256);
    let fit = mesh.outline_fit(&traced.camera, radius, &traced.outline, &faces, grid)?;
    let mut written = Value::Null;
    if let Some(path) = command.get("png").and_then(Value::as_str) {
        let region = region.ok_or("png needs a region")?;
        let spec = region_focus(region, usize::try_from(count(command, "size", 400)?).unwrap_or(400));
        let mut lines = vec![(traced.outline.clone(), true, [255, 40, 40])];
        lines.extend(mesh.faces_outline(&traced.camera, &faces).into_iter().map(|s| (s.to_vec(), false, [40, 220, 255])));
        std::fs::write(path, mesh.focus_png_marked(&spec, &lines)?).map_err(|e| format!("could not write {path}: {e}"))?;
        written = string(path);
    }
    let four = |b: [f64; 4]| array(b.iter().map(|v| float(*v)).collect());
    Ok(object([
        ("iou", float(fit.iou)),
        ("width_ratio", float(fit.width_ratio)),
        ("height_ratio", float(fit.height_ratio)),
        ("area_ratio", float(fit.area_ratio)),
        ("offset", array(vec![float(fit.offset[0]), float(fit.offset[1])])),
        ("mesh_box", four(fit.mesh_box)),
        ("reference_box", four(fit.reference_box)),
        ("faces", size(faces.len())),
        ("circular", Value::Bool(circular)),
        (
            "warning",
            if circular {
                string("CIRCULAR: the selected faces are the lasso of this same outline, so this fit says nothing about the mesh; fit a part (`part`, with `visible` for what shows) or faces picked another way")
            } else {
                Value::Null
            },
        ),
        ("png", written),
    ]))
}

/// A view point `[right, up]` in `camera` as a world point on the plane
/// through the region's centre facing the view.
pub(super) fn view_to_world(camera: &crate::shade::Camera, at: [f64; 2]) -> [f64; 3] {
    let (right, up, _) = camera.axes();
    [0, 1, 2].map(|k| camera.center[k] + right[k] * at[0] + up[k] * at[1])
}

pub(super) fn world_to_view(camera: &crate::shade::Camera, p: [f64; 3]) -> [f64; 2] {
    let (right, up, _) = camera.axes();
    let d = crate::vec3::sub(p, camera.center);
    [crate::vec3::dot(d, right), crate::vec3::dot(d, up)]
}

/// Landmarks named on a region's reference, in the image's own pixels, and
/// the conversion between those pixels and the region's view and world.
/// `landmark_set` (one `name` and `pixel`, or `landmarks` as a map of name to
/// pixel), `landmark_get`, `landmark_clear` (a `name`, or all),
/// `pixel_to_world` (`points` as pixels) and `world_to_pixel` (`points` as
/// world positions). World positions are on the plane through the region's
/// centre that faces the view: a pixel has no depth.
pub(super) fn landmark_command(mesh: &mut Mesh, which: &str, command: &Value) -> Result<Value, String> {
    only(command, &["command", "region", "name", "pixel", "landmarks", "points"])?;
    let region_name = text(command, "region")?.to_owned();
    let region = mesh.regions.get(&region_name).cloned().ok_or_else(|| format!("no region {region_name}"))?;
    let path = region.reference.as_deref().ok_or_else(|| format!("region {region_name} has no reference image"))?;
    let dims = crate::trace::image_size(path)?;
    let camera = crate::shade::Camera { yaw: region.yaw, pitch: region.pitch, center: region.center, extent: region.radius };
    let pair = |v: &Value, what: &str| -> Result<[f64; 2], String> {
        match v.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).as_deref() {
            Some(&[x, y]) => Ok([x, y]),
            _ => Err(format!("{what} is [x, y] in the reference's pixels")),
        }
    };
    let describe = |name: &str, pixel: [f64; 2]| {
        let view = crate::trace::pixel_to_view(&region, dims, pixel);
        object([
            ("name", string(name)),
            ("pixel", array(vec![float(pixel[0]), float(pixel[1])])),
            ("view", array(vec![float(view[0]), float(view[1])])),
            ("world", array(view_to_world(&camera, view).iter().map(|c| float(*c)).collect())),
        ])
    };
    match which {
        "landmark_set" => {
            let mut given: Vec<(String, [f64; 2])> = Vec::new();
            if let Some(pairs) = command.get("landmarks") {
                let Value::Object(pairs) = pairs else { return Err("landmarks is a map of name to [x, y] pixels".into()) };
                for (n, p) in pairs {
                    given.push((n.clone(), pair(p, n)?));
                }
            }
            if let Some(n) = command.get("name").and_then(Value::as_str) {
                given.push((n.to_owned(), pair(command.get("pixel").ok_or("landmark_set with a name needs pixel")?, n)?));
            }
            if given.is_empty() {
                return Err("landmark_set needs name and pixel, or landmarks".into());
            }
            let entry = mesh.regions.get_mut(&region_name).ok_or("region vanished")?;
            for (n, p) in &given {
                entry.landmarks.insert(n.clone(), *p);
            }
            Ok(object([("landmarks", array(given.iter().map(|(n, p)| describe(n, *p)).collect())), ("count", size(entry.landmarks.len()))]))
        }
        "landmark_get" => Ok(object([("landmarks", array(region.landmarks.iter().map(|(n, p)| describe(n, *p)).collect()))])),
        "landmark_clear" => {
            let entry = mesh.regions.get_mut(&region_name).ok_or("region vanished")?;
            match command.get("name").and_then(Value::as_str) {
                Some(n) => {
                    entry.landmarks.remove(n).ok_or_else(|| format!("no landmark {n}"))?;
                }
                None => entry.landmarks.clear(),
            }
            Ok(object([("count", size(entry.landmarks.len()))]))
        }
        "pixel_to_world" => {
            let points = command.get("points").and_then(Value::as_array).ok_or("pixel_to_world needs points as [x, y] pixels")?;
            let mut out = Vec::new();
            for p in points {
                let pixel = pair(p, "a point")?;
                let view = crate::trace::pixel_to_view(&region, dims, pixel);
                out.push(object([("view", array(vec![float(view[0]), float(view[1])])), ("world", array(view_to_world(&camera, view).iter().map(|c| float(*c)).collect()))]));
            }
            Ok(object([("points", array(out))]))
        }
        _ => {
            let points = command.get("points").and_then(Value::as_array).ok_or("world_to_pixel needs points as [x, y, z] world positions")?;
            let mut out = Vec::new();
            for p in points {
                let w: Vec<f64> = p.as_array().map_or_default(|a| a.iter().filter_map(Value::as_f64).collect());
                let [x, y, z] = w[..] else { return Err("a world point is [x, y, z]".into()) };
                let view = world_to_view(&camera, [x, y, z]);
                let pixel = crate::trace::view_to_pixel(&region, dims, view);
                out.push(object([("view", array(vec![float(view[0]), float(view[1])])), ("pixel", array(vec![float(pixel[0]), float(pixel[1])]))]));
            }
            Ok(object([("points", array(out))]))
        }
    }
}

/// A whole pixel index from a JSON number (negative reads as 0).
pub(super) fn pixel_index(value: f64) -> usize {
    format!("{:.0}", value.max(0.0).round()).parse().unwrap_or(0)
}

pub(super) fn pixel_numbers(value: &Value, what: &str, want: usize) -> Result<Vec<usize>, String> {
    let list: Vec<usize> = value.as_array().map_or_else(Vec::new, |items| items.iter().filter_map(Value::as_f64).map(pixel_index).collect());
    if list.len() == want {
        Ok(list)
    } else {
        Err(format!("{what} is {want} numbers in image pixels"))
    }
}

pub(super) fn pixel_boxes(command: &Value, key: &str) -> Result<Vec<[usize; 4]>, String> {
    let Some(list) = command.get(key) else { return Ok(Vec::new()) };
    let items = list.as_array().ok_or_else(|| format!("{key} is a list of [x0, y0, x1, y1] pixel boxes"))?;
    items
        .iter()
        .map(|item| {
            let n = pixel_numbers(item, &format!("each {key} box [x0, y0, x1, y1]"), 4)?;
            Ok([n[0], n[1], n[2], n[3]])
        })
        .collect()
}

pub(super) fn round_json(r: &crate::conform_warp::Round, scale: f64) -> Value {
    object([
        ("views", array(r.views.iter().map(|v| object([("p95", float(v.p95 * scale)), ("max", float(v.max * scale)), ("mean_abs", float(v.mean_abs * scale))])).collect())),
        ("pins", r.pins.map_or(Value::Null, |p| object([("mean", float(p[0] * scale)), ("max", float(p[1] * scale))]))),
        ("ring_roughness", object([("mean_deg", float(r.roughness[0])), ("max_deg", float(r.roughness[1]))])),
        ("ripple_deg", float(r.ripple)),
        ("ripple_excess_deg", float(r.ripple_excess)),
        ("moved_max", float(r.moved_max * scale)),
        ("kept", Value::Bool(r.kept)),
    ])
}

/// The vertices inside `ripple_box` (`[min, max]` world), for the ripple guard.
pub(super) fn ripple_box_of(mesh: &Mesh, command: &Value) -> Result<Option<std::collections::BTreeSet<u64>>, String> {
    let Some(b) = command.get("ripple_box") else { return Ok(None) };
    let (lo, hi) = (vec3(b, "min", [0.0; 3])?, vec3(b, "max", [0.0; 3])?);
    Ok(Some(mesh.model.vertices.iter().filter(|(_, p)| (0..3).all(|k| p[k] >= lo[k] && p[k] <= hi[k])).map(|(v, _)| *v).collect()))
}

/// `conform_warp`: warp every in-scope vertex toward the reference outlines of
/// one or more views (and landmark pins), so the whole volume follows and
/// curved surfaces stay curved. Reports each round's numbers, in mm.
pub(super) fn conform_warp_command(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "views", "pins", "rounds", "strength", "tolerance", "locked", "locked_part", "ripple_box", "ripple_tolerance", "base_window", "detail_reach", "pull", "detail_pull", "part", "all", "unit_scale", "spans", "scope"])?;
    let scope = scope_of(command)?;
    let items = command.get("views").and_then(Value::as_array).ok_or("conform_warp needs views: a list of {region, outline} (outline in the reference's pixels)")?;
    let scale = number(command, "unit_scale", 1000.0)?;
    let faces: std::collections::BTreeSet<u64> = if command.get("all").and_then(Value::as_bool) == Some(true) { mesh.model.faces.keys().copied().collect() } else { fit_faces(mesh, command)? };
    let mut views = Vec::new();
    let mut regions: Vec<Option<String>> = Vec::new();
    for item in items {
        only(item, &["region", "outline", "mirror", "ignore", "yaw", "pitch", "center", "radius", "reach", "step"])?;
        let traced = traced_points(mesh, item)?;
        let region = item.get("region").and_then(Value::as_str).and_then(|n| mesh.regions.get(n));
        let radius = region.map_or(number(item, "radius", 0.1)?, |r| r.radius);
        regions.push(item.get("region").and_then(Value::as_str).map(str::to_owned));
        // The region's landmarks name the spans and its stored ignore boxes
        // apply, as in outline_deviation, so `spans` can target a named span.
        let mut landmarks: Vec<(String, [f64; 2])> = Vec::new();
        if let Some((r, path)) = region.and_then(|r| r.reference.as_deref().map(|p| (r, p))) {
            if !r.landmarks.is_empty() {
                let dims = crate::trace::image_size(path)?;
                landmarks = r.landmarks.iter().map(|(n, p)| (n.clone(), crate::trace::pixel_to_view(r, dims, *p))).collect();
            }
        }
        let ignore = match (item.get("ignore"), region.and_then(|r| r.outline.as_ref())) {
            (None, Some(s)) => s.ignore.clone(),
            _ => view_boxes(item, "ignore")?,
        };
        views.push(crate::conform_warp::View {
            camera: traced.camera,
            radius,
            outline: traced.outline,
            options: crate::contour_deviation::Options {
                grid: 768,
                step: number(item, "step", radius / 150.0)?,
                reach: number(item, "reach", radius * 0.4)?,
                ignore,
                spans: Vec::new(),
                landmarks,
                landmark_reach: radius * 0.12,
                vertex_reach: radius / 40.0,
                scale,
                unit: "mm".into(),
            },
        });
    }
    let mut pins = Vec::new();
    for p in command.get("pins").and_then(Value::as_array).map_or(&[][..], |a| a) {
        only(p, &["vertex", "view", "pixel", "landmark"])?;
        let vertex = u64::from(count(p, "vertex", 0)?);
        let view = usize::try_from(count(p, "view", 0)?).unwrap_or(0);
        let name = regions.get(view).and_then(Option::as_ref).ok_or_else(|| format!("pin view {view} has no region: pins need a view with a region"))?;
        let region = mesh.regions.get(name).ok_or_else(|| format!("no region {name}"))?;
        let reference = region.reference.as_deref().ok_or_else(|| format!("region {name} has no reference image"))?;
        let dims = crate::trace::image_size(reference)?;
        let pixel = if let Some(l) = p.get("landmark").and_then(Value::as_str) {
            *region.landmarks.get(l).ok_or_else(|| format!("region {name} has no landmark {l}"))?
        } else {
            let n: Vec<f64> = p.get("pixel").and_then(Value::as_array).map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_f64).collect());
            let [x, y] = n[..] else { return Err("a pin needs a landmark name or a pixel [x, y]".into()) };
            [x, y]
        };
        pins.push(crate::conform_warp::Pin { vertex, view, target: crate::trace::pixel_to_view(region, dims, pixel) });
    }
    let mut locked: std::collections::BTreeSet<u64> = if command.get("locked").is_some() { ids(command, "locked")?.into_iter().collect() } else { std::collections::BTreeSet::new() };
    if let Some(name) = command.get("locked_part").and_then(Value::as_str) {
        locked.extend(mesh.parts.get(name).ok_or_else(|| format!("no part {name}"))?.vertices.iter().copied());
    }
    let radius = views.iter().map(|v| v.radius).fold(0.0, f64::max);
    let params = crate::conform_warp::Params {
        rounds: usize::try_from(count(command, "rounds", 6)?).unwrap_or(6).min(40),
        strength: number(command, "strength", 0.8)?,
        tolerance: number(command, "tolerance", 0.004)?,
        locked,
        ripple_scope: ripple_box_of(mesh, command)?,
        ripple_tolerance: number(command, "ripple_tolerance", 0.75)?,
        base_window: number(command, "base_window", radius * 0.25)?,
        detail_reach: number(command, "detail_reach", radius * 0.1)?,
        pull: number(command, "pull", 0.05)?,
        detail_pull: number(command, "detail_pull", 1.0)?,
        only_spans: match command.get("spans").and_then(Value::as_array) {
            Some(list) => Some(
                list.iter()
                    .map(|v| {
                        v.as_str()
                            .map(str::to_owned)
                            .ok_or("spans is a list of span names")
                    })
                    .collect::<Result<_, _>>()?,
            ),
            None => None,
        },
        region: scope,
    };
    let report = mesh.conform_warp(&views, &pins, &faces, &params)?;
    Ok(object([
        ("before", round_json(&report.before, scale)),
        ("rounds", array(report.rounds.iter().map(|r| round_json(r, scale)).collect())),
        ("stopped", string(&report.stopped)),
        ("note", string("every in-scope vertex moved by the displacement of least bending energy that pulls the silhouette vertices to the outlines in each view plane and the pins to their targets; locked vertices stayed; each round was scored with outline_deviation, pins, and ring roughness; a round that made the worst view worse was undone")),
    ]))
}

/// `scope`: {sphere: [x, y, z, r]} or {box: {min, max}}, with `falloff`
/// (world units, default 0): the warp moves only inside it, fading out
/// across the band.
fn scope_of(command: &Value) -> Result<Option<crate::warp_scope::Scope>, String> {
    let Some(given) = command.get("scope") else { return Ok(None) };
    let falloff = number(given, "falloff", 0.0)?;
    let shape = if let Some(sphere) = given.get("sphere") {
        let list: Vec<f64> = sphere.as_array().map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_f64).collect());
        let [cx, cy, cz, radius] = list[..] else { return Err("scope sphere is [x, y, z, radius]".into()) };
        crate::warp_scope::Shape::Sphere { center: [cx, cy, cz], radius }
    } else if let Some(b) = given.get("box") {
        crate::warp_scope::Shape::Box { min: vec3(b, "min", [0.0; 3])?, max: vec3(b, "max", [0.0; 3])? }
    } else {
        return Err("scope is {sphere: [x, y, z, r]} or {box: {min, max}}, with falloff".into());
    };
    Ok(Some(crate::warp_scope::Scope { shape, falloff }))
}

/// `ripple_report`: a multi-scale ripple and banding measure over a scope,
/// worst vertices, and an optional heat png from a region's view.
pub(super) fn ripple_report_command(mesh: &Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "part", "all", "scales", "limit", "top", "region", "png", "size", "within", "exclude_intended", "exclude_openings", "exclude_parts"])?;
    let scope: std::collections::BTreeSet<u64> = if command.get("all").and_then(Value::as_bool) == Some(true) {
        mesh.model.vertices.keys().copied().collect()
    } else if let Some(name) = command.get("part").and_then(Value::as_str) {
        mesh.parts.get(name).ok_or_else(|| format!("no part {name}"))?.vertices.clone()
    } else if mesh.selection.vertices.is_empty() {
        return Err("ripple_report needs a scope: select vertices, name a part, or all: true".into());
    } else {
        mesh.selection.vertices.clone()
    };
    let scales: Vec<f64> = if command.get("scales").is_some() { ids_f64(command, "scales")? } else { vec![0.004, 0.008, 0.016, 0.032] };
    let limit = number(command, "limit", 4.0)?;
    let mut scope = scope;
    if let Some(names) = command.get("exclude_parts").and_then(Value::as_array) {
        for name in names {
            let name = name.as_str().ok_or("exclude_parts lists part names")?;
            let part = mesh.parts.get(name).ok_or_else(|| format!("no part {name}"))?;
            scope.retain(|v| !part.vertices.contains(v));
        }
    }
    let mut seeds = std::collections::BTreeSet::new();
    if command.get("exclude_intended").and_then(Value::as_bool) == Some(true) {
        seeds.extend(mesh.feature_zone());
    }
    if command.get("exclude_openings").and_then(Value::as_bool) == Some(true) {
        seeds.extend(mesh.boundary_edges().into_iter().flatten());
    }
    let ripple = mesh.ripple_excluding(&scope, &scales, &seeds);
    let top = usize::try_from(count(command, "top", 6)?).unwrap_or(6);
    let mut worst: Vec<(f64, u64, usize)> = ripple.per_vertex.iter().flat_map(|(v, a)| a.iter().enumerate().map(move |(k, x)| (*x, *v, k))).collect();
    worst.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut seen = std::collections::BTreeSet::new();
    let worst: Vec<_> = worst.into_iter().filter(|w| seen.insert(w.1)).take(top).collect();
    let mut written = Value::Null;
    if let Some(path) = command.get("png").and_then(Value::as_str) {
        let name = text(command, "region")?;
        let region = mesh.regions.get(name).ok_or_else(|| format!("no region {name}"))?;
        let camera = crate::shade::Camera { yaw: region.yaw, pitch: region.pitch, center: region.center, extent: region.radius };
        let (right, up, toward) = camera.axes();
        let side_px = usize::try_from(count(command, "size", 1024)?).unwrap_or(1024).clamp(64, 1024);
        let normals = mesh.normals_at(&scope);
        let half = region.radius / 120.0;
        let mut marks: Vec<crate::regions::Mark> = Vec::new();
        for (v, angles) in &ripple.per_vertex {
            let (Some(p), Some(n)) = (mesh.model.vertices.get(v), normals.get(v)) else { continue };
            if crate::vec3::dot(*n, toward) < 0.1 {
                continue;
            }
            let d = crate::vec3::sub(*p, region.center);
            let at = [crate::vec3::dot(d, right), crate::vec3::dot(d, up)];
            let level = (angles.iter().copied().fold(0.0, f64::max) / (2.0 * limit)).clamp(0.0, 1.0);
            let shade = |k: f64| (0..=255_u8).rev().find(|c| f64::from(*c) <= k * 255.0).unwrap_or(0);
            let colour = [shade(level * 2.0), shade((1.0 - level) * 2.0), 0];
            marks.push((vec![[at[0] - half, at[1]], [at[0] + half, at[1]]], false, colour));
            marks.push((vec![[at[0], at[1] - half], [at[0], at[1] + half]], false, colour));
        }
        std::fs::write(path, mesh.focus_png_annotated(&region_focus(region, side_px), &marks, 1, &[])?).map_err(|e| format!("could not write {path}: {e}"))?;
        written = string(path);
    }
    let flagged = |k: usize| ripple.per_vertex.values().filter(|a| a[k] > limit).count();
    let finest = ripple.finest_flagged(limit);
    let banded = ripple.index() > limit;
    Ok(object([
        ("scales", array(ripple.scales.iter().enumerate().map(|(k, s)| object([
            ("scale_mm", float(s.scale * 1000.0)),
            ("mean_deg", float(s.mean)),
            ("p95_deg", float(s.p95)),
            ("max_deg", float(s.max)),
            ("flagged", size(flagged(k))),
            ("scored", size(s.scored)),
            ("worst_at", s.worst.map_or(Value::Null, |(_, p)| array(p.iter().map(|c| float(*c)).collect()))),
        ])).collect())),
        ("index_deg", float(ripple.index())),
        ("finest_flagged_scale_mm", finest.map_or(Value::Null, |d| float(d * 1000.0))),
        ("limit_deg", float(limit)),
        ("banded", Value::Bool(banded)),
        ("worst", array(worst.iter().map(|(deg, v, k)| object([("vertex", id(*v)), ("deg", float(*deg)), ("scale_mm", float(scales[*k] * 1000.0))])).collect())),
        ("vertices", size(scope.len())),
        ("png", written),
        ("note", string("angle between each vertex normal and the mean normal of the scope's vertices within each scale, in degrees: large at the wavelength of a ripple or band; roughness (one ring) misses ripples spread over several rings")),
    ]))
}

pub(super) fn ids_f64(command: &Value, key: &str) -> Result<Vec<f64>, String> {
    command.get(key).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect()).filter(|v: &Vec<f64>| !v.is_empty()).ok_or_else(|| format!("{key} is a list of numbers"))
}

/// `outline_extract`: the silhouette of the subject in a reference image
/// (`path`, or a `region`'s reference) as an outline in the image's own
/// pixels, for `outline_fit`, `outline_deviation` and `select` by outline.
/// What is left out on purpose (`crop`, `erase`) is echoed back; `add` forces
/// boxes in, `seed` picks the piece under a pixel.
///
/// With `store: true` (needs `region`) the points, these settings and any
/// `ignore` view boxes are kept with the region; later `outline_deviation`,
/// `outline_fit` and `conform_warp` calls on that region that give no
/// `outline` (and no `ignore`) reuse them, so their numbers compare.
pub(super) fn outline_extract_command(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "path", "region", "threshold", "blur", "open", "simplify", "seed", "crop", "erase", "add", "store", "ignore"])?;
    let store = command.get("store").and_then(Value::as_bool) == Some(true);
    if command.get("ignore").is_some() && !store {
        return Err("ignore is kept only with store: true".into());
    }
    let path = match (command.get("path").and_then(Value::as_str), command.get("region").and_then(Value::as_str)) {
        (Some(p), _) => p.to_owned(),
        (None, Some(r)) => mesh.regions.get(r).ok_or_else(|| format!("no region {r}"))?.reference.clone().ok_or_else(|| format!("region {r} has no reference image"))?,
        _ => return Err("outline_extract needs a path or a region with a reference".into()),
    };
    let image = genos_load::decode_image(&std::fs::read(&path).map_err(|e| format!("could not read {path}: {e}"))?).map_err(|e| format!("{path}: {e:?}"))?;
    let (cols, rows) = (usize::try_from(image.width).unwrap_or(0), usize::try_from(image.height).unwrap_or(0));
    let mut lum = Vec::with_capacity(cols * rows);
    for y in 0..image.height {
        for x in 0..image.width {
            let [r, g, b, _] = image.pixel(x, y).unwrap_or([0; 4]);
            lum.push(0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b));
        }
    }
    let seed = command.get("seed").map(|v| pixel_numbers(v, "seed [x, y]", 2)).transpose()?.map(|n| [n[0], n[1]]);
    let crop = command.get("crop").map(|v| pixel_numbers(v, "crop [x0, y0, x1, y1]", 4)).transpose()?.map(|n| [n[0], n[1], n[2], n[3]]);
    let params = crate::silhouette::Params {
        threshold: number(command, "threshold", 25.0)?,
        blur: usize::try_from(count(command, "blur", 2)?).unwrap_or(2),
        open: usize::try_from(count(command, "open", 3)?).unwrap_or(3),
        simplify: number(command, "simplify", 3.0)?,
        seed,
        crop,
        erase: pixel_boxes(command, "erase")?,
        add: pixel_boxes(command, "add")?,
    };
    let found = crate::silhouette::extract(&lum, cols, rows, &params)?;
    let boxes = |list: &[[usize; 4]]| array(list.iter().map(|b| array(b.iter().map(|v| size(*v)).collect())).collect());
    let mut stored_in = Value::Null;
    if store {
        let name = command.get("region").and_then(Value::as_str).ok_or("store needs region")?;
        let ignore = view_boxes(command, "ignore")?;
        let mut extract = vec![
            ("threshold", float(params.threshold)),
            ("blur", size(params.blur)),
            ("open", size(params.open)),
            ("simplify", float(params.simplify)),
            ("crop", params.crop.map_or(Value::Null, |c| array(c.iter().map(|v| size(*v)).collect()))),
            ("erase", boxes(&params.erase)),
            ("add", boxes(&params.add)),
        ];
        if let Some(s) = params.seed {
            extract.push(("seed", array(vec![size(s[0]), size(s[1])])));
        }
        let region = mesh.regions.get_mut(name).ok_or_else(|| format!("no region {name}"))?;
        region.outline = Some(crate::regions::StoredOutline { points: found.points.clone(), extract: Value::Object(extract.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()), ignore });
        stored_in = string(name);
    }
    Ok(object([
        ("stored", stored_in),
        ("points", array(found.points.iter().map(|p| array(vec![float(p[0]), float(p[1])])).collect())),
        ("count", size(found.points.len())),
        ("area_px", size(found.area)),
        ("bbox", array(found.bbox.iter().map(|v| size(*v)).collect())),
        ("background", float(found.background)),
        ("image", array(vec![size(cols), size(rows)])),
        ("crop", params.crop.map_or(Value::Null, |c| array(c.iter().map(|v| size(*v)).collect()))),
        ("erase", boxes(&params.erase)),
        ("add", boxes(&params.add)),
        ("note", string("points are in the image's own pixels, ready for outline_fit, outline_deviation and select by outline; crop, erase and add are the only parts left out or forced in")),
    ]))
}

/// A list of `[min right, min up, max right, max up]` boxes under `key`.
pub(super) fn view_boxes(command: &Value, key: &str) -> Result<Vec<[f64; 4]>, String> {
    let Some(list) = command.get(key) else { return Ok(Vec::new()) };
    list.as_array()
        .ok_or_else(|| format!("{key} is a list of [min right, min up, max right, max up] boxes"))?
        .iter()
        .map(|b| match b.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).as_deref() {
            Some(&[a, b, c, d]) => Ok([a, b, c, d]),
            _ => Err(format!("each {key} box is [min right, min up, max right, max up]")),
        })
        .collect()
}

/// `outline_deviation`: the signed distance from the reference outline to
/// the mesh silhouette along the whole contour, in named spans, so the reply
/// says which part of the mesh is off and which way. Overlap is a second
/// number only: it is not a form gate.
#[expect(clippy::too_many_lines, reason = "one command: options in, report and overlay out")]
pub(super) fn outline_deviation_command(mesh: &Mesh, command: &Value) -> Result<Value, String> {
    only(
        command,
        &[
            "command", "region", "outline", "mirror", "part", "visible", "all", "radius", "grid", "step", "reach", "ignore", "spans", "tolerance", "top",
            "vertices", "vertex_reach", "landmarks", "landmark_reach", "unit", "unit_scale", "png", "size", "yaw", "pitch", "center",
        ],
    )?;
    let traced = traced_points(mesh, command)?;
    let region = command.get("region").and_then(Value::as_str).and_then(|n| mesh.regions.get(n));
    let radius = region.map_or(number(command, "radius", 0.1)?, |r| r.radius);
    let mut faces = if command.get("all").and_then(Value::as_bool) == Some(true) { mesh.model.faces.keys().copied().collect() } else { fit_faces(mesh, command)? };
    if command.get("visible").and_then(Value::as_bool) == Some(true) {
        faces = mesh.visible_faces(&traced.camera, &faces);
    }
    let (right, up, _) = traced.camera.axes();
    let mut spans = Vec::new();
    for item in command.get("spans").and_then(Value::as_array).map_or(&[][..], |a| a) {
        let name = item.get("name").and_then(Value::as_str).ok_or("each span needs a name")?;
        let boxed = if let Some(b) = item.get("box") {
            view_boxes(&object([("b", array(vec![b.clone()]))]), "b")?.first().copied().ok_or("a span box is [min right, min up, max right, max up]")?
        } else if let Some(r) = item.get("region").and_then(Value::as_str) {
            let r = mesh.regions.get(r).ok_or_else(|| format!("no region {r}"))?;
            let d = crate::vec3::sub(r.center, traced.camera.center);
            let c = [crate::vec3::dot(d, right), crate::vec3::dot(d, up)];
            [c[0] - r.radius, c[1] - r.radius, c[0] + r.radius, c[1] + r.radius]
        } else {
            return Err(format!("span {name} needs a box or a region"));
        };
        spans.push((name.to_owned(), boxed));
    }
    // Landmarks named on the region's reference name the spans, unless told not to.
    let mut landmarks: Vec<(String, [f64; 2])> = Vec::new();
    if command.get("landmarks").and_then(Value::as_bool) != Some(false) {
        if let Some((r, path)) = region.and_then(|r| r.reference.as_deref().map(|p| (r, p))) {
            if !r.landmarks.is_empty() {
                let dims = crate::trace::image_size(path)?;
                landmarks = r.landmarks.iter().map(|(n, p)| (n.clone(), crate::trace::pixel_to_view(r, dims, *p))).collect();
            }
        }
    }
    let grid = usize::try_from(count(command, "grid", 768)?).unwrap_or(768);
    let scale = number(command, "unit_scale", 1000.0)?;
    let options = crate::contour_deviation::Options {
        grid,
        step: number(command, "step", radius / 150.0)?,
        reach: number(command, "reach", radius * 0.4)?,
        ignore: match (command.get("ignore"), region.and_then(|r| r.outline.as_ref())) {
            (None, Some(s)) => s.ignore.clone(),
            _ => view_boxes(command, "ignore")?,
        },
        spans,
        landmarks,
        landmark_reach: number(command, "landmark_reach", radius * 0.12)?,
        vertex_reach: number(command, "vertex_reach", radius / 40.0)?,
        scale,
        unit: command.get("unit").and_then(Value::as_str).unwrap_or("mm").to_owned(),
    };
    let report = mesh.contour_deviation(&traced.camera, radius, &traced.outline, &faces, &options)?;
    let tolerance = number(command, "tolerance", 0.0)?;
    let pass = if tolerance > 0.0 { Value::Bool(report.p95 <= tolerance && report.max <= tolerance * 2.0) } else { Value::Null };
    let top = usize::try_from(count(command, "top", 8)?).unwrap_or(8);
    let with_vertices = command.get("vertices").and_then(Value::as_bool) == Some(true);
    let id = |v: u64| size(usize::try_from(v).unwrap_or(0));
    let span_json = |s: &crate::contour_deviation::SpanReport, rank: usize| {
        let mut fields = vec![
            ("rank", size(rank + 1)),
            ("span", string(&s.name)),
            ("says", string(&s.says)),
            ("worst", float(s.worst * scale)),
            ("mean", float(s.mean * scale)),
            ("samples", size(s.samples)),
            ("arc", float(s.arc * scale)),
            ("centre", array(vec![float(s.centre[0] * scale), float(s.centre[1] * scale)])),
            ("worst_at", array(vec![float(s.worst_at[0] * scale), float(s.worst_at[1] * scale)])),
            ("anchor", array(vec![float(s.anchor[0] * scale), float(s.anchor[1] * scale)])),
            ("extent", array(s.extent.iter().map(|v| float(*v * scale)).collect())),
            ("capped", size(s.capped)),
            ("vertex_count", size(s.vertices.len())),
        ];
        if with_vertices {
            fields.push(("vertices", array(s.vertices.iter().take(400).map(|v| id(*v)).collect())));
        }
        genos_json::Value::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
    };
    let mut written = Value::Null;
    if let Some(path) = command.get("png").and_then(Value::as_str) {
        let region = region.ok_or("png needs a region")?;
        let side_px = usize::try_from(count(command, "size", 1024)?).unwrap_or(1024).clamp(64, 1024);
        let spec = region_focus(region, side_px);
        let scale_px = if side_px >= 900 { 3 } else { 2 };
        let full = tolerance.max(options.reach / 12.0) * 3.0;
        let mut lines: Vec<crate::regions::Mark> = Vec::new();
        for pair in report.samples.windows(2) {
            let (Some(d), Some(_)) = (pair[0].deviation, pair[1].deviation) else { continue };
            let heat = (d.abs() / full).clamp(0.0, 1.0);
            let fade = |k: f64| (0..=255_u8).rev().find(|v| f64::from(*v) <= k * 255.0).unwrap_or(0);
            let colour = if d.abs() <= tolerance.max(options.reach / 60.0) {
                [0, 200, 60]
            } else if d >= 0.0 {
                [255, fade(0.85 * (1.0 - heat)), 0]
            } else {
                [fade(0.6 * (1.0 - heat)), fade(0.85 * (1.0 - heat)), 255]
            };
            lines.push((vec![pair[0].point, pair[1].point], false, colour));
        }
        let edge = |s: &crate::contour_deviation::Sample| s.deviation.filter(|_| !s.capped).map(|t| [s.point[0] + s.normal[0] * t, s.point[1] + s.normal[1] * t]);
        let mut edge_lines: Vec<crate::regions::Mark> = Vec::new();
        for pair in report.samples.windows(2) {
            if let (Some(a), Some(b)) = (edge(&pair[0]), edge(&pair[1])) {
                edge_lines.push((vec![a, b], false, [255, 255, 255]));
            }
        }
        // An arrow from where the mesh edge is to where the reference is: the
        // way the mesh must move. With no mesh edge in reach it points in from
        // the outline.
        let mut arrows: Vec<crate::regions::Mark> = Vec::new();
        let mut labels: Vec<crate::regions::Label> = Vec::new();
        let view_per_px = 2.0 * radius / f64::from(u32::try_from(side_px).unwrap_or(1));
        let mut placed: Vec<[f64; 4]> = Vec::new();
        let width_view = |text: &str| {
            let [w, _] = crate::bitmap_font::text_size(text, scale_px);
            f64::from(u32::try_from(w).unwrap_or(0)) / f64::from(u32::try_from(side_px).unwrap_or(1)) * 2.0 * radius
        };
        for (k, s) in report.spans.iter().take(top.min(9)).enumerate() {
            let capped = s.capped > 0 && s.worst.abs() >= options.reach * 0.999;
            let tip = s.anchor;
            let tail = if capped {
                let away = if s.worst < 0.0 { -1.0 } else { 1.0 };
                [tip[0] + s.anchor_normal[0] * away * radius * 0.2, tip[1] + s.anchor_normal[1] * away * radius * 0.2]
            } else {
                s.worst_at
            };
            let shaft = [tip[0] - tail[0], tip[1] - tail[1]];
            let len = shaft[0].hypot(shaft[1]).max(1e-9);
            let (ux, uy) = (shaft[0] / len, shaft[1] / len);
            let head = (len * 0.35).clamp(radius * 0.02, radius * 0.05);
            let rot = |a: f64| [tip[0] - head * (ux * a.cos() - uy * a.sin()), tip[1] - head * (ux * a.sin() + uy * a.cos())];
            arrows.push((vec![tail, tip], false, [255, 230, 0]));
            arrows.push((vec![rot(0.5), tip, rot(-0.5)], false, [255, 230, 0]));
            let value = if capped { format!(">{:.0}", options.reach * scale) } else { format!("{:+.0}", s.worst * scale) };
            let text = format!("{} {} {value}", k + 1, s.name);
            let out = [s.anchor_normal[0] * radius * 0.06, s.anchor_normal[1] * radius * 0.06];
            let mut at = [tip[0] + out[0], tip[1] + out[1]];
            if s.anchor_normal[0] < 0.0 {
                at[0] -= width_view(&text);
            }
            // Keep labels from sitting on one another: move a label along the
            // height until it is clear of those placed before it, and join it to
            // its anchor with a thin line so it still points at its own arc.
            let (w, h) = (width_view(&text), view_per_px * 7.0 * f64::from(u32::try_from(scale_px).unwrap_or(2)));
            let gap = h * 0.9;
            let mut tries: u32 = 0;
            while tries < 40 && placed.iter().any(|p: &[f64; 4]| at[0] < p[2] && at[0] + w > p[0] && at[1] - h < p[3] && at[1] > p[1]) {
                tries += 1;
                let sign = if tries.is_multiple_of(2) { 1.0 } else { -1.0 };
                at[1] += sign * (h + gap) * f64::from(tries.div_ceil(2));
            }
            // Keep the label on the panel.
            at[1] = at[1].clamp(-radius + h * 1.2, radius - h * 0.2);
            at[0] = at[0].clamp(-radius + view_per_px * 4.0, (radius - w - view_per_px * 4.0).max(-radius));
            placed.push([at[0], at[1] - h, at[0] + w, at[1]]);
            arrows.push((vec![tip, [at[0] + if s.anchor_normal[0] < 0.0 { w } else { 0.0 }, at[1] - h * 0.5]], false, [255, 230, 0]));
            labels.push(crate::regions::Label { text, at, colour: [255, 230, 0], scale: scale_px });
        }
        let mut all = lines;
        all.extend(edge_lines);
        all.extend(arrows);
        std::fs::write(path, mesh.focus_png_annotated(&spec, &all, 1, &labels)?).map_err(|e| format!("could not write {path}: {e}"))?;
        written = string(path);
    }
    let fit = mesh.outline_fit(&traced.camera, radius, &traced.outline, &faces, grid.min(1024))?;
    Ok(object([
        ("p95", float(report.p95 * scale)),
        ("max", float(report.max * scale)),
        ("mean_abs", float(report.mean_abs * scale)),
        ("unit", string(&options.unit)),
        ("tolerance", if tolerance > 0.0 { float(tolerance * scale) } else { Value::Null }),
        ("pass", pass),
        ("scored_samples", size(report.scored)),
        ("ignored_samples", size(report.ignored)),
        ("grazing_samples", size(report.grazing)),
        ("scored_arc", float((report.arc_total - report.arc_ignored) * scale)),
        ("ignored_arc", float(report.arc_ignored * scale)),
        ("ignore", array(options.ignore.iter().map(|b| array(b.iter().map(|v| float(*v)).collect())).collect())),
        ("worst_spans", array(report.spans.iter().take(top).enumerate().map(|(k, s)| span_json(s, k)).collect())),
        ("spans", size(report.spans.len())),
        ("iou_secondary", float(fit.iou)),
        ("note", string("iou_secondary is overlap only and is not a form gate: a smooth blob can overlap well while a nose, brow or chin is missing; read worst_spans")),
        ("png", written),
    ]))
}

/// `pole_report`: poles near the border of the selected faces (or a part),
/// and whether the rings stepped out and in from the border keep its shape.
pub(super) fn pole_report_command(mesh: &Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "region", "part", "rings", "reach", "limit", "border", "outline", "mirror", "yaw", "pitch", "center", "png", "size"])?;
    let faces = fit_faces(mesh, command)?;
    let rings = usize::try_from(count(command, "rings", 4)?).unwrap_or(4).min(20);
    let reference = match command.get("border").and_then(Value::as_str).unwrap_or("selection") {
        "selection" if command.get("outline").is_none() => crate::poles::Border::Selection,
        "selection" | "outline" => {
            if command.get("outline").is_none() {
                return Err("border outline needs an outline: the feature's border in the region reference's pixels (with region), or view offsets (with yaw, pitch, center)".into());
            }
            let traced = traced_points(mesh, command)?;
            crate::poles::Border::Outline { camera: traced.camera, points: traced.outline }
        }
        "features" => crate::poles::Border::Edges(mesh.feature_lines.iter().copied().collect()),
        other => return Err(format!("border is selection, features or outline, not {other}")),
    };
    let report = mesh.pole_report(&faces, rings, number(command, "reach", 6.0)?, &reference)?;
    let mut written = Value::Null;
    if let Some(path) = command.get("png").and_then(Value::as_str) {
        let name = text(command, "region")?;
        let region = mesh.regions.get(name).ok_or_else(|| format!("no region {name}"))?;
        let camera = crate::shade::Camera { yaw: region.yaw, pitch: region.pitch, center: region.center, extent: region.radius };
        let spec = region_focus(region, usize::try_from(count(command, "size", 600)?).unwrap_or(600));
        std::fs::write(path, mesh.focus_png_marked(&spec, &mesh.pole_marks(&camera, &report))?).map_err(|e| format!("could not write {path}: {e}"))?;
        written = string(path);
    }
    let id = |v: u64| size(usize::try_from(v).unwrap_or(0));
    let limit = usize::try_from(count(command, "limit", 40)?).unwrap_or(40);
    let poles = report.poles.iter().take(limit).map(|p| {
        object([
            ("vertex", id(p.vertex)),
            ("position", array(p.position.iter().map(|c| float(*c)).collect())),
            ("valence", size(p.valence)),
            ("border_distance", float(p.border_distance)),
            ("on_border", Value::Bool(p.on_border)),
            ("inside", Value::Bool(p.inside)),
        ])
    });
    let rings_out = report.rings.iter().map(|r| {
        object([
            ("step", float(f64::from(i32::try_from(r.step).unwrap_or(0)))),
            ("loops", size(r.loops)),
            ("edges", size(r.edges.len())),
            ("pinched", size(r.pinched)),
            ("poles_on", array(r.poles_on.iter().map(|v| id(*v)).collect())),
        ])
    });
    Ok(object([
        ("border_edges", size(report.border.len())),
        ("border_loops", size(report.border_loops)),
        ("mean_edge", float(report.mean_edge)),
        ("poles_on_border", size(report.poles.iter().filter(|p| p.on_border).count())),
        ("poles_in_reach", size(report.poles.len())),
        ("poles_listed", size(report.poles.len().min(limit))),
        ("truncated", Value::Bool(report.poles.len() > limit)),
        ("poles", array(poles.collect())),
        ("rings", array(rings_out.collect())),
        ("non_quads", size(report.non_quads)),
        ("circles", Value::Bool(report.circles)),
        ("png", written),
    ]))
}

/// A focus of `region` itself, isolated, beside its reference, `size` wide.
pub(super) fn region_focus(region: &crate::regions::Region, size: usize) -> crate::regions::Focus {
    crate::regions::Focus {
        center: region.center,
        radius: region.radius,
        yaw: region.yaw,
        pitch: region.pitch,
        size: size.clamp(64, 1024),
        isolate: true,
        reference: region.reference.clone(),
        crop: region.crop,
    }
}

/// Snap a rough outline picked on a region's reference to the strongest
/// edges in the picture. Points in, points out, in the image's own pixels,
/// so the result goes straight into `outline_trace`, `outline_patch`,
/// `outline_fit` or `select by outline`.
pub(super) fn outline_snap_command(mesh: &Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "region", "points", "search", "closed", "png", "size"])?;
    let name = text(command, "region")?;
    let region = mesh.regions.get(name).ok_or_else(|| format!("no region {name}"))?;
    let path = region.reference.as_deref().ok_or_else(|| format!("region {name} has no reference image"))?;
    let image = genos_load::decode_image(&std::fs::read(path).map_err(|e| format!("could not read {path}: {e}"))?).map_err(|e| format!("{path}: {e:?}"))?;
    let rough = view_points(command, "points")?;
    let closed = command.get("closed").and_then(Value::as_bool) == Some(true);
    let snapped = crate::edge_snap::snap_to_edges(&image, &rough, number(command, "search", 12.0)?, closed)?;
    let mut written = Value::Null;
    if let Some(file) = command.get("png").and_then(Value::as_str) {
        let size = [f64::from(image.width), f64::from(image.height)];
        let view = |pts: Vec<[f64; 2]>| pts.into_iter().map(|p| crate::trace::pixel_to_view(region, size, p)).collect::<Vec<_>>();
        let lines = vec![
            (view(rough.clone()), closed, [255, 220, 40]),
            (view(snapped.iter().map(|s| s.point).collect()), closed, [255, 40, 40]),
        ];
        let spec = region_focus(region, usize::try_from(count(command, "size", 600)?).unwrap_or(600));
        std::fs::write(file, mesh.focus_png_marked(&spec, &lines)?).map_err(|e| format!("could not write {file}: {e}"))?;
        written = string(file);
    }
    let pair = |p: [f64; 2]| array(vec![float(p[0]), float(p[1])]);
    Ok(object([
        ("points", array(snapped.iter().map(|s| pair(s.point)).collect())),
        ("shifts", array(snapped.iter().map(|s| float(s.shift)).collect())),
        ("strengths", array(snapped.iter().map(|s| float(s.strength)).collect())),
        ("snapped", size(snapped.iter().filter(|s| s.strength > 0.0).count())),
        ("png", written),
    ]))
}

pub(super) fn outline_trace_command(mesh: &Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "region", "outline", "parting", "mirror", "png", "size", "yaw", "pitch", "center"])?;
    let traced = traced_points(mesh, command)?;
    let pairs = |pts: &[[f64; 2]]| array(pts.iter().map(|p| array(vec![float(p[0]), float(p[1])])).collect());
    let mut written = Value::Null;
    if let Some(path) = command.get("png").and_then(Value::as_str) {
        let name = text(command, "region")?;
        let region = mesh.regions.get(name).ok_or_else(|| format!("no region {name}"))?;
        let spec = region_focus(region, usize::try_from(count(command, "size", 400)?).unwrap_or(400));
        let mut lines = vec![(traced.outline.clone(), true, [255, 40, 40])];
        if let Some(p) = &traced.parting {
            lines.push((p.clone(), false, [255, 40, 40]));
        }
        std::fs::write(path, mesh.focus_png_marked(&spec, &lines)?).map_err(|e| format!("could not write {path}: {e}"))?;
        written = string(path);
    }
    Ok(object([
        ("outline", pairs(&traced.outline)),
        ("parting", traced.parting.as_deref().map_or(Value::Null, pairs)),
        ("yaw", float(traced.camera.yaw)),
        ("pitch", float(traced.camera.pitch)),
        ("center", array(traced.camera.center.iter().map(|c| float(*c)).collect())),
        ("png", written),
    ]))
}

pub(super) fn outline_patch_command(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(
        command,
        &["command", "outline", "parting", "parting_depth", "open", "yaw", "pitch", "center", "rings", "bulge", "depth", "region", "mirror", "taper", "opposite"],
    )?;
    let opposite = command.get("opposite").and_then(Value::as_bool) == Some(true);
    let traced = traced_points(mesh, command)?;
    let outline = traced.outline;
    let inner = if let Some(line) = traced.parting {
        crate::Inner::Parting { line, depth: number(command, "parting_depth", 0.0)? }
    } else if let Some(f) = command.get("open").and_then(Value::as_f64) {
        crate::Inner::Open(f)
    } else {
        crate::Inner::Centre
    };
    let bulge = match command.get("bulge") {
        None => [0.1, 0.1],
        Some(v) => {
            if let Some(&[u, l]) = v.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).as_deref() {
                [u, l]
            } else {
                let b = v.as_f64().ok_or("bulge is a number or [upper, lower]")?;
                [b, b]
            }
        }
    };
    let xs: Vec<f64> = outline.iter().map(|p| p[0]).collect();
    let width = xs.iter().copied().fold(f64::MIN, f64::max) - xs.iter().copied().fold(f64::MAX, f64::min);
    let patch = crate::OutlinePatch {
        camera: traced.camera,
        outline,
        inner,
        rings: usize::try_from(count(command, "rings", 4)?).unwrap_or(4),
        bulge,
        depth: number(command, "depth", width * 0.5)?,
        taper: command.get("taper").and_then(Value::as_bool) != Some(false),
    };
    let mut change = mesh.outline_patch(&patch)?;
    if opposite {
        // The same patch across the x = 0 symmetry plane: the mirror image
        // of a view is the view from the mirrored yaw, with right flipped,
        // traced the other way round so the faces still point out.
        let flip = |pts: &[[f64; 2]]| pts.iter().take(1).chain(pts.iter().skip(1).rev()).map(|p| [-p[0], p[1]]).collect::<Vec<_>>();
        let flip_line = |pts: &[[f64; 2]]| pts.iter().map(|p| [-p[0], p[1]]).collect::<Vec<_>>();
        let mirrored = crate::OutlinePatch {
            camera: crate::shade::Camera {
                yaw: -patch.camera.yaw,
                pitch: patch.camera.pitch,
                center: [-patch.camera.center[0], patch.camera.center[1], patch.camera.center[2]],
                extent: patch.camera.extent,
            },
            outline: flip(&patch.outline),
            inner: match &patch.inner {
                crate::Inner::Parting { line, depth } => crate::Inner::Parting { line: flip_line(line), depth: *depth },
                other @ (crate::Inner::Centre | crate::Inner::Open(_)) => other.clone(),
            },
            ..patch.clone()
        };
        let other = mesh.outline_patch(&mirrored)?;
        change.added_faces.extend(other.added_faces);
        change.removed_faces.extend(other.removed_faces);
        change.added_vertices.extend(other.added_vertices);
        change.removed_vertices.extend(other.removed_vertices);
    }
    Ok(object([
        ("added_faces", size(change.added_faces.len())),
        ("removed_faces", size(change.removed_faces.len())),
        ("added_vertices", size(change.added_vertices.len())),
    ]))
}

pub(super) fn surface_quality_command(mesh: &Mesh, command: &Value) -> Result<Value, String> {
    only(
        command,
        &[
            "command",
            "profile",
            "rough_degrees",
            "p95_degrees",
            "max_ridges",
            "max_crescents",
            "max_bumps",
            "lines_allowed",
            "band_p95_degrees",
            "max_bands",
            "band_scale",
            "heat",
            "part",
            "selection",
            "ball",
            "exclude",
            "group",
            "skip_masked", "exclude_intended",
            "scale",
            "filter",
            "png",
            "yaw",
            "pitch",
            "center",
            "extent",
            "size",
        ],
    )?;
    let mut profile = crate::surface_quality::Profile::named(
        command
            .get("profile")
            .and_then(Value::as_str)
            .unwrap_or("organic"),
    )?;
    profile.rough_degrees = number(command, "rough_degrees", profile.rough_degrees)?;
    profile.p95_degrees = number(command, "p95_degrees", profile.p95_degrees)?;
    profile.band_p95_degrees = number(command, "band_p95_degrees", profile.band_p95_degrees)?;
    for (key, slot) in [
        ("max_ridges", &mut profile.max_ridges),
        ("max_crescents", &mut profile.max_crescents),
        ("max_bumps", &mut profile.max_bumps),
        ("max_bands", &mut profile.max_bands),
    ] {
        if let Some(n) = command.get(key).and_then(Value::as_u64) {
            *slot = usize::try_from(n).unwrap_or(usize::MAX);
        }
    }
    if let Some(b) = command.get("lines_allowed").and_then(Value::as_bool) {
        profile.lines_allowed = b;
    }
    let mut scope = crate::surface_quality::Scope {
        only: match command.get("part").and_then(Value::as_str) {
            Some(name) => Some(mesh.part_vertices(name, true)?),
            None => None,
        },
        skip_masked: command.get("skip_masked").and_then(Value::as_bool) == Some(true),
        scale: number(command, "scale", 0.0)?,
        band_scale: number(command, "band_scale", 0.0)?,
        laplacian: match command.get("filter").and_then(Value::as_str) {
            None | Some("taubin") => false,
            Some("laplacian") => true,
            Some(other) => return Err(format!("filter is taubin or laplacian, not {other}")),
        },
        ..crate::surface_quality::Scope::default()
    };
    scope.only = quality_region(mesh, command, scope.only)?;
    scope.without.extend(if command.get("exclude_intended").and_then(Value::as_bool) == Some(true) { mesh.feature_zone() } else { std::collections::BTreeSet::new() });
    if let Some(list) = command.get("exclude") {
        for name in list.as_array().ok_or("exclude is a list of part names")? {
            let name = name.as_str().ok_or("exclude is a list of part names")?;
            scope.without.extend(mesh.part_vertices(name, true)?);
        }
    }
    let r = mesh.surface_quality(&profile, &scope);
    quality_heat(mesh, command, &profile, &scope)?;
    let report = object([
        ("profile", string(r.profile.name.clone())),
        ("pass", genos_json::bool(r.pass)),
        ("scale", float(scope.scale)),
        ("measured", size(r.measured)),
        ("mean_degrees", float(r.mean_degrees)),
        ("p95_degrees", float(r.p95_degrees)),
        ("max_degrees", float(r.max_degrees)),
        ("rough", size(r.rough)),
        ("ridges", size(r.ridges)),
        ("crescents", size(r.crescents)),
        ("bumps", size(r.bumps)),
        ("band_scale", float(r.band_scale)),
        ("band_p95_degrees", float(r.band_p95_degrees)),
        ("band_max_degrees", float(r.band_max_degrees)),
        ("bands", size(r.bands)),
        ("thresholds", thresholds(&r.profile)),
        ("faults", fault_values(&r.faults)),
    ]);
    with_group_shape(report, mesh, command)
}

fn with_group_shape(mut report: Value, mesh: &Mesh, command: &Value) -> Result<Value, String> {
    let Some(name) = command.get("group").and_then(Value::as_str) else {
        return Ok(report);
    };
    let summary = mesh.group_summary(name)?;
    if let Value::Object(reply) = &mut report {
        for key in [
            "aspect_p50",
            "aspect_p95",
            "skew_p50_deg",
            "skew_p95_deg",
            "skew_max_deg",
            "inside_offset_p95",
            "inside_offset_max",
        ] {
            if let Some(value) = summary.get(key) {
                reply.push((key.to_string(), value.clone()));
            }
        }
    }
    Ok(report)
}

/// A pair from a number or `[start, end]` under `key`, if given.
pub(super) fn pair_of(command: &Value, key: &str) -> Result<Option<[f64; 2]>, String> {
    match command.get(key) {
        None => Ok(None),
        Some(Value::Array(pair)) => {
            let n: Vec<f64> = pair.iter().filter_map(Value::as_f64).collect();
            let [start, end] = n[..] else {
                return Err(format!("{key} is a number or [start, end]"));
            };
            Ok(Some([start, end]))
        }
        Some(_) => {
            let one = number(command, key, 0.0)?;
            Ok(Some([one, one]))
        }
    }
}

/// A stroke's per-dab strength: `strength` as given, or `height` (the
/// world distance a draw or inflate stroke raises its centre line, at any
/// spacing) divided by how much the dabs build up.
pub(super) fn stroke_strength(
    command: &Value,
    kind: crate::deform_ops::Brush,
    spacing: f64,
) -> Result<[f64; 2], String> {
    let strength = pair_of(command, "strength")?;
    let Some(height) = pair_of(command, "height")? else {
        return Ok(strength.unwrap_or([0.0, 0.0]));
    };
    if strength.is_some() {
        return Err("give strength or height, not both".into());
    }
    if !matches!(
        kind,
        crate::deform_ops::Brush::Draw | crate::deform_ops::Brush::Inflate
    ) {
        return Err("height is for draw and inflate strokes; others take strength".into());
    }
    let per = crate::multires::build_up(spacing, &tip_of(command)?);
    Ok([height[0] / per, height[1] / per])
}

/// The paint mask commands; each replies with the mask's count and mean.
pub(super) fn mask_command(mesh: &mut Mesh, name: &str, command: &Value) -> Result<Value, String> {
    let mut touched = 0;
    match name {
        "mask_selection" => {
            only(command, &["command", "value"])?;
            touched = mesh.mask_selection(number(command, "value", 1.0)?)?;
        }
        "mask_invert" => {
            only(command, &["command"])?;
            mesh.mask_invert();
        }
        "mask_blur" => {
            only(command, &["command", "repeat"])?;
            mesh.mask_blur(count(command, "repeat", 1)?)?;
        }
        "mask_clear" => {
            only(command, &["command"])?;
            mesh.mask.clear();
        }
        _ => only(command, &["command"])?,
    }
    let (masked, mean) = mesh.mask_info();
    Ok(object([
        ("touched", size(touched)),
        ("masked", size(masked)),
        ("mean", float(mean)),
    ]))
}

/// Parts a brush must leave alone: `lock` (a list of part names) and
/// `only` (one part: everything else is held). Held vertices are masked
/// for the one command, then the mask is put back as it was.
pub(super) struct Lock {
    pub(super) held: std::collections::BTreeSet<u64>,
    pub(super) keep: Option<std::collections::BTreeSet<u64>>,
}

impl Lock {
    pub(super) fn of(mesh: &Mesh, command: &Value) -> Result<Self, String> {
        let mut held = std::collections::BTreeSet::new();
        if let Some(list) = command.get("lock") {
            for name in list.as_array().ok_or("lock is a list of part names")? {
                let name = name.as_str().ok_or("lock is a list of part names")?;
                held.extend(mesh.part_vertices(name, true)?);
            }
        }
        let keep = match command.get("only").and_then(Value::as_str) {
            Some(name) => Some(mesh.part_vertices(name, true)?),
            None => None,
        };
        Ok(Self { held, keep })
    }

    pub(super) fn during<T>(
        &self,
        mesh: &mut Mesh,
        edit: impl FnOnce(&mut Mesh) -> Result<T, String>,
    ) -> Result<T, String> {
        if self.held.is_empty() && self.keep.is_none() {
            return edit(mesh);
        }
        let saved = mesh.mask.clone();
        let ids: Vec<u64> = mesh.model.vertices.keys().copied().collect();
        for v in ids {
            let out = self.keep.as_ref().is_some_and(|k| !k.contains(&v));
            if out || self.held.contains(&v) {
                mesh.mask.insert(v, 1.0);
            }
        }
        let result = edit(mesh);
        mesh.mask = saved;
        result
    }
}

/// A brush tip from `falloff` (with `curve` for custom) and `feather`.
pub(super) fn tip_of(command: &Value) -> Result<crate::tip::Tip, String> {
    let curve: Option<Vec<f64>> = match command.get("curve") {
        None => None,
        Some(Value::Array(items)) => Some(
            items
                .iter()
                .map(Value::as_f64)
                .collect::<Option<Vec<f64>>>()
                .ok_or("curve is a list of weights")?,
        ),
        Some(_) => return Err("curve is a list of weights".into()),
    };
    let falloff = match command.get("falloff").and_then(Value::as_str) {
        Some(name) => crate::tip::Falloff::parse(name, curve.as_deref())?,
        None if curve.is_some() => crate::tip::Falloff::parse("custom", curve.as_deref())?,
        None => crate::tip::Falloff::Smooth,
    };
    crate::tip::Tip::new(falloff, number(command, "feather", 1.0)?)
}

pub(super) fn evaluate_command(mesh: &Mesh, command: &Value) -> Result<Value, String> {
    let mut options = genos_meshcheck::Options::default();
    if command.get("triangle_budget").is_some() {
        options.triangle_budget =
            Some(usize::try_from(count(command, "triangle_budget", 0)?).unwrap_or(usize::MAX));
    }
    if command.get("texture_size").is_some() {
        options.texture_size = Some(number(command, "texture_size", 0.0)?);
    }
    if let (Some(inner), Some(outer)) = (
        command.get("inner").and_then(Value::as_str),
        command.get("outer").and_then(Value::as_str),
    ) {
        options.clothing = Some(genos_meshcheck::ClothingPair {
            inner: mesh.part_vertices(inner, true)?.into_iter().collect(),
            outer: mesh.part_vertices(outer, true)?.into_iter().collect(),
            inner_name: inner.to_owned(),
            outer_name: outer.to_owned(),
        });
    }
    let face = command.get("face").and_then(Value::as_str).or_else(|| {
        ["face", "head"]
            .into_iter()
            .find(|n| mesh.parts.contains_key(*n))
    });
    if let Some(name) = face {
        options.face_vertices = Some(mesh.part_vertices(name, true)?.into_iter().collect());
    }
    let mut out = genos_meshcheck::evaluate(&mesh.model, &options).to_json();
    if command.get("separate").is_some() && command.get("body").is_none() {
        return Err("separate needs body".into());
    }
    if let Some(body_name) = command.get("body").and_then(Value::as_str) {
        let (body_json, body_failures) = evaluate_body(mesh, body_name, command.get("separate"))?;
        if let Value::Object(pairs) = &mut out {
            if !body_failures.is_empty() {
                for (k, v) in pairs.iter_mut() {
                    if k == "ok" {
                        *v = Value::Bool(false);
                    } else if k == "failures" {
                        if let Value::Array(list) = v {
                            list.extend(body_failures.iter().map(|f| string(f.clone())));
                        }
                    }
                }
            }
            pairs.push(("body".to_owned(), body_json));
        }
    } else if command.get("body").is_some() {
        return Err("body is a part name".into());
    }
    Ok(out)
}

/// Reuse the body gate on a small part without running the full pose suite.
pub(super) fn skin_check(mesh: &Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "part", "separate"])?;
    let (body, failures) = evaluate_body(mesh, text(command, "part")?, command.get("separate"))?;
    Ok(object([
        ("ok", json_bool(failures.is_empty())),
        ("failures", array(failures.into_iter().map(string).collect())),
        ("body", body),
    ]))
}

/// Bare-body skin gate for `evaluate`: checks that the body skin (excluding
/// named `separate` parts such as eyeballs or hair) is one continuous island
/// free of degenerate faces, folds, and excessive slivers.
fn evaluate_body(
    mesh: &Mesh,
    body_name: &str,
    separate: Option<&Value>,
) -> Result<(Value, Vec<String>), String> {
    let mut skin_verts = mesh.part_vertices(body_name, true)?;
    if let Some(sep) = separate {
        let items = sep.as_array().ok_or("separate is a list of part names")?;
        for item in items {
            let name = item.as_str().ok_or("each separate entry is a part name")?;
            for v in mesh.part_vertices(name, true)? {
                skin_verts.remove(&v);
            }
        }
    }
    let skin_faces: Vec<u64> = mesh
        .model
        .faces
        .iter()
        .filter(|(_, corners)| corners.iter().all(|v| skin_verts.contains(v)))
        .map(|(f, _)| *f)
        .collect();
    let islands = if skin_faces.is_empty() {
        Vec::new()
    } else {
        mesh.connected_pieces(&skin_faces)?
    };
    let junk = if skin_verts.is_empty() {
        crate::junk::JunkReport::default()
    } else {
        mesh.junk_report(&skin_verts, 10.0, 100.0, 10, true)?
    };
    let mut failures = Vec::new();
    if skin_faces.is_empty() {
        failures.push(format!("body: part {body_name} has no skin faces"));
    } else {
        if islands.len() > 1 {
            failures.push(format!(
                "body: {body_name} has {} disconnected skin islands (expected 1 continuous shell; fuse primitives with voxel_remesh union + retopo or join with loop_bridge)",
                islands.len()
            ));
        }
        if junk.degenerate > 0 {
            failures.push(format!(
                "body: {body_name} has {} degenerate faces",
                junk.degenerate
            ));
        }
        if junk.folds > 0 {
            let worst = junk
                .worst
                .iter()
                .find(|j| j.kind == "fold")
                .map_or(0.0, |j| j.deg);
            failures.push(format!(
                "body: {body_name} has {} folded edges over 100 deg (worst {worst:.1} deg)",
                junk.folds
            ));
        }
        if junk.slivers.saturating_mul(50) > skin_faces.len() {
            let pct = f64::from(u32::try_from(junk.slivers).unwrap_or(u32::MAX)) * 100.0
                / f64::from(u32::try_from(skin_faces.len()).unwrap_or(u32::MAX).max(1));
            failures.push(format!(
                "body: {body_name} has {} sliver faces ({pct:.1}%, limit 2.0%)",
                junk.slivers
            ));
        }
    }
    let sliver_fraction = if skin_faces.is_empty() {
        0.0
    } else {
        f64::from(u32::try_from(junk.slivers).unwrap_or(u32::MAX))
            / f64::from(u32::try_from(skin_faces.len()).unwrap_or(u32::MAX).max(1))
    };
    let island_sizes = array(islands.iter().map(|i| size(i.len())).collect());
    let worst_json = array(
        junk.worst
            .iter()
            .map(|j| {
                object([
                    ("kind", string(j.kind)),
                    ("face", id(j.face)),
                    ("at", array(j.at.iter().map(|x| float(*x)).collect())),
                    ("deg", float(j.deg)),
                ])
            })
            .collect(),
    );
    let body_json = object([
        ("part", string(body_name)),
        ("faces", size(skin_faces.len())),
        ("skin_islands", size(islands.len())),
        ("island_sizes", island_sizes),
        ("degenerate", size(junk.degenerate)),
        ("folds", size(junk.folds)),
        ("slivers", size(junk.slivers)),
        ("sliver_fraction", float(sliver_fraction)),
        ("references", size(mesh.references.len())),
        ("regions", size(mesh.regions.len())),
        ("part_seams", size(mesh.part_seams.len())),
        ("worst", worst_json),
    ]);
    Ok((body_json, failures))
}

/// `loop_to_outline`: lay the one selected closed boundary loop onto an
/// outline drawn on a region's reference (`points` in the image's pixels).
/// The loop's vertices spread evenly by arc length along the outline, in the
/// rotation and direction that move them least; each keeps its depth along
/// the view, so a flat sheet takes the outline's shape without folding.
pub(super) fn loop_to_outline_command(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "region", "points", "relax"])?;
    let relax = count(command, "relax", 0)?;
    let name = text(command, "region")?;
    let region = mesh.regions.get(name).cloned().ok_or_else(|| format!("no region {name}"))?;
    let path = region.reference.as_deref().ok_or_else(|| format!("region {name} has no reference image"))?;
    let dims = crate::trace::image_size(path)?;
    let camera = crate::shade::Camera { yaw: region.yaw, pitch: region.pitch, center: region.center, extent: region.radius };
    let pixels = view_points(command, "points")?;
    if pixels.len() < 3 {
        return Err("loop_to_outline needs at least 3 outline points".into());
    }
    let outline: Vec<[f64; 2]> = pixels.iter().map(|p| crate::trace::pixel_to_view(&region, dims, *p)).collect();
    let loops = mesh.boundary_loops_in_selection();
    let [ring] = &loops[..] else {
        return Err(format!("select one closed boundary loop (edges); found {}", loops.len()));
    };
    let targets = resample_closed(&outline, ring.len());
    let views: Vec<[f64; 2]> = ring.iter().map(|v| world_to_view(&camera, mesh.model.vertices.get(v).copied().unwrap_or_default())).collect();
    let n = ring.len();
    let mut best = (f64::INFINITY, 0, false);
    for reverse in [false, true] {
        for shift in 0..n {
            let cost: f64 = (0..n)
                .map(|i| {
                    let j = if reverse { (shift + n - i) % n } else { (shift + i) % n };
                    let (a, b) = (views[i], targets[j]);
                    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
                })
                .sum();
            if cost < best.0 {
                best = (cost, shift, reverse);
            }
        }
    }
    let (right, up, _) = camera.axes();
    let mut most: f64 = 0.0;
    for (i, v) in ring.iter().enumerate() {
        let j = if best.2 { (best.1 + n - i) % n } else { (best.1 + i) % n };
        let (a, b) = (views[i], targets[j]);
        let step = crate::vec3::add(crate::vec3::scale(right, b[0] - a[0]), crate::vec3::scale(up, b[1] - a[1]));
        most = most.max(crate::vec3::length(step));
        if let Some(p) = mesh.model.vertices.get_mut(v) {
            *p = crate::vec3::add(*p, step);
        }
    }
    // `relax`: even out the inside (every connected vertex the loop bounds,
    // the loop held) by that many rounds of moving each vertex to its
    // neighbours' mean, so a concave outline does not leave folded faces.
    let inside = if relax > 0 { relax_inside(mesh, ring, relax)? } else { 0 };
    Ok(object([("vertices", size(n)), ("max_move", float(most)), ("relaxed", size(inside))]))
}

/// Smooth every vertex connected to `ring` (the ring held) `rounds` times,
/// with the same Laplacian pass as `select_smooth` (so the mask and open
/// borders are honoured too). Returns how many vertices were in reach.
fn relax_inside(mesh: &mut Mesh, ring: &[u64], rounds: u32) -> Result<usize, String> {
    let held: std::collections::BTreeSet<u64> = ring.iter().copied().collect();
    let mut near: std::collections::BTreeMap<u64, std::collections::BTreeSet<u64>> = std::collections::BTreeMap::new();
    for corners in mesh.model.faces.values() {
        for (k, a) in corners.iter().enumerate() {
            let b = corners[(k + 1) % corners.len()];
            near.entry(*a).or_default().insert(b);
            near.entry(b).or_default().insert(*a);
        }
    }
    let mut free: std::collections::BTreeSet<u64> = std::collections::BTreeSet::new();
    let mut todo: Vec<u64> = ring.iter().flat_map(|v| near.get(v).into_iter().flatten().copied()).filter(|v| !held.contains(v)).collect();
    while let Some(v) = todo.pop() {
        if held.contains(&v) || !free.insert(v) {
            continue;
        }
        todo.extend(near.get(&v).into_iter().flatten().copied());
    }
    let reach = free.len();
    if reach == 0 {
        return Ok(0);
    }
    let kept = std::mem::replace(&mut mesh.selection.vertices, free);
    let mut left = rounds;
    let mut done = Ok(());
    while left > 0 && done.is_ok() {
        let now = left.min(100);
        done = mesh.smooth_selection_as(1.0, now, crate::clothing_ops::SmoothMode::Laplacian);
        left -= now;
    }
    mesh.selection.vertices = kept;
    done?;
    Ok(reach)
}

/// `count` points evenly spaced by arc length round the closed polygon
/// `points`, starting at its first point.
fn resample_closed(points: &[[f64; 2]], count: usize) -> Vec<[f64; 2]> {
    let sides = points.len();
    let seg = |at: usize| {
        let (a, b) = (points[at], points[(at + 1) % sides]);
        (b[0] - a[0]).hypot(b[1] - a[1])
    };
    let total: f64 = (0..sides).map(seg).sum();
    let mut out = Vec::with_capacity(count);
    let (mut edge, mut walked) = (0, 0.0);
    for i in 0..count {
        let want = total * f64::from(u32::try_from(i).unwrap_or(0)) / f64::from(u32::try_from(count).unwrap_or(1));
        while edge < sides && walked + seg(edge) < want {
            walked += seg(edge);
            edge += 1;
        }
        let on = edge.min(sides - 1);
        let len = seg(on).max(1e-12);
        let along = ((want - walked) / len).clamp(0.0, 1.0);
        let (a, b) = (points[on], points[(on + 1) % sides]);
        out.push([a[0] + (b[0] - a[0]) * along, a[1] + (b[1] - a[1]) * along]);
    }
    out
}
