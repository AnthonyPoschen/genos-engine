//! Live scene placement: an open native mesh or asset document drawn in the
//! scene, and kept in step with the document as it is edited.
//!
//! A placement is two things. A `Model` row in the scene store, whose
//! `source` names the document (`mesh_doc:<name>`), is what the editor picks
//! and selects, and what a viewer window opens on. A `DrawKind::Mesh` object
//! in the world is what the renderer draws, through the same upload path as
//! any mesh. Each frame [`sync`] compares the document's revision with the
//! one drawn and, when it moved, swaps in the new triangles; the renderer
//! keys its upload on the vertices, so the new mesh goes up by itself. It
//! also follows the row's transform, so a move in the editor moves the draw.
//!
//! Nothing here is saved. A placement lives as long as the world does.
//! `Scene::saved_models` leaves these rows out, so they are not written into
//! a scene file or a `.gsrc` source.

use genos_math::f32_from_f64;
use genos_mcp::json::{self, Value};
use genos_render::{Bounds, DrawKind, Object, World};
use genos_scene::SceneHandle;
use genos_scene::{Model, DOCUMENT_SOURCE};
use genos_workbench::triangulate;

/// The colour a placed mesh is drawn in until it has materials.
const COLOR: [f32; 3] = [0.72, 0.74, 0.78];
const PLACE_ARGS: [&str; 5] = ["name", "scene", "translation", "rotation", "scale"];

/// What a document draws: triangles whose corners carry the document's
/// corner normals (smooth across gentle edges, split at hard ones; the rule
/// the mesh bake uses, so a baked normal map lights as it was baked).
#[derive(Clone, Debug, PartialEq)]
pub struct Soup {
    pub revision: u64,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Albedo per position, from the document's part colours. Empty when no
    /// part has a colour: every vertex draws in the viewer's grey then.
    pub colors: Vec<[f32; 3]>,
    /// Texture coordinates per position, from the document's UVs. Filled
    /// only when the document has a texture and every face has UVs.
    pub texcoords: Vec<[f32; 2]>,
    /// The document's base-colour image (`set_texture`), when `texcoords`
    /// can draw it.
    pub texture: Option<String>,
}

impl Soup {
    #[must_use]
    pub const fn new(revision: u64) -> Self {
        Self {
            revision,
            positions: Vec::new(),
            normals: Vec::new(),
            colors: Vec::new(),
            texcoords: Vec::new(),
            texture: None,
        }
    }

    /// Add every face of `mesh`, each in its part's colour
    /// ([`genos_meshkernel::Mesh::face_colors`]); a face of no coloured part
    /// takes the viewer's grey.
    /// With a texture and UVs on every corner of every face, the faces also
    /// carry texture coordinates.
    pub fn add_mesh(&mut self, mesh: &genos_meshkernel::Mesh) {
        let model = &mesh.model;
        let mapped = mesh.texture.is_some()
            && self.positions.is_empty()
            && model.faces.iter().all(|(id, corners)| {
                model
                    .uvs
                    .get(id)
                    .is_some_and(|uv| corners.iter().all(|v| uv.contains_key(v)))
            });
        if mapped {
            self.texture.clone_from(&mesh.texture);
        }
        let colours = mesh.face_colors();
        if !colours.is_empty() || !self.colors.is_empty() {
            self.colors.resize(self.positions.len(), COLOR);
        }
        let normals = mesh.corner_normals(genos_meshkernel::shade::HARD_EDGE_DEGREES);
        for (id, corners) in &model.faces {
            let colour = (!colours.is_empty()).then(|| colours.get(id).map_or(COLOR, |c| narrow(*c)));
            let uv = if mapped { model.uvs.get(id) } else { None };
            let corner_n: Vec<Option<[f64; 3]>> = corners.iter().map(|v| normals.get(&(*id, *v)).copied()).collect();
            self.face(model, corners, &corner_n, colour, uv);
        }
    }

    fn face(
        &mut self,
        model: &genos_meshkernel::Model,
        corners: &[u64],
        corner_n: &[Option<[f64; 3]>],
        colour: Option<[f32; 3]>,
        uv: Option<&std::collections::BTreeMap<u64, [f64; 2]>>,
    ) {
        let points: Vec<[f64; 3]> = corners
            .iter()
            .filter_map(|id| model.vertices.get(id).copied())
            .collect();
        if points.len() != corners.len() {
            return;
        }
        for [a, b, c] in triangulate(&points) {
            if let Some(uv) = uv {
                for k in [a, b, c] {
                    let t = uv.get(&corners[k]).copied().unwrap_or([0.0; 2]);
                    self.texcoords.push([f32_from_f64(t[0]), f32_from_f64(t[1])]);
                }
            }
            let flat = unit(cross(sub(points[b], points[a]), sub(points[c], points[a])));
            for k in [a, b, c] {
                self.positions.push(narrow(points[k]));
                self.normals.push(corner_n.get(k).copied().flatten().map_or(flat, narrow));
            }
        }
        if !self.colors.is_empty() || colour.is_some() {
            self.colors.resize(self.positions.len(), colour.unwrap_or(COLOR));
        }
    }
}

