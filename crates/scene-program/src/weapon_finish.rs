//! The finish (wear and dirt) of each weapon the viewer draws.
//!
//! A finish is set per open document: a weapon document, or a character
//! whose held weapon it then applies to (with every attachment). The viewer
//! draws a document with a finish from its finish layers
//! (`<stem>_albedo_clean.png`, `<stem>_orm_clean.png`, `<stem>_finish.png`
//! and the legend), composed by `genos_meshkernel::finish::compose`; a
//! document with no finish, or maps with no finish layers, draws its baked
//! maps. The values are kept in the session file (`[weapon_finish]`,
//! `document=wear,dirt`). The record is `docs/systems/weapons.md`.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use genos_mcp::json::Value;
use genos_scene::SnapshotTexture;
use genos_weapons::finish::Finish;

static FINISH: Mutex<BTreeMap<String, Finish>> = Mutex::new(BTreeMap::new());
static EPOCH: AtomicU64 = AtomicU64::new(0);

type Composed = BTreeMap<String, (Arc<SnapshotTexture>, Arc<SnapshotTexture>)>;
static COMPOSED: Mutex<Composed> = Mutex::new(BTreeMap::new());
/// Composed map pairs kept: one weapon with its attachments at two finishes.
const MAX_COMPOSED: usize = 24;

thread_local! {
    /// The finish of the document whose snapshot this thread builds now.
    static CURRENT: Cell<Option<Finish>> = const { Cell::new(None) };
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The finish set on document `name`, if any.
#[must_use]
pub fn get(name: &str) -> Option<Finish> {
    lock(&FINISH).get(name).copied()
}

/// Set (or with `None` clear) the finish of document `name`; the viewer
/// draws it again.
pub fn set(name: &str, finish: Option<Finish>) {
    let mut all = lock(&FINISH);
    let changed = match finish {
        Some(f) => all.insert(name.to_owned(), f) != Some(f),
        None => all.remove(name).is_some(),
    };
    if changed {
        EPOCH.fetch_add(1, Ordering::Relaxed);
    }
}

/// Grows by one each time a finish changes: the viewer's revision of a
/// document adds it, so a new finish draws the document again.
#[must_use]
pub fn epoch() -> u64 {
    EPOCH.load(Ordering::Relaxed)
}

/// While the guard lives, maps loaded on this thread take `name`'s finish.
pub struct Scope(Option<Finish>);

impl Drop for Scope {
    fn drop(&mut self) {
        CURRENT.with(|c| c.set(self.0));
    }
}

/// Draw the snapshot of document `name` with its finish (see [`Scope`]).
#[must_use]
pub fn scope(name: &str) -> Scope {
    let finish = get(name);
    Scope(CURRENT.with(|c| c.replace(finish)))
}

/// `{wear, dirt}` of a weapon command: set either value (0 to 1) on
/// document `name`, or `finish: null` to draw the baked maps again. Returns
/// whether the arguments held a finish.
///
/// # Errors
/// A value is not a number from 0 to 1.
pub fn command(name: &str, args: &Value, default: Option<Finish>) -> Result<bool, String> {
    let read = |key: &str| -> Result<Option<f64>, String> {
        match args.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => {
                let x = v.as_f64().ok_or_else(|| format!("{key} is a number from 0 to 1"))?;
                if (0.0..=1.0).contains(&x) {
                    Ok(Some(x))
                } else {
                    Err(format!("{key} {x} is outside 0 to 1"))
                }
            }
        }
    };
    let (wear, dirt) = (read("wear")?, read("dirt")?);
    if matches!(args.get("finish"), Some(Value::Null)) {
        set(name, None);
        return Ok(true);
    }
    if wear.is_none() && dirt.is_none() {
        return Ok(false);
    }
    let base = get(name).or(default).unwrap_or(Finish::new(0.0, 0.0));
    set(name, Some(base.with(wear, dirt)));
    Ok(true)
}

/// The reply's `finish`: the values drawn, and whether they are set or the
/// weapon's default (`baked` when the maps are drawn as baked).
#[must_use]
pub fn json(name: &str, default: Option<Finish>) -> Value {
    let (finish, source) = match (get(name), default) {
        (Some(f), _) => (Some(f), "set"),
        (None, Some(f)) => (Some(f), "default"),
        (None, None) => (None, "baked"),
    };
    let mut out = finish.map_or_else(|| genos_mcp::json::object([]), Finish::to_json);
    if let Value::Object(pairs) = &mut out {
        pairs.push(("source".to_owned(), Value::String(source.to_owned())));
    }
    out
}

