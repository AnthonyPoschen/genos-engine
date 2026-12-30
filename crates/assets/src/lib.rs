//! The game's assets as one list an agent or a person can browse.
//!
//! [`Library::scan`] walks the project's asset folders and the scene folder
//! and names each asset by its path from the project root and its [`Kind`].
//! A folder that holds `project.json` is one mesh workspace, and a folder that
//! holds `asset.gsrc` is one source asset (ADR 0044); neither is walked into.
//! [`Library::used_in`] says which assets a scene reaches: the paths its file
//! names, and what those models name in turn (their textures and buffers).
//! [`thumbnail`] shrinks a texture to a small picture. The record is
//! `docs/systems/asset-browser.md`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub mod anim;
pub mod catalogue;
mod extract;
pub mod index;
pub mod key;
pub mod manifest;
pub mod mount;
pub mod recipe;
pub mod reference;
pub mod registry;
pub mod report;

pub use catalogue::Catalogue;
pub use index::{Finding, Index, Link, MeshActions, Resolution, Severity};
pub use key::Key;
pub use reference::{AssetRef, Edge};
pub use registry::Registry;

/// Folders under the project root that hold assets, and scenes.
const FOLDERS: [&str; 2] = ["assets", "debug/scenes"];
/// Folder names the walk never enters.
const SKIPPED: [&str; 3] = ["target", "node_modules", "sessions"];
/// A scene file's extension.
const SCENE: &str = "scene";

/// What an asset is, as a person sorts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// glTF, OBJ, or a cooked mesh.
    Model,
    /// An image, or a cooked texture.
    Texture,
    /// A material text file.
    Material,
    /// A mesh-workbench workspace folder.
    Mesh,
    /// An agent-editable source asset folder.
    Source,
    /// A scene file.
    Scene,
    /// A packed terrain heightfield with world cells (`.terrain`).
    Terrain,
    /// A sound.
    Sound,
    /// A Rhai script.
    Script,
    /// A skeleton shared by meshes (`.skeleton`).
    Skeleton,
    /// Skin clips for one skeleton, with optional actions (`.clips`).
    ClipSet,
    /// A base graph and layers that play a character (`.anim`).
    Animator,
    /// A material recipe the mesh build bakes (`.recipe`).
    MaterialRecipe,
    /// A weapon's mechanism data: the rig roles, travel, actions and sockets
    /// of one mesh document (`.weapon`).
    Weapon,
    /// What a family or library item is for, its files and its mounts (`.manifest`).
    Manifest,
}

impl Kind {
    /// Every kind, in the order the list groups them.
    pub const ALL: [Kind; 15] = [
        Kind::Model,
        Kind::Mesh,
        Kind::Source,
        Kind::Skeleton,
        Kind::ClipSet,
        Kind::Animator,
        Kind::Texture,
        Kind::Material,
        Kind::MaterialRecipe,
        Kind::Weapon,
        Kind::Manifest,
        Kind::Sound,
        Kind::Scene,
        Kind::Terrain,
        Kind::Script,
    ];

    /// The name an agent uses.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Kind::Model => "model",
            Kind::Texture => "texture",
            Kind::Material => "material",
            Kind::Mesh => "mesh",
            Kind::Source => "source",
            Kind::Scene => "scene",
            Kind::Terrain => "terrain",
            Kind::Sound => "sound",
            Kind::Script => "script",
            Kind::Skeleton => "skeleton",
            Kind::ClipSet => "clip_set",
            Kind::Animator => "animator",
            Kind::MaterialRecipe => "material_recipe",
            Kind::Weapon => "weapon",
            Kind::Manifest => "manifest",
        }
    }

    /// The kind an agent's name stands for.
    ///
    /// # Errors
    /// The name is not a kind; the error lists the kinds.
    pub fn parse(name: &str) -> Result<Kind, String> {
        Kind::ALL
            .into_iter()
            .find(|kind| kind.name() == name)
            .ok_or_else(|| {
                let names: Vec<&str> = Kind::ALL.iter().map(|kind| kind.name()).collect();
                format!(
                    "{name} is not an asset kind; the kinds are {}",
                    names.join(", ")
                )
            })
    }

    fn of_file(path: &Path) -> Option<Kind> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "gltf" | "glb" | "obj" | "gcook" | "gskin" => Some(Kind::Model),
            "png" | "jpg" | "jpeg" | "gtex" => Some(Kind::Texture),
            "material" => Some(Kind::Material),
            "json" => json_kind(path),
            "gmesh" => Some(Kind::Mesh),
            "skeleton" => Some(Kind::Skeleton),
            "clips" => Some(Kind::ClipSet),
            "anim" => Some(Kind::Animator),
            "recipe" => Some(Kind::MaterialRecipe),
            "weapon" => Some(Kind::Weapon),
            manifest::EXTENSION => Some(Kind::Manifest),
            "wav" | "ogg" => Some(Kind::Sound),
            SCENE => Some(Kind::Scene),
            "terrain" => Some(Kind::Terrain),
            "rhai" => Some(Kind::Script),
            _ => None,
        }
    }
}