/// The open documents a placement reads: the program's, or a test's.
pub trait Documents {
    fn revision(&self, name: &str) -> Option<u64>;
    /// # Errors
    /// The document is not open, or is not one that has triangles.
    fn soup(&self, name: &str) -> Result<Soup, String>;
}

/// The documents the document tools hold.
pub struct Open;

impl Documents for Open {
    fn revision(&self, name: &str) -> Option<u64> {
        crate::mesh_documents::revision(name)
    }

    fn soup(&self, name: &str) -> Result<Soup, String> {
        crate::mesh_documents::soup(name)
    }
}

/// Where and how large: the transform of a `Model` row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub translation: [f32; 3],
    /// A unit quaternion, x y z w.
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

impl Transform {
    pub const IDENTITY: Self = Self {
        translation: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
    };

    fn of(model: &Model) -> Self {
        Self {
            translation: model.translation,
            rotation: model.rotation,
            scale: model.scale,
        }
    }

    /// The column-major matrix: scale, then rotate, then translate.
    #[must_use]
    pub fn pose(&self) -> [f32; 16] {
        let [x, y, z, w] = self.rotation;
        let columns = [
            [
                1.0 - 2.0 * (y * y + z * z),
                2.0 * (x * y + z * w),
                2.0 * (x * z - y * w),
            ],
            [
                2.0 * (x * y - z * w),
                1.0 - 2.0 * (x * x + z * z),
                2.0 * (y * z + x * w),
            ],
            [
                2.0 * (x * z + y * w),
                2.0 * (y * z - x * w),
                1.0 - 2.0 * (x * x + y * y),
            ],
        ];
        let mut pose = [0.0; 16];
        for (column, axis) in columns.iter().enumerate() {
            for (row, value) in axis.iter().enumerate() {
                pose[column * 4 + row] = value * self.scale[column];
            }
        }
        pose[12..15].copy_from_slice(&self.translation);
        pose[15] = 1.0;
        pose
    }
}

/// One placement the program is keeping in step.
#[derive(Clone, Debug)]
pub struct Placed {
    handle: SceneHandle,
    doc: String,
    revision: u64,
    object: usize,
    pose: [f32; 16],
    /// The row's transform when last seen, for putting it back in a new world.
    transform: Transform,
    /// The texture drawn and its surface in the world, so an edit that keeps
    /// the texture does not add it to the atlas again.
    texture: Option<(String, usize)>,
}

/// The world surface for the document's texture `path`: the cached one when
/// the path is unchanged, else the image read and added to the colour atlas.
/// An image that no longer reads draws the part colours instead.
fn texture_surface(world: &mut World, cache: &mut Option<(String, usize)>, path: Option<&str>) -> Option<usize> {
    let path = path?;
    if let Some((cached, surface)) = cache {
        if cached == path {
            return Some(*surface);
        }
    }
    let image = std::fs::read(path).ok().and_then(|b| genos_load::decode_image(&b).ok())?;
    let surface = world.add_color_surface(image.width, image.height, image.pixels)?;
    *cache = Some((path.to_owned(), surface));
    Some(surface)
}

/// The corners of the box around `positions`, low then high.
fn extent(positions: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let mut low = [f32::MAX; 3];
    let mut high = [f32::MIN; 3];
    for point in positions {
        for axis in 0..3 {
            low[axis] = low[axis].min(point[axis]);
            high[axis] = high[axis].max(point[axis]);
        }
    }
    (low, high)
}

/// The box in the world around the local box `low`..`high` under `pose`.
pub(crate) fn world_bounds(pose: &[f32; 16], low: [f32; 3], high: [f32; 3]) -> Bounds {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for corner in 0..8_u8 {
        let local = [
            if corner & 1 == 0 { low[0] } else { high[0] },
            if corner & 2 == 0 { low[1] } else { high[1] },
            if corner & 4 == 0 { low[2] } else { high[2] },
        ];
        for axis in 0..3 {
            let at = pose[12 + axis]
                + pose[axis] * local[0]
                + pose[4 + axis] * local[1]
                + pose[8 + axis] * local[2];
            lo[axis] = lo[axis].min(at);
            hi[axis] = hi[axis].max(at);
        }
    }
    Bounds {
        center: [
            f32::midpoint(lo[0], hi[0]),
            f32::midpoint(lo[1], hi[1]),
            f32::midpoint(lo[2], hi[2]),
        ],
        half: [
            (hi[0] - lo[0]) * 0.5,
            (hi[1] - lo[1]) * 0.5,
            (hi[2] - lo[2]) * 0.5,
        ],
    }
}

fn row(doc: &str, transform: &Transform, soup: &Soup, bounds: Bounds) -> Model {
    let triangles = u64::try_from(soup.positions.len() / 3).unwrap_or(u64::MAX);
    Model {
        name: doc.to_owned(),
        asset: String::new(),
        source: format!("{DOCUMENT_SOURCE}{doc}"),
        translation: transform.translation,
        rotation: transform.rotation,
        scale: transform.scale,
        vertices: u64::try_from(soup.positions.len()).unwrap_or(u64::MAX),
        submeshes: 1,
        triangles,
        materials: Vec::new(),
        clips: Vec::new(),
        joints: Vec::new(),
        skeleton: String::new(),
        center: bounds.center,
        half: bounds.half,
    }
}