/// The session file's lines: `document=wear,dirt`.
#[must_use]
pub fn to_text() -> String {
    use std::fmt::Write as _;
    lock(&FINISH).iter().fold(String::new(), |mut out, (name, f)| {
        let _ = writeln!(out, "{name}={:.3},{:.3}", f.wear(), f.dirt());
        out
    })
}

/// Put the session file's finishes back.
pub fn restore(lines: &[(String, String)]) {
    for (name, value) in lines {
        let mut it = value.split(',').map(|v| v.trim().parse::<f64>());
        if let (Some(Ok(wear)), Some(Ok(dirt))) = (it.next(), it.next()) {
            set(name, Some(Finish::new(wear, dirt)));
        }
    }
}

/// The colour map and the roughness and metallic maps of the document
/// whose colour map is `albedo` (`<stem>_albedo.png`), composed at the
/// finish of the snapshot being built, each at most `longest` pixels on a
/// side; `None` when there is no finish or the maps have no finish layers.
#[must_use]
pub fn maps(albedo: &Path, longest: u32) -> Option<(Arc<SnapshotTexture>, Arc<SnapshotTexture>, Arc<SnapshotTexture>)> {
    let finish = CURRENT.with(Cell::get)?;
    let stem = albedo.to_string_lossy().strip_suffix("_albedo.png")?.to_owned();
    let key = format!("{stem}@{longest}@{}@{}", finish.wear, finish.dirt);
    let cached = lock(&COMPOSED).get(&key).cloned();
    let (colour, orm) = if let Some(pair) = cached {
        pair
    } else {
        let pair = compose(&stem, longest, finish)?;
        let mut kept = lock(&COMPOSED);
        if kept.len() >= MAX_COMPOSED {
            kept.clear();
        }
        kept.insert(key, pair.clone());
        pair
    };
    Some((colour, channel(&orm, 1), channel(&orm, 2)))
}

fn compose(stem: &str, longest: u32, finish: Finish) -> Option<(Arc<SnapshotTexture>, Arc<SnapshotTexture>)> {
    let read = |suffix: &str| crate::mesh_snapshot::texture_at(&format!("{stem}{suffix}"), longest);
    let (albedo, orm) = (read("_albedo_clean.png")?, read("_orm_clean.png")?);
    // The finish layer is not halved like a colour (a mean of material
    // indices and thresholds means nothing): it is read at full size and
    // every n-th texel taken.
    let bytes = std::fs::read(format!("{stem}_finish.png")).ok()?;
    let full = genos_load::decode_image(&bytes).ok()?;
    let layer = nearest(&full.pixels, full.width, full.height, albedo.width, albedo.height)?;
    if orm.width != albedo.width || orm.height != albedo.height {
        return None;
    }
    let legend = std::fs::read_to_string(format!("{stem}_materials.json")).ok()?;
    let materials = genos_meshkernel::finish::legend_materials(&legend).ok()?;
    let (colour, orm_out) = genos_meshkernel::finish::compose(&albedo.rgba, &orm.rgba, &layer, &materials, finish.wear(), finish.dirt()).ok()?;
    let made = |rgba: Vec<u8>| Arc::new(SnapshotTexture { path: String::new(), width: albedo.width, height: albedo.height, rgba });
    Some((made(colour), made(orm_out)))
}

fn channel(source: &SnapshotTexture, k: usize) -> Arc<SnapshotTexture> {
    let rgba = source.rgba.chunks(4).flat_map(|px| {
        let v = px.get(k).copied().unwrap_or(0);
        [v, v, v, 255]
    });
    Arc::new(SnapshotTexture { path: String::new(), width: source.width, height: source.height, rgba: rgba.collect() })
}

/// `rgba` (`width` x `height`) taken down to `w` x `h` by whole steps, one
/// texel of each block.
fn nearest(rgba: &[u8], width: u32, height: u32, w: u32, h: u32) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || !width.is_multiple_of(w) || !height.is_multiple_of(h) {
        return None;
    }
    let (sx, sy) = (usize::try_from(width / w).ok()?, usize::try_from(height / h).ok()?);
    let (width, w, h) = (usize::try_from(width).ok()?, usize::try_from(w).ok()?, usize::try_from(h).ok()?);
    let mut out = Vec::with_capacity(w * h * 4);
    for row in 0..h {
        for col in 0..w {
            let at = ((row * sy) * width + col * sx) * 4;
            out.extend_from_slice(rgba.get(at..at + 4)?);
        }
    }
    Some(out)
}