/// One asset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    /// From the project root, with `/` between parts.
    pub path: String,
    pub kind: Kind,
    /// The file's size, or the total of a folder asset's files.
    pub bytes: u64,
}

/// What to list.
#[derive(Clone, Debug, Default)]
pub struct Query {
    pub kind: Option<Kind>,
    /// Keep paths that contain this text, ignoring case.
    pub text: Option<String>,
    /// Keep only these paths (the result of [`Library::used_in`]).
    pub only: Option<BTreeSet<String>>,
    pub offset: usize,
    /// The most to return; `None` returns the rest.
    pub limit: Option<usize>,
}

/// A page of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// How many assets matched, before the offset and the limit.
    pub total: usize,
    pub items: Vec<Asset>,
}

/// The scanned assets.
#[derive(Clone, Debug)]
pub struct Library {
    root: PathBuf,
    assets: Vec<Asset>,
}

impl Library {
    /// Scan the project at `root`. A missing folder is an empty one.
    #[must_use]
    pub fn scan(root: &Path) -> Library {
        Self::scan_folders(root, true)
    }

    /// Scan project assets and scenes without local debug output.
    #[must_use]
    pub fn scan_project(root: &Path) -> Library {
        Self::scan_folders(root, false)
    }

    fn scan_folders(root: &Path, include_debug: bool) -> Library {
        let mut assets = Vec::new();
        for folder in FOLDERS {
            walk(root, &root.join(folder), &mut assets);
        }
        if include_debug {
            walk_debug_meshes(root, &root.join("genos-debug"), 0, &mut assets);
        }
        assets.sort_by(|a, b| a.path.cmp(&b.path));
        Library {
            root: root.to_path_buf(),
            assets,
        }
    }

    /// Every asset, by path.
    #[must_use]
    pub fn assets(&self) -> &[Asset] {
        &self.assets
    }

    /// How many assets of each kind, for the kinds that have any.
    #[must_use]
    pub fn counts(&self) -> Vec<(Kind, usize)> {
        Kind::ALL
            .into_iter()
            .map(|kind| {
                (
                    kind,
                    self.assets
                        .iter()
                        .filter(|asset| asset.kind == kind)
                        .count(),
                )
            })
            .filter(|(_, n)| *n > 0)
            .collect()
    }

    /// A page of the assets that match `query`, by path.
    #[must_use]
    pub fn list(&self, query: &Query) -> Page {
        let text = query.text.as_ref().map(|t| t.to_ascii_lowercase());
        let matched: Vec<&Asset> = self
            .assets
            .iter()
            .filter(|asset| query.kind.is_none_or(|kind| asset.kind == kind))
            .filter(|asset| {
                text.as_ref()
                    .is_none_or(|t| asset.path.to_ascii_lowercase().contains(t.as_str()))
            })
            .filter(|asset| {
                query
                    .only
                    .as_ref()
                    .is_none_or(|only| only.contains(&asset.path))
            })
            .collect();
        let items = matched
            .iter()
            .skip(query.offset)
            .take(query.limit.unwrap_or(usize::MAX))
            .map(|a| (*a).clone())
            .collect();
        Page {
            total: matched.len(),
            items,
        }
    }