/// Draw the document `doc` in the world at `transform`. `base` is how many
/// of the world's objects the mesh viewer owns the front of: the new object
/// goes at the end of those, and `base` grows, so the viewer's own
/// bookkeeping keeps it.
///
/// # Errors
/// The document has no triangles to draw, or the scene store is full.
pub fn place(
    world: &mut World,
    placed: &mut Vec<Placed>,
    base: &mut Option<usize>,
    doc: &str,
    transform: Transform,
    soup: Soup,
) -> Result<SceneHandle, String> {
    if soup.positions.is_empty() {
        return Err(format!(
            "{doc} has no face to draw yet; add some geometry first"
        ));
    }
    let (low, high) = extent(&soup.positions);
    let pose = transform.pose();
    let bounds = world_bounds(&pose, low, high);
    let handle = world
        .scene
        .spawn_model(row(doc, &transform, &soup, bounds))
        .map_err(|e| format!("the scene has no room for {doc}: {e:?}"))?;
    let revision = soup.revision;
    let mut texture = None;
    let surface = texture_surface(world, &mut texture, soup.texture.as_deref());
    let object = drawing(soup, pose, bounds, surface);
    let at = base.unwrap_or(world.objects.len());
    world.objects.insert(at, object);
    if let Some(base) = base {
        *base += 1;
    }
    placed.push(Placed {
        handle,
        doc: doc.to_owned(),
        revision,
        object: at,
        pose,
        transform,
        texture,
    });
    Ok(handle)
}

/// The draw object for a document's triangles at `pose`.
fn drawing(soup: Soup, pose: [f32; 16], bounds: Bounds, surface: Option<usize>) -> Object {
    Object {
        hidden: false,
        affects_light: false,
        bounds,
        kind: DrawKind::Mesh {
            vertices: soup.positions.into(),
            normals: soup.normals.into(),
            texcoords: (if surface.is_some() { soup.texcoords } else { Vec::new() }).into(),
            color: if surface.is_some() { [1.0; 3] } else { COLOR },
            colors: (if surface.is_some() { Vec::new() } else { soup.colors }).into(),
            pose,
            emission: [0.0; 3],
            surface,
        },
    }
}

/// Draw the placements again in a world rebuilt from the same scene (the
/// editor wrote its copy of the scene back). The rows came across with the
/// scene but their draw objects did not. A placement whose row is gone was
/// deleted, and one whose document closed or has no face is dropped.
pub fn reattach(world: &mut World, placed: &mut Vec<Placed>, documents: &dyn Documents) {
    placed.retain_mut(|item| {
        let Some(model) = world
            .scene
            .models()
            .find(|(handle, _)| *handle == item.handle)
            .map(|(_, model)| model.clone())
        else {
            return false;
        };
        let Ok(soup) = documents.soup(&item.doc) else {
            return false;
        };
        if soup.positions.is_empty() {
            return false;
        }
        let transform = Transform::of(&model);
        let pose = transform.pose();
        let (low, high) = extent(&soup.positions);
        item.revision = soup.revision;
        item.pose = pose;
        item.transform = transform;
        item.object = world.objects.len();
        // The surfaces went with the old world.
        item.texture = None;
        let surface = texture_surface(world, &mut item.texture, soup.texture.as_deref());
        world.objects.push(drawing(soup, pose, world_bounds(&pose, low, high), surface));
        true
    });
}

/// Bring every placement up to date: the document's new triangles when its
/// revision moved, and the row's transform. A placement whose row was
/// removed, or whose object is gone, is dropped from the list.
pub fn sync(world: &mut World, placed: &mut Vec<Placed>, documents: &dyn Documents) {
    placed.retain_mut(|item| {
        let Some(model) = world
            .scene
            .models()
            .find(|(handle, _)| *handle == item.handle)
            .map(|(_, model)| model.clone())
        else {
            return false;
        };
        let revision = documents.revision(&item.doc).unwrap_or(item.revision);
        // An edit can leave no face; the last drawing stays then.
        let fresh = (revision != item.revision)
            .then(|| documents.soup(&item.doc).ok())
            .flatten()
            .filter(|soup| !soup.positions.is_empty());
        let fresh_surface = fresh
            .as_ref()
            .and_then(|soup| texture_surface(world, &mut item.texture, soup.texture.as_deref()));
        let Some(object) = world.objects.get_mut(item.object) else {
            return false;
        };
        let DrawKind::Mesh {
            vertices,
            normals,
            colors,
            texcoords,
            color,
            surface,
            pose,
            ..
        } = &mut object.kind
        else {
            return false;
        };
        let transform = Transform::of(&model);
        item.transform = transform;
        let wanted = transform.pose();
        if revision == item.revision && wanted.map(f32::to_bits) == item.pose.map(f32::to_bits) {
            return true;
        }
        let mut next = model.clone();
        if revision != item.revision {
            if let Some(soup) = fresh {
                next.vertices = u64::try_from(soup.positions.len()).unwrap_or(u64::MAX);
                next.triangles = next.vertices / 3;
                *vertices = soup.positions.into();
                *normals = soup.normals.into();
                *colors = (if fresh_surface.is_some() { Vec::new() } else { soup.colors }).into();
                *texcoords = (if fresh_surface.is_some() { soup.texcoords } else { Vec::new() }).into();
                *color = if fresh_surface.is_some() { [1.0; 3] } else { COLOR };
                *surface = fresh_surface;
            }
            item.revision = revision;
        }
        *pose = wanted;
        item.pose = wanted;
        let (low, high) = extent(vertices);
        let bounds = world_bounds(&wanted, low, high);
        object.bounds = bounds;
        next.center = bounds.center;
        next.half = bounds.half;
        if next != model {
            // The row was read a moment ago, so this cannot find it stale.
            let _ = world.scene.replace_model(item.handle, next);
        }
        true
    });
}

/// Put the placements back in a world that replaced the old one (the mesh
/// workspace was read again), each at the transform it last had. A document
/// that has closed since is not put back.
pub fn replant(
    world: &mut World,
    placed: &mut Vec<Placed>,
    base: &mut Option<usize>,
    documents: &dyn Documents,
) {
    for item in std::mem::take(placed) {
        if let Ok(soup) = documents.soup(&item.doc) {
            // A document with no face now has nothing to draw until it has one.
            let _ = place(world, placed, base, &item.doc, item.transform, soup);
        }
    }
}

/// The placements of the app, and what is known of the world they are in.
#[derive(Default)]
pub struct Placements {
    list: Vec<Placed>,
    /// The scene entry the list was last in step with.
    entry: Option<usize>,
    /// The world was built again since the last sync.
    pub replaced: bool,
    /// The world was built again from the same scene (the editor wrote its
    /// copy back): the rows are there, the draw objects are not.
    pub rebuilt: bool,
}

impl crate::App {
    /// `mesh_doc_place`, or `None` for any other tool.
    pub(crate) fn place_command(
        &mut self,
        tool: &str,
        args: &Value,
    ) -> Option<Result<Value, String>> {
        (tool == "mesh_doc_place").then(|| self.place_document(args))
    }

    fn place_document(&mut self, args: &Value) -> Result<Value, String> {
        let (doc, transform) = parse(args, &self.entry().name)?;
        let soup = Open.soup(&doc)?;
        let revision = soup.revision;
        // A world built since the last frame gets its placements first.
        self.sync_placed();
        let world = match &mut self.show {
            crate::Show::Stress(stage) => &mut stage.world,
            crate::Show::Still(world) => world,
        };
        let handle = place(
            world,
            &mut self.placements.list,
            &mut self.mesh_overlay,
            &doc,
            transform,
            soup,
        )?;
        self.placements.entry = Some(self.index);
        let model = world
            .scene
            .models()
            .find(|(at, _)| *at == handle)
            .map(|(_, model)| model.clone());
        self.note(&format!(
            "placed {doc} in the scene as {DOCUMENT_SOURCE}{doc}"
        ));
        Ok(reply(handle, &doc, revision, model.as_ref()))
    }

    /// Once a frame: put the placements back after the world was built
    /// again, then bring them up to their documents.
    pub(crate) fn sync_placed(&mut self) {
        if self.load.is_some() {
            return;
        }
        let rebuilt = std::mem::take(&mut self.placements.rebuilt);
        if self.placements.list.is_empty() {
            return;
        }
        let world = match &mut self.show {
            crate::Show::Stress(stage) => &mut stage.world,
            crate::Show::Still(world) => world,
        };
        if std::mem::take(&mut self.placements.replaced) {
            if self.placements.entry == Some(self.index) {
                replant(
                    world,
                    &mut self.placements.list,
                    &mut self.mesh_overlay,
                    &Open,
                );
            } else {
                // Another scene: the placements were of the one that was left.
                self.placements.list.clear();
            }
        } else if rebuilt {
            reattach(world, &mut self.placements.list, &Open);
        }
        sync(world, &mut self.placements.list, &Open);
    }
}

/// `mesh_doc_place`: the arguments as a document name and a transform.
///
/// # Errors
/// A field is the wrong shape, an unknown one is given, or `scene` names a
/// scene other than the one that is open.
pub fn parse(args: &Value, open: &str) -> Result<(String, Transform), String> {
    if let Value::Object(pairs) = args {
        if let Some((key, _)) = pairs
            .iter()
            .find(|(key, _)| !PLACE_ARGS.contains(&key.as_str()))
        {
            return Err(format!(
                "mesh_doc_place has no field {key}; it takes {}",
                PLACE_ARGS.join(", ")
            ));
        }
    }
    let name = args
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .ok_or("mesh_doc_place needs name, the open document")?;
    if let Some(scene) = args.get("scene") {
        let scene = scene.as_str().ok_or("scene is text")?;
        if scene != open {
            return Err(format!(
                "the open scene is {open}, not {scene}; load_scene it first"
            ));
        }
    }
    let translation = numbers::<3>(args, "translation")?.unwrap_or([0.0; 3]);
    let scale = match args.get("scale") {
        Some(value) if value.as_f64().is_some() => [f32_from_f64(value.as_f64().unwrap_or(1.0)); 3],
        _ => numbers::<3>(args, "scale")?.unwrap_or([1.0; 3]),
    };
    if scale.iter().any(|s| !(s.is_finite() && *s > 0.0)) {
        return Err("scale is above 0".into());
    }
    let rotation = match numbers::<4>(args, "rotation")? {
        None => Transform::IDENTITY.rotation,
        Some(q) => {
            let length = q.iter().map(|c| c * c).sum::<f32>().sqrt();
            if !(length.is_finite() && length > 1e-6) {
                return Err("rotation is a quaternion x y z w, not all zero".into());
            }
            [q[0] / length, q[1] / length, q[2] / length, q[3] / length]
        }
    };
    Ok((
        name.to_owned(),
        Transform {
            translation,
            rotation,
            scale,
        },
    ))
}