    /// The assets scene `name` reaches: every asset its file names, and what
    /// those name in turn, through the reference graph ([`Index`]).
    ///
    /// # Errors
    /// There is no scene file by that name.
    pub fn used_in(&self, name: &str) -> Result<BTreeSet<String>, String> {
        let scene = self
            .assets
            .iter()
            .find(|a| {
                a.kind == Kind::Scene
                    && Path::new(&a.path).file_stem().and_then(|s| s.to_str()) == Some(name)
            })
            .ok_or_else(|| format!("no scene named {name}"))?;
        let reached = Index::from_library(self).reach(&scene.path)?;
        Ok(reached.into_iter().filter(|path| self.assets.iter().any(|a| &a.path == path)).collect())
    }

    /// A small picture of texture `path`, at most `edge` pixels on a side.
    ///
    /// # Errors
    /// The path is not a listed texture, or the image cannot be decoded.
    pub fn thumbnail(&self, path: &str, edge: u32) -> Result<Thumbnail, String> {
        let asset = self
            .assets
            .iter()
            .find(|a| a.path == path)
            .ok_or_else(|| format!("no asset {path}"))?;
        let ext = Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if asset.kind != Kind::Texture || !matches!(ext.as_str(), "png" | "jpg" | "jpeg") {
            return Err(format!(
                "{path}: a thumbnail needs a png or jpg texture; this is a {} ({ext})",
                asset.kind.name()
            ));
        }
        let bytes = std::fs::read(self.root.join(path)).map_err(|err| format!("{path}: {err}"))?;
        let image = genos_load::decode_image(&bytes).map_err(|err| format!("{path}: {err}"))?;
        Ok(shrink(&image, edge.max(1)))
    }
}

/// Recognize native mesh documents and terrain grass paint histories.
fn json_kind(path: &Path) -> Option<Kind> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if name.to_ascii_lowercase().ends_with(".history.json") {
        return None;
    }
    let text = key::head_text(path).ok()?;
    // A clone without Git LFS bytes (CI) holds a pointer here. Under the
    // folders whose JSON `.gitattributes` stores in LFS, that JSON is always a
    // mesh document, so the pointer still names its kind.
    if text.starts_with(registry::LFS_POINTER) {
        return lfs_mesh_folder(path).then_some(Kind::Mesh);
    }
    let head: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if head.starts_with(r#"{"strokes":["#) {
        return Some(Kind::Terrain);
    }
    head.contains("\"format\":\"genos-mesh-document\"").then_some(Kind::Mesh)
}

/// Whether `path` is under a folder whose JSON is stored in Git LFS as mesh
/// documents (`assets/meshes/**`, `assets/test/meshes/**`; see `.gitattributes`).
fn lfs_mesh_folder(path: &Path) -> bool {
    let text = path.to_string_lossy().replace('\\', "/");
    text.contains("assets/meshes/") || text.contains("assets/test/meshes/")
}

/// Whether `path` is a saved native `genos-mesh-document`.
fn is_mesh_document(path: &Path) -> bool {
    json_kind(path) == Some(Kind::Mesh)
}

/// Whether the kind is a JSON document that keeps its key in its own `"key"` field.
#[must_use]
pub fn holds_own_key(kind: Kind, path: &Path) -> bool {
    matches!(kind, Kind::Mesh | Kind::Skeleton | Kind::ClipSet | Kind::Animator | Kind::MaterialRecipe | Kind::Weapon | Kind::Manifest) && path.is_file() && !is_binary_mesh(path)
}

/// Whether `path` is a binary mesh document (`.gmesh`). Its key is on its
/// registry line, and its references are not read yet.
#[must_use]
pub fn is_binary_mesh(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("gmesh"))
}

/// Include saved native mesh documents from `genos-debug/` without pulling
/// scratch render PNGs into the asset list.
fn walk_debug_meshes(root: &Path, dir: &Path, depth: usize, out: &mut Vec<Asset>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut names: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    names.sort();
    for path in names {
        if path.is_dir() {
            let skip = depth >= 4
                || path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with('.') || SKIPPED.contains(&n));
            if !skip {
                walk_debug_meshes(root, &path, depth + 1, out);
            }
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            && is_mesh_document(&path)
        {
            let bytes = path.metadata().map_or(0, |m| m.len());
            out.push(Asset {
                path: relative(root, &path),
                kind: Kind::Mesh,
                bytes,
            });
        }
    }
}