fn numbers<const N: usize>(args: &Value, key: &str) -> Result<Option<[f32; N]>, String> {
    let Some(value) = args.get(key) else {
        return Ok(None);
    };
    let Value::Array(items) = value else {
        return Err(format!("{key} is a list of {N} numbers"));
    };
    if items.len() != N {
        return Err(format!(
            "{key} is a list of {N} numbers, not {}",
            items.len()
        ));
    }
    let mut out = [0.0; N];
    for (slot, item) in out.iter_mut().zip(items) {
        let number = item
            .as_f64()
            .filter(|n| n.is_finite())
            .ok_or_else(|| format!("{key} is a list of {N} numbers"))?;
        *slot = f32_from_f64(number);
    }
    Ok(Some(out))
}

/// The reply to a placement.
#[must_use]
pub fn reply(handle: SceneHandle, doc: &str, soup_revision: u64, model: Option<&Model>) -> Value {
    let floats =
        |values: &[f32]| json::array(values.iter().map(|v| json::float(f64::from(*v))).collect());
    let count = |n: u64| json::int(i64::try_from(n).unwrap_or(i64::MAX));
    let mut pairs = vec![
        ("doc", json::string(doc.to_owned())),
        (
            "handle",
            json::object([
                ("index", json::int(i64::from(handle.index()))),
                ("generation", json::int(i64::from(handle.generation()))),
            ]),
        ),
        ("source", json::string(format!("{DOCUMENT_SOURCE}{doc}"))),
        ("revision", count(soup_revision)),
    ];
    if let Some(model) = model {
        pairs.push(("triangles", count(model.triangles)));
        pairs.push(("translation", floats(&model.translation)));
        pairs.push(("center", floats(&model.center)));
        pairs.push(("half", floats(&model.half)));
    }
    Value::Object(
        pairs
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

pub(crate) fn narrow_one(value: f64) -> f32 {
    f32_from_f64(value)
}

pub(crate) fn narrow(point: [f64; 3]) -> [f32; 3] {
    [
        f32_from_f64(point[0]),
        f32_from_f64(point[1]),
        f32_from_f64(point[2]),
    ]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(v: [f64; 3]) -> [f32; 3] {
    let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if length < 1e-12 {
        return [0.0, 1.0, 0.0];
    }
    narrow([v[0] / length, v[1] / length, v[2] / length])
}

#[cfg(test)]
mod tests {
    use super::*;
    use genos_mcp::json;
    use genos_scene::{Floor, Scene, Vec3};

    fn blank() -> World {
        World::from_scene(Scene::empty(Floor {
            position: Vec3::new(0.0, 0.0, 0.0),
            half_x: 1.0,
            half_z: 1.0,
            color: [0.5; 3],
        }))
    }

    fn ask(tool: &str, args: &str) -> Result<Value, String> {
        crate::mesh_documents::run(None, tool, &json::parse(args).expect("json")).expect("ours")
    }

    fn close(name: &str) {
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
    }

    fn open_native(name: &str, primitive: &str) {
        close(name);
        ask(
            "mesh_doc_open",
            &format!(r#"{{"name":"{name}","native":{{"primitive":{primitive}}}}}"#),
        )
        .expect("open");
    }

    struct Map(std::collections::BTreeMap<String, Soup>);

    impl Documents for Map {
        fn revision(&self, name: &str) -> Option<u64> {
            self.0.get(name).map(|soup| soup.revision)
        }

        fn soup(&self, name: &str) -> Result<Soup, String> {
            self.0
                .get(name)
                .cloned()
                .ok_or_else(|| format!("{name} is not open"))
        }
    }

    fn quad() -> Soup {
        let mut soup = Soup::new(1);
        let mut model = genos_meshkernel::Model::default();
        model.vertices.insert(1, [0.0, 0.0, 0.0]);
        model.vertices.insert(2, [2.0, 0.0, 0.0]);
        model.vertices.insert(3, [2.0, 0.0, 2.0]);
        model.vertices.insert(4, [0.0, 0.0, 2.0]);
        // Counter-clockwise from +y, as the kernel winds a face.
        model.faces.insert(1, vec![1, 4, 3, 2]);
        soup.add_mesh(&genos_meshkernel::Mesh::from_model(model));
        soup
    }

    #[test]
    fn a_coloured_part_draws_its_triangles_in_its_colour() {
        let mut mesh = genos_meshkernel::Mesh::default();
        for (id, p) in [(1, [0.0, 0.0, 0.0]), (2, [2.0, 0.0, 0.0]), (3, [2.0, 0.0, 2.0]), (4, [0.0, 0.0, 2.0]), (5, [4.0, 0.0, 0.0]), (6, [4.0, 0.0, 2.0])] {
            mesh.model.vertices.insert(id, p);
        }
        mesh.model.faces.insert(1, vec![1, 4, 3, 2]);
        mesh.model.faces.insert(2, vec![2, 3, 6, 5]);
        assert!(mesh.add_part("left", None, &[1, 2, 3, 4], &[]).is_ok());
        assert!(mesh.set_part_color("left", Some([0.25, 0.5, 0.75])).is_ok());
        let mut soup = Soup::new(1);
        soup.add_mesh(&mesh);
        assert_eq!(soup.colors.len(), soup.positions.len(), "one colour per drawn vertex");
        assert_eq!(soup.colors[..6], [[0.25, 0.5, 0.75]; 6], "face 1 is the part's");
        assert_eq!(soup.colors[6..], [COLOR; 6], "face 2 has no coloured part");
    }

    #[test]
    fn a_quad_becomes_two_triangles_with_a_flat_normal() {
        let soup = quad();
        assert_eq!(soup.positions.len(), 6);
        assert_eq!(soup.positions[0], [0.0, 0.0, 0.0]);
        assert!(
            soup.normals
                .iter()
                .all(|n| n.map(f32::to_bits) == [0.0, 1.0, 0.0].map(f32::to_bits)),
            "{:?}",
            soup.normals
        );
    }

    #[test]
    fn identity_scale_and_a_turn_build_the_pose_the_bounds_follow() {
        assert_eq!(Transform::IDENTITY.pose()[0], 1.0);
        assert_eq!(Transform::IDENTITY.pose()[15], 1.0);
        let moved = Transform {
            translation: [1.0, 2.0, 3.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [2.0, 1.0, 1.0],
        };
        let pose = moved.pose();
        assert_eq!(pose[0], 2.0);
        assert_eq!([pose[12], pose[13], pose[14]], [1.0, 2.0, 3.0]);
        // 90 degrees about y: (1, 0, 0) goes to (0, 0, -1).
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let turned = Transform {
            translation: [0.0; 3],
            rotation: [0.0, half, 0.0, half],
            scale: [1.0; 3],
        };
        let pose = turned.pose();
        let at = [pose[0] + pose[12], pose[1] + pose[13], pose[2] + pose[14]];
        assert!(
            (at[0]).abs() < 1e-6 && (at[1]).abs() < 1e-6 && (at[2] + 1.0).abs() < 1e-6,
            "{at:?}"
        );
        let bounds = world_bounds(&moved.pose(), [0.0; 3], [1.0, 1.0, 1.0]);
        assert!((bounds.center[0] - 2.0).abs() < 1e-6, "{:?}", bounds.center);
        assert!((bounds.half[0] - 1.0).abs() < 1e-6, "{:?}", bounds.half);
        assert!((bounds.center[1] - 2.5).abs() < 1e-6, "{:?}", bounds.center);
    }

    #[test]
    fn place_arguments_are_checked() {
        let ok = parse(
            &json::parse(r#"{"name":"box","translation":[1,2,3],"scale":2}"#).expect("json"),
            "room",
        )
        .expect("ok");
        assert_eq!(ok.0, "box");
        assert_eq!(ok.1.translation, [1.0, 2.0, 3.0]);
        assert_eq!(ok.1.scale, [2.0, 2.0, 2.0]);
        let typo = parse(
            &json::parse(r#"{"name":"box","nmae":"x"}"#).expect("json"),
            "room",
        )
        .expect_err("typo");
        assert!(typo.contains("no field nmae"), "{typo}");
        let missing = parse(&json::parse("{}").expect("json"), "room").expect_err("name");
        assert!(missing.contains("needs name"), "{missing}");
        let scene = parse(
            &json::parse(r#"{"name":"box","scene":"other"}"#).expect("json"),
            "room",
        )
        .expect_err("scene");
        assert!(scene.contains("open scene is room"), "{scene}");
        let scale = parse(
            &json::parse(r#"{"name":"box","scale":0}"#).expect("json"),
            "room",
        )
        .expect_err("scale");
        assert!(scale.contains("scale is above 0"), "{scale}");
        let rotation = parse(
            &json::parse(r#"{"name":"box","rotation":[0,0,0,0]}"#).expect("json"),
            "room",
        )
        .expect_err("rot");
        assert!(rotation.contains("quaternion"), "{rotation}");
    }

    #[test]
    fn a_textured_document_draws_its_image_through_its_uvs_and_an_edit_keeps_the_surface() {
        const NAME: &str = "place_textured_box";
        open_native(NAME, r#"{"kind":"cuboid","size":[2,2,2]}"#);
        let dir = std::env::temp_dir().join(format!("genos-place-texture-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("albedo.png");
        // 2 x 2, BGRA: red, green / blue, white.
        let bgra = [0, 0, 255, 255, 0, 255, 0, 255, 255, 0, 0, 255, 255, 255, 255, 255];
        std::fs::write(&path, genos_debug::png::encode_png(2, 2, &bgra)).expect("png");
        let command = |c: &str| ask("mesh_doc_command", &format!(r#"{{"name":"{NAME}","command":{c}}}"#));
        command(r#"{"command":"add_part","name":"box","vertices":[1,2,3,4,5,6,7,8]}"#).expect("part");
        command(r#"{"command":"set_part_color","name":"box","color":[0.2,0.3,0.4]}"#).expect("part color");
        command(r#"{"command":"project_uvs","projection":"box"}"#).expect("uvs");
        let set = command(&format!(r#"{{"command":"set_texture","path":"{}"}}"#, path.display())).expect("texture");
        assert!(format!("{set:?}").contains("unmapped_faces"), "{set:?}");
        assert!(command(r#"{"command":"set_texture","path":"/no/such/albedo.png"}"#).is_err(), "a missing image is refused");

        let mut world = blank();
        let mut placed = Vec::new();
        let mut base = None;
        place(&mut world, &mut placed, &mut base, NAME, Transform::IDENTITY, Open.soup(NAME).expect("soup")).expect("place");
        let object = placed[0].object;
        let DrawKind::Mesh { vertices, texcoords, color, colors, surface, .. } = &world.objects[object].kind else {
            panic!("the object is a mesh");
        };
        assert_eq!(texcoords.len(), vertices.len(), "one texture coordinate per drawn vertex");
        assert_eq!(*color, [1.0; 3], "a textured mesh multiplies by white, not grey");
        assert!(colors.is_empty(), "a textured mesh does not tint the texture with part colours");
        let surface = surface.expect("a textured document draws through a surface");
        let rect = world.surfaces[surface].color;
        assert_eq!([rect[2], rect[3]], [2, 2], "the image's size in the atlas");
        let atlas = &world.color_atlas;
        let texel = |x: u32, y: u32| {
            let at = (((rect[1] + y) * atlas.width + rect[0] + x) * 4) as usize;
            atlas.rgba[at..at + 4].to_vec()
        };
        assert_eq!(texel(0, 0), vec![255, 0, 0, 255], "top-left texel is the image's red");
        assert_eq!(texel(1, 1), vec![255, 255, 255, 255]);

        let atlas_height = atlas.height;
        command(r#"[{"command":"select_mode","mode":"face"},{"command":"select","by":"ids","faces":[6]},{"command":"select_extrude","distance":1}]"#).expect("edit");
        sync(&mut world, &mut placed, &Open);
        let DrawKind::Mesh { surface: after, colors: fallback_colors, .. } = &world.objects[object].kind else {
            panic!("the object is a mesh");
        };
        assert_eq!(world.color_atlas.height, atlas_height, "the same texture is not added again");
        // The extrusion's new faces have no UVs, so the document draws its part colours.
        assert_eq!(*after, None);
        assert!(!fallback_colors.is_empty(), "falling back from texture restores part colours");
        command(r#"{"command":"project_uvs","projection":"box"}"#).expect("uvs again");
        sync(&mut world, &mut placed, &Open);
        let DrawKind::Mesh { surface: back, texcoords, vertices, colors: back_colors, .. } = &world.objects[object].kind else {
            panic!("the object is a mesh");
        };
        assert_eq!(*back, Some(surface), "mapped again, it draws through the cached surface");
        assert_eq!(texcoords.len(), vertices.len());
        assert!(back_colors.is_empty(), "mapped again, part colours do not tint the texture");
        assert_eq!(world.color_atlas.height, atlas_height);
        close(NAME);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_native_mesh_is_placed_and_the_row_and_object_follow_an_edit() {
        const NAME: &str = "place_e2e_box";
        open_native(NAME, r#"{"kind":"cuboid","size":[2,2,2]}"#);
        let soup = Open.soup(NAME).expect("soup");
        let opened = soup.revision;
        assert_eq!(soup.positions.len(), 36, "a cube is twelve triangles");
        let mut world = blank();
        let mut placed = Vec::new();
        let mut base = None;
        let handle = place(
            &mut world,
            &mut placed,
            &mut base,
            NAME,
            Transform::IDENTITY,
            soup,
        )
        .expect("place");
        let model = world
            .scene
            .models()
            .find(|(at, _)| *at == handle)
            .map(|(_, model)| model.clone())
            .expect("row");
        assert_eq!(model.document(), Some(NAME));
        assert_eq!(model.source, format!("{DOCUMENT_SOURCE}{NAME}"));
        assert_eq!(model.triangles, 12);
        assert!(
            world.scene.saved_models().next().is_none(),
            "a live row is not saved"
        );
        let object = placed[0].object;
        let DrawKind::Mesh { vertices, pose, .. } = &world.objects[object].kind else {
            panic!("the object is a mesh");
        };
        assert_eq!(vertices.len(), 36);
        assert_eq!(pose[13], 0.0);

        ask("mesh_doc_command", &format!(r#"{{"name":"{NAME}","command":[{{"command":"select","by":"ids","mode":"face","faces":[6]}},{{"command":"select_extrude","distance":1}}]}}"#)).expect("edit");
        assert_eq!(Open.revision(NAME), Some(opened + 1));
        sync(&mut world, &mut placed, &Open);
        let model = world
            .scene
            .models()
            .find(|(at, _)| *at == handle)
            .map(|(_, model)| model.clone())
            .expect("row");
        assert_eq!(model.triangles, 20, "the extruded cube has ten quads");
        let DrawKind::Mesh { vertices, .. } = &world.objects[object].kind else {
            panic!("the object is a mesh");
        };
        assert_eq!(vertices.len(), 60);
        assert_eq!(placed[0].revision, opened + 1);
        // The box grew: a 2-unit cube around the origin after a unit extrude is taller than 2.
        assert!(
            model.half.iter().any(|h| *h > 1.0 + 1e-4),
            "{:?}",
            model.half
        );

        let mut moved = model.clone();
        moved.translation = [4.0, 0.0, 0.0];
        world.scene.replace_model(handle, moved).expect("move");
        sync(&mut world, &mut placed, &Open);
        let DrawKind::Mesh { pose, .. } = &world.objects[object].kind else {
            panic!("the object is a mesh");
        };
        assert!((pose[12] - 4.0).abs() < 1e-6, "{pose:?}");
        let model = world
            .scene
            .models()
            .find(|(at, _)| *at == handle)
            .map(|(_, model)| model.clone())
            .expect("row");
        assert!((model.center[0] - 4.0).abs() < 1e-4, "{:?}", model.center);

        close(NAME);
    }

    #[test]
    fn a_closed_document_and_a_missing_field_are_refused_and_replant_keeps_an_open_one() {
        const NAME: &str = "place_e2e_replant";
        assert!(Open
            .soup("place_e2e_missing")
            .unwrap_err()
            .contains("not an open native mesh"));
        open_native(NAME, r#"{"kind":"cuboid","size":[1,1,1]}"#);
        let soup = Open.soup(NAME).expect("soup");
        let docs = Map({
            let mut map = std::collections::BTreeMap::new();
            map.insert(NAME.to_owned(), soup.clone());
            map
        });
        let mut world = blank();
        let mut placed = Vec::new();
        let mut base = None;
        place(
            &mut world,
            &mut placed,
            &mut base,
            NAME,
            Transform {
                translation: [3.0, 0.0, 0.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0; 3],
            },
            soup,
        )
        .expect("place");
        let mut next = blank();
        let mut base = None;
        replant(&mut next, &mut placed, &mut base, &docs);
        assert_eq!(placed.len(), 1);
        assert_eq!(next.scene.models().count(), 1);
        let model = next
            .scene
            .models()
            .next()
            .map(|(_, model)| model.clone())
            .expect("row");
        assert_eq!(model.translation, [3.0, 0.0, 0.0]);
        close(NAME);
        assert!(Open.soup(NAME).is_err());
    }

    #[test]
    fn a_world_rebuilt_from_its_scene_draws_the_placement_again_and_follows_edits() {
        let mut docs = Map(std::collections::BTreeMap::from([("quad".to_owned(), quad())]));
        let mut world = blank();
        let mut placed = Vec::new();
        let handle = place(&mut world, &mut placed, &mut None, "quad", Transform::IDENTITY, quad()).expect("place");
        // The editor writes its copy of the scene back: the row comes, the drawing does not.
        let mut world = World::from_scene(world.scene.clone());
        let before = world.objects.len();
        reattach(&mut world, &mut placed, &docs);
        assert_eq!(placed.len(), 1);
        assert_eq!(world.objects.len(), before + 1);
        let DrawKind::Mesh { vertices, .. } = &world.objects[placed[0].object].kind else {
            panic!("the placement draws a mesh");
        };
        assert_eq!(vertices.len(), 6);
        // An edit after the rebuild still reaches the drawing.
        let mut edited = quad();
        edited.revision = 2;
        edited.positions.truncate(3);
        edited.normals.truncate(3);
        docs.0.insert("quad".to_owned(), edited);
        sync(&mut world, &mut placed, &docs);
        let DrawKind::Mesh { vertices, .. } = &world.objects[placed[0].object].kind else {
            panic!("the placement draws a mesh");
        };
        assert_eq!(vertices.len(), 3);
        // A row the editor deleted takes its placement with it.
        world.scene.despawn_model(handle).expect("remove");
        let mut world = World::from_scene(world.scene.clone());
        reattach(&mut world, &mut placed, &docs);
        assert!(placed.is_empty());
    }

    #[test]
    fn an_empty_mesh_is_not_placed() {
        const NAME: &str = "place_e2e_empty";
        close(NAME);
        ask(
            "mesh_doc_open",
            &format!(r#"{{"name":"{NAME}","native":{{}}}}"#),
        )
        .expect("open");
        let err = Open
            .soup(NAME)
            .and_then(|soup| {
                let mut world = blank();
                let mut placed = Vec::new();
                let mut base = None;
                place(
                    &mut world,
                    &mut placed,
                    &mut base,
                    NAME,
                    Transform::IDENTITY,
                    soup,
                )
            })
            .expect_err("empty");
        assert!(
            err.contains("no face to draw") || err.contains("no part with a face"),
            "{err}"
        );
        close(NAME);
    }
}