fn slash(path: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    for part in path.components() {
        match part {
            std::path::Component::Normal(name) => parts.push(name.to_string_lossy().into_owned()),
            std::path::Component::ParentDir => {
                parts.pop();
            }
            std::path::Component::CurDir
            | std::path::Component::RootDir
            | std::path::Component::Prefix(_) => {}
        }
    }
    parts.join("/")
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<Asset>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut names: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    names.sort();
    if dir.join("project.json").is_file() {
        out.push(folder_asset(root, dir, Kind::Mesh));
        return;
    }
    if dir.join("asset.gsrc").is_file() {
        out.push(folder_asset(root, dir, Kind::Source));
        return;
    }
    for path in names {
        if path.is_dir() {
            let skip = path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with('.') || SKIPPED.contains(&n));
            if !skip {
                walk(root, &path, out);
            }
        } else if let Some(kind) = Kind::of_file(&path) {
            let bytes = path.metadata().map_or(0, |m| m.len());
            out.push(Asset {
                path: relative(root, &path),
                kind,
                bytes,
            });
        }
    }
}

fn relative(root: &Path, path: &Path) -> String {
    slash(path.strip_prefix(root).unwrap_or(path))
}

fn folder_asset(root: &Path, dir: &Path, kind: Kind) -> Asset {
    let bytes = std::fs::read_dir(dir).map_or(0, |entries| {
        entries
            .filter_map(Result::ok)
            .filter_map(|e| e.metadata().ok())
            .filter(std::fs::Metadata::is_file)
            .map(|m| m.len())
            .sum()
    });
    Asset {
        path: relative(root, dir),
        kind,
        bytes,
    }
}

/// A shrunk picture: tightly packed RGB8 rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

/// Average the source pixels under each output pixel (a box filter), over
/// black where the image is clear.
fn shrink(image: &genos_load::Image, edge: u32) -> Thumbnail {
    let (w, h) = (image.width.max(1), image.height.max(1));
    let scale = edge.min(w.max(h));
    let (tw, th) = (
        u32::try_from((u64::from(w) * u64::from(scale)).div_ceil(u64::from(w.max(h))))
            .unwrap_or(1)
            .max(1),
        u32::try_from((u64::from(h) * u64::from(scale)).div_ceil(u64::from(w.max(h))))
            .unwrap_or(1)
            .max(1),
    );
    let mut rgb =
        Vec::with_capacity(usize::try_from(u64::from(tw) * u64::from(th) * 3).unwrap_or(0));
    for ty in 0..th {
        for tx in 0..tw {
            let (x0, x1) = span(tx, tw, w);
            let (y0, y1) = span(ty, th, h);
            let (mut sum, mut n) = ([0_u64; 3], 0_u64);
            for y in y0..y1 {
                for x in x0..x1 {
                    if let Some([r, g, b, a]) = image.pixel(x, y) {
                        for (slot, c) in sum.iter_mut().zip([r, g, b]) {
                            *slot += u64::from(c) * u64::from(a) / 255;
                        }
                        n += 1;
                    }
                }
            }
            for channel in sum {
                rgb.push(u8::try_from(channel.checked_div(n).unwrap_or(0)).unwrap_or(u8::MAX));
            }
        }
    }
    Thumbnail {
        width: tw,
        height: th,
        rgb,
    }
}

/// The source pixels `[from, to)` that output pixel `at` of `count` covers, at least one.
fn span(at: u32, count: u32, source: u32) -> (u32, u32) {
    let from = u32::try_from(u64::from(at) * u64::from(source) / u64::from(count)).unwrap_or(0);
    let to =
        u32::try_from((u64::from(at) + 1) * u64::from(source) / u64::from(count)).unwrap_or(source);
    (from.min(source - 1), to.max(from + 1).min(source))
}

#[cfg(test)]
mod tests;
