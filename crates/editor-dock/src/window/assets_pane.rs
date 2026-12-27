//! The asset catalogue feeds Find and Inspect. The agent can query the same
//! entries as a folder tree, with filters for role, kind and companion files.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use genos_assets::{Asset, Catalogue, Index, Kind, Library};
use genos_json::Value;

use super::assets_tree::{self, Tree, TreeRow};
use super::selection::{AssetKind, Line, Open};
use super::Editor;

const SEARCH_MAX: usize = 60;
const DEFAULT_ROWS: usize = 200;

/// Project assets shared by the workspace and the agent.
pub(crate) struct AssetsPane {
    pub(super) root: PathBuf,
    loaded: bool,
    entries: Vec<Asset>,
    filter: Option<Kind>,
    search: String,
    /// Folders a person opened, for the session. Used with no search.
    open: BTreeSet<String>,
    /// Folders closed by hand during the present search. A new search clears it.
    search_closed: BTreeSet<String>,
    tree: Option<Tree>,
    /// Last selected asset in the folder query.
    cursor: Option<String>,
    selected: Option<String>,
    inspect_cache: Option<(String, Vec<Line>)>,
    /// The logical assets of the scan, built on refresh.
    catalogue: Option<Catalogue>,
    index: Option<Index>,
    /// Show companion files as rows of their own.
    companions: bool,
    /// Only rows whose logical asset has this role.
    role: Option<String>,
}

/// A catalogue hit ranks over most fuzzy path scores.
const CATALOGUE_HIT: i32 = 100;

impl AssetsPane {
    pub(crate) fn new() -> Self {
        Self {
            root: PathBuf::from("."),
            loaded: false,
            entries: Vec::new(),
            filter: None,
            search: String::new(),
            open: BTreeSet::new(),
            search_closed: BTreeSet::new(),
            tree: None,
            cursor: None,
            selected: None,
            inspect_cache: None,
            catalogue: None,
            index: None,
            companions: false,
            role: None,
        }
    }

    /// The scanned assets the panel shows: no companion unless asked, and
    /// only the chosen role.
    fn visible(&self) -> Vec<Asset> {
        let Some(cat) = &self.catalogue else {
            return self.entries.clone();
        };
        self.entries
            .iter()
            .filter(|a| self.companions || !cat.is_member(&a.path))
            .filter(|a| self.role.as_deref().is_none_or(|r| cat.owner_of(&a.path).is_some_and(|l| l.role == r)))
            .cloned()
            .collect()
    }

    fn hits(&self, query: &str) -> BTreeMap<String, i32> {
        let Some(cat) = self.catalogue.as_ref().filter(|_| !query.trim().is_empty()) else {
            return BTreeMap::new();
        };
        cat.search(query, &genos_assets::catalogue::Filter::default())
            .into_iter()
            .filter_map(|h| cat.assets()[h.at].main.clone().map(|m| (m, CATALOGUE_HIT + h.score)))
            .collect()
    }

    fn build_tree(&self) -> Tree {
        assets_tree::build_with(&self.visible(), self.filter, &self.search, self.held(), &self.hits(&self.search))
    }

    pub(super) fn find_assets(&mut self, query: &str) -> impl Iterator<Item = &Asset> {
        self.ensure_loaded();
        let hits = self.hits(query);
        let mut matches: Vec<_> = self.entries.iter()
            .filter(|asset| !self.catalogue.as_ref().is_some_and(|cat| cat.is_member(&asset.path)))
            .filter_map(|asset| {
                let score = assets_tree::fuzzy(query, &asset.path).max(hits.get(&asset.path).copied())?;
                Some((score, asset))
            })
            .collect();
        matches.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        matches.into_iter().map(|(_, asset)| asset)
    }

    /// The roles of the logical assets, in order.
    fn roles(&self) -> Vec<String> {
        let roles: BTreeSet<String> = self.catalogue.as_ref().map_or_else(BTreeSet::new, |c| c.assets().iter().map(|l| l.role.clone()).collect());
        roles.into_iter().collect()
    }

    pub(crate) fn set_root(&mut self, root: impl Into<PathBuf>) {
        self.root = root.into();
        self.open.clear();
        self.refresh();
    }

    pub(crate) fn ensure_loaded(&mut self) {
        if !self.loaded {
            self.refresh();
        }
    }

    pub(crate) fn refresh(&mut self) {
        let first = !self.loaded || self.open.is_empty();
        self.loaded = true;
        let library = Library::scan(&self.root);
        self.entries = library.assets().to_vec();
        let index = Index::from_library(&library);
        self.catalogue = Some(Catalogue::build(&index));
        self.index = Some(index);
        self.tree = None;
        if first {
            // The top folders start open.
            let top = assets_tree::build(&self.visible(), None, "", &BTreeSet::new());
            self.open.extend(top.rows.into_iter().filter(TreeRow::folder).map(|row| row.key));
            self.tree = None;
        }
        if let Some(sel) = self.selected.clone() {
            if let Some(asset) = self.entries.iter().find(|entry| entry.path == sel).cloned() {
                let lines = build_inspector_lines(&self.root, &asset, self.catalogue.as_ref(), self.index.as_ref());
                self.inspect_cache = Some((sel, lines));
            } else {
                self.selected = None;
                self.inspect_cache = None;
            }
        }
    }

    pub(crate) fn clear_selection(&mut self) {
        self.selected = None;
        self.inspect_cache = None;
    }

    pub(crate) fn selected_path(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub(crate) fn asset_count(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn select_path(&mut self, path: &str) -> Result<Asset, String> {
        self.ensure_loaded();
        let asset = self
            .entries
            .iter()
            .find(|entry| entry.path == path)
            .cloned()
            .ok_or_else(|| format!("no asset called {path}"))?;
        let lines = build_inspector_lines(&self.root, &asset, self.catalogue.as_ref(), self.index.as_ref());
        self.selected = Some(asset.path.clone());
        self.inspect_cache = Some((asset.path.clone(), lines));
        self.cursor = Some(asset.path.clone());
        if self.search.is_empty() {
            self.open.extend(assets_tree::parents(&asset.path));
        } else {
            for parent in assets_tree::parents(&asset.path) {
                self.search_closed.remove(&parent);
            }
        }
        self.tree = None;
        Ok(asset)
    }

    pub(crate) fn inspector_lines(&self) -> Vec<Line> {
        self.inspect_cache
            .as_ref()
            .map_or_default(|(_, lines)| lines.clone())
    }

    /// The open folders with no search; the folders closed by hand with one.
    fn held(&self) -> &BTreeSet<String> {
        if self.search.trim().is_empty() {
            &self.open
        } else {
            &self.search_closed
        }
    }

    fn tree(&mut self) -> &Tree {
        self.ensure_loaded();
        if self.tree.is_none() {
            self.tree = Some(self.build_tree());
        }
        self.tree.get_or_insert_with(|| Tree { rows: Vec::new(), matches: 0 })
    }

    /// The panel in a few numbers, for `inspect`.
    pub(crate) fn summary(&self) -> Value {
        let fresh;
        let tree = if let Some(tree) = &self.tree {
            tree
        } else {
            fresh = self.build_tree();
            &fresh
        };
        let count = |n: usize| genos_json::int(i64::try_from(n).unwrap_or(i64::MAX));
        genos_json::object([
            ("kind", self.filter.map_or_else(|| genos_json::string("all"), |kind| genos_json::string(kind.name()))),
            ("search", genos_json::string(self.search.clone())),
            ("matches", count(tree.matches)),
            ("rows", count(tree.rows.len())),
            ("open", count(self.open.len())),
            ("cursor", self.cursor.clone().map_or(Value::Null, genos_json::string)),
            ("role", self.role.clone().map_or_else(|| genos_json::string("all"), genos_json::string)),
            ("companions", genos_json::bool(self.companions)),
        ])
    }

    fn set_search(&mut self, search: &str) {
        let next: String = search.chars().filter(|ch| ch.is_ascii() && !ch.is_ascii_control()).take(SEARCH_MAX).collect();
        if next != self.search {
            self.search = next;
            self.search_closed.clear();
            self.tree = None;
        }
    }

    fn set_companions(&mut self, on: bool) {
        self.companions = on;
        self.tree = None;
    }

    fn set_filter(&mut self, kind: Option<Kind>) {
        self.filter = kind;
        self.tree = None;
    }

    /// Open or close one folder row, in the set the present mode uses.
    fn set_open(&mut self, key: &str, open: bool) {
        if self.search.trim().is_empty() {
            if open {
                self.open.insert(key.to_owned());
            } else {
                self.open.remove(key);
            }
        } else if open {
            self.search_closed.remove(key);
        } else {
            self.search_closed.insert(key.to_owned());
        }
        self.tree = None;
    }

    /// The `editor_asset_tree` tool: set what is given, then describe the tree.
    fn call(&mut self, args: &Value) -> Result<(Value, Option<String>), String> {
        const KNOWN: [&str; 9] = ["kind", "search", "expand", "collapse", "select", "offset", "limit", "role", "companions"];
        if let Value::Object(pairs) = args {
            if let Some((key, _)) = pairs.iter().find(|(key, _)| !KNOWN.contains(&key.as_str())) {
                return Err(format!("editor_asset_tree has no field {key}; it takes {}", KNOWN.join(", ")));
            }
        }
        self.ensure_loaded();
        if let Some(kind) = args.get("kind") {
            let name = kind.as_str().ok_or("kind is text: all or a kind name")?;
            self.set_filter(if name == "all" { None } else { Some(Kind::parse(name)?) });
        }
        if let Some(search) = args.get("search") {
            self.set_search(search.as_str().ok_or("search is text")?);
        }
        if let Some(role) = args.get("role") {
            let role = role.as_str().ok_or("role is text: all or a role")?;
            let roles = self.roles();
            if role != "all" && !roles.iter().any(|r| r == role) {
                return Err(format!("no asset has role {role}; the roles are all, {}", roles.join(", ")));
            }
            self.role = (role != "all").then(|| role.to_owned());
            self.tree = None;
        }
        if let Some(on) = args.get("companions") {
            self.set_companions(on.as_bool().ok_or("companions is true or false")?);
        }
        for (field, open) in [("expand", true), ("collapse", false)] {
            if let Some(list) = args.get(field) {
                let list = list.as_array().ok_or_else(|| format!("{field} is a list of folder keys"))?;
                for key in list {
                    let key = key.as_str().ok_or_else(|| format!("{field} holds folder keys as text"))?;
                    self.set_open(key, open);
                }
            }
        }
        let mut picked = None;
        if let Some(path) = args.get("select") {
            let path = path.as_str().ok_or("select is an asset path")?;
            self.select_path(path)?;
            picked = Some(path.to_owned());
        }
        let number = |key: &str, default: usize| -> Result<usize, String> {
            args.get(key).map_or(Ok(default), |v| v.as_u64().and_then(|n| usize::try_from(n).ok()).ok_or_else(|| format!("{key} is a whole number")))
        };
        let offset = number("offset", 0)?;
        let limit = number("limit", DEFAULT_ROWS)?;
        Ok((self.json(offset, limit), picked))
    }

    /// The panel's state and a page of its rows.
    pub(crate) fn json(&mut self, offset: usize, limit: usize) -> Value {
        let (filter, search) = (self.filter, self.search.clone());
        let (selected, cursor, total) = (self.selected.clone(), self.cursor.clone(), self.entries.len());
        let (role, companions) = (self.role.clone(), self.companions);
        let open: Vec<Value> = self.open.iter().cloned().map(genos_json::string).collect();
        let tree = self.tree();
        let count = |n: usize| genos_json::int(i64::try_from(n).unwrap_or(i64::MAX));
        let rows: Vec<Value> = tree
            .rows
            .iter()
            .skip(offset)
            .take(limit)
            .map(|row| {
                genos_json::object([
                    ("depth", count(row.depth)),
                    ("key", genos_json::string(row.key.clone())),
                    ("label", genos_json::string(row.label.clone())),
                    ("kind", row.kind.map_or_else(|| genos_json::string("folder"), |kind| genos_json::string(kind.name()))),
                    ("count", count(row.count)),
                    ("open", genos_json::bool(row.open)),
                    ("score", genos_json::int(i64::from(row.score))),
                ])
            })
            .collect();
        genos_json::object([
            ("kind", filter.map_or_else(|| genos_json::string("all"), |kind| genos_json::string(kind.name()))),
            ("search", genos_json::string(search)),
            ("total", count(total)),
            ("matches", count(tree.matches)),
            ("rows_total", count(tree.rows.len())),
            ("rows", genos_json::array(rows)),
            ("open", genos_json::array(open)),
            ("selected", selected.map_or(Value::Null, genos_json::string)),
            ("cursor", cursor.map_or(Value::Null, genos_json::string)),
            ("role", role.map_or_else(|| genos_json::string("all"), genos_json::string)),
            ("companions", genos_json::bool(companions)),
        ])
    }
}

impl Editor {
    /// Set the project root scanned by Find and the asset tree.
    pub fn set_assets_root(&mut self, root: impl Into<PathBuf>) {
        self.assets.set_root(root);
        self.reload_groups();
    }

    /// The `editor_asset_tree` tool: set the kind, search, open folders or
    /// selection given, then reply with a page of asset rows.
    ///
    /// # Errors
    ///
    /// An unknown field, a bad kind, or a path that is not an asset.
    pub fn asset_tree_call(&mut self, args: &Value) -> Result<Value, String> {
        if args.get("select").is_some() && (self.tools.active() || self.workspace.drafting()) {
            return Err("finish the request or preview before changing selection".into());
        }
        let (reply, picked) = self.assets.call(args)?;
        if picked.is_some() {
            self.selection = None;
            self.extra.clear();
            self.workspace.scroll = 0;
        }
        Ok(reply)
    }

    pub(super) fn select_asset_path(&mut self, path: &str) -> Result<(), String> {
        if self.tools.active() || self.workspace.drafting() {
            return Err("finish the request or preview before changing selection".into());
        }
        self.assets.select_path(path)?;
        self.selection = None;
        self.extra.clear();
        self.workspace.scroll = 0;
        Ok(())
    }
}

pub(super) fn short_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{}.{} KB", bytes / 1024, (bytes % 1024) * 10 / 1024)
    } else {
        format!(
            "{}.{} MB",
            bytes / (1024 * 1024),
            (bytes % (1024 * 1024)) * 10 / (1024 * 1024)
        )
    }
}

fn build_inspector_lines(root: &Path, asset: &Asset, cat: Option<&Catalogue>, index: Option<&Index>) -> Vec<Line> {
    let mut lines = vec![
        Line::new("Asset", short_name(&asset.path)),
        Line::new("Kind", asset.kind.name()),
        Line::new("Path", &asset.path),
        Line::new("Size", format_bytes(asset.bytes)),
    ];
    if let Some(l) = cat.and_then(|c| c.owner_of(&asset.path)) {
        lines.push(Line::new("Role", &l.role));
        lines.push(Line::new("Description", if l.described { l.description.as_str() } else { "none: genos-assets new or a manifest describes it" }));
        if let Some(family) = &l.family {
            lines.push(Line::new("Family", family));
        }
        if l.main.as_deref() != Some(asset.path.as_str()) {
            if let Some(main) = &l.main {
                lines.push(Line::asset("Belongs to", short_name(main), main));
            }
        }
        lines.push(Line::new("Files", (l.members.len() + 1).to_string()));
    }

    let full = root.join(&asset.path);
    match asset.kind {
        Kind::Mesh | Kind::Model => {
            lines.push(Line::pressing(
                "Mesh",
                "Open in viewer",
                Open {
                    kind: AssetKind::Mesh,
                    asset: asset.path.clone(),
                },
            ));
            if full
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            {
                append_native_mesh_info(&full, &mut lines);
            } else if let Some(ext) = full.extension().and_then(|e| e.to_str()) {
                lines.push(Line::new("Format", ext.to_ascii_uppercase()));
            }
        }
        Kind::Terrain => match genos_terrain::Terrain::open(&full) {
            Ok(source) => {
                let [x, z] = source.origin();
                let [w, h] = source.cells();
                let [low, high] = source.height_m();
                lines.push(Line::new("Origin cell", format!("{x}, {z}")));
                lines.push(Line::new("Grid", format!("{w} x {h} cells")));
                lines.push(Line::new("Height range", format!("{low} to {high} m")));
                lines.push(Line::new("Cell bytes", source.cell_bytes().to_string()));
                lines.push(Line::new("Albedo", if source.has_albedo() { "RGB8 sRGB" } else { "None" }));
            }
            Err(error) => lines.push(Line::new("Terrain error", error)),
        },
        Kind::Texture => {
            if let Some((w, h)) = png_dimensions(&full) {
                lines.push(Line::new("Format", "PNG"));
                lines.push(Line::new("Dimensions", format!("{w} x {h}")));
            } else if let Some(ext) = full.extension().and_then(|e| e.to_str()) {
                lines.push(Line::new("Format", ext.to_ascii_uppercase()));
            }
        }
        Kind::Scene | Kind::Material | Kind::Sound | Kind::Script | Kind::Source | Kind::Skeleton | Kind::ClipSet | Kind::Animator | Kind::MaterialRecipe | Kind::Weapon | Kind::Manifest => {
            if let Some(ext) = full.extension().and_then(|e| e.to_str()) {
                lines.push(Line::new("Format", ext.to_ascii_uppercase()));
            }
        }
    }
    if let Some(index) = index {
        append_references(index, asset, &mut lines);
    }
    lines
}

/// Rows past this many in one reference list are counted, not listed.
const MAX_REFERENCE_ROWS: usize = 24;

/// The asset's key, what it uses and what uses it (ADR 0047). Each row names
/// the field that holds the reference; opening a row selects that asset.
fn append_references(index: &Index, asset: &Asset, lines: &mut Vec<Line>) {
    lines.push(Line::new("Key", index.key(&asset.path).map_or_else(|| "none".to_owned(), ToString::to_string)));
    for (label, used_by) in [("Uses", false), ("Used by", true)] {
        let found = if used_by { index.used_by(&asset.path, 1, false) } else { index.uses(&asset.path, 1, false) }.unwrap_or_default();
        lines.push(Line::new(label, found.len().to_string()));
        for link in found.iter().take(MAX_REFERENCE_ROWS) {
            let (other, state) = if used_by { (Some(link.from.clone()), "") } else { (link.resolved.clone(), link.resolution.code()) };
            let shown = other.clone().unwrap_or_else(|| link.target.path.clone());
            let value = if state == "ok" || state.is_empty() || state == "ref_no_key" { short_name(&shown).to_owned() } else { format!("{} ({state})", short_name(&shown)) };
            match other {
                Some(path) => lines.push(Line::asset(&link.field, value, &path)),
                None => lines.push(Line::nested(&link.field, value)),
            }
        }
        if found.len() > MAX_REFERENCE_ROWS {
            lines.push(Line::nested("more", (found.len() - MAX_REFERENCE_ROWS).to_string()));
        }
    }
}

fn append_native_mesh_info(path: &Path, lines: &mut Vec<Line>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    let Ok(root) = genos_json::parse(&text) else {
        return;
    };
    let Some(format) = root.get("format").and_then(Value::as_str) else {
        return;
    };
    lines.push(Line::new("Format", format));
    let Some(mesh) = root.get("mesh") else {
        return;
    };
    let len_of = |key: &str| {
        mesh.get(key)
            .and_then(Value::as_array)
            .map_or(0, <[Value]>::len)
    };
    lines.push(Line::new("Vertices", len_of("vertices").to_string()));
    lines.push(Line::new("Faces", len_of("faces").to_string()));
    lines.push(Line::new("Parts", len_of("parts").to_string()));
    let bones = len_of("bones");
    if bones > 0 {
        lines.push(Line::new("Bones", bones.to_string()));
    }
    if let Some(slots) = mesh.get("slots").and_then(Value::as_array) {
        if !slots.is_empty() {
            lines.push(Line::new("Slots", slots.len().to_string()));
            for slot in slots {
                if let Some(name) = slot.get("name").and_then(Value::as_str) {
                    let active = slot
                        .get("default")
                        .or_else(|| slot.get("active"))
                        .and_then(Value::as_str)
                        .unwrap_or("-");
                    lines.push(Line::nested(name, active));
                }
            }
        }
    }
    if let Some(clips) = mesh.get("clips").and_then(Value::as_array) {
        if !clips.is_empty() {
            lines.push(Line::new("Clips", clips.len().to_string()));
            for clip in clips {
                if let Some(name) = clip.get("name").and_then(Value::as_str) {
                    let dur = clip.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
                    lines.push(Line::nested(name, format!("{dur:.2} s")));
                }
            }
        }
    }
    let checkpoints = len_of("checkpoints");
    if checkpoints > 0 {
        lines.push(Line::new("Versions", checkpoints.to_string()));
    }
    if let Some(tex) = mesh.get("texture").and_then(Value::as_str) {
        lines.push(Line::new("Texture", short_name(tex)));
    }
}

fn png_dimensions(path: &Path) -> Option<(u32, u32)> {
    let bytes = fs::read(path).ok()?;
    if bytes.len() < 24 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Some((w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selecting_a_native_mesh_asset_populates_inspector_bill_with_open_button() {
        let dir = std::env::temp_dir().join("genos_dock_assets_pane_test");
        let _ = fs::remove_dir_all(&dir);
        let meshes = dir.join("assets/meshes");
        assert!(fs::create_dir_all(&meshes).is_ok());
        assert!(fs::write(
            meshes.join("rifle.json"),
            r#"{"format":"genos-mesh-document","version":1,"mesh":{"vertices":[[1,0,0,0],[2,1,0,0],[3,0,1,0]],"faces":[[1,[1,2,3]]],"parts":[{"name":"body"}],"bones":[{"name":"root"}],"slots":[{"name":"weapon","active":"m4"}],"clips":[{"name":"fire","duration":0.28}],"checkpoints":[{"name":"v1"}],"texture":"assets/meshes/rifle.png"}}"#,
        )
        .is_ok());

        let mut editor = Editor::new();
        editor.set_assets_root(&dir);
        assert!(editor.select_asset_path("assets/meshes/rifle.json").is_ok());
        let bill = editor.bill();
        assert!(bill.iter().any(|l| l.label == "Asset" && l.value == "rifle.json"));
        assert!(bill.iter().any(|l| l.label == "Vertices" && l.value == "3"));
        assert!(bill.iter().any(|l| l.label == "Bones" && l.value == "1"));
        assert!(bill.iter().any(|l| l.label == "Slots" && l.value == "1"));
        assert!(bill.iter().any(|l| l.label == "Clips" && l.value == "1"));
        assert!(bill.iter().any(|l| l.button && l.value == "Open in viewer"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rows_are_logical_assets_with_companions_folded_a_role_filter_and_the_catalogue_search() {
        let dir = std::env::temp_dir().join(format!("genos_dock_assets_logical_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let meshes = dir.join("assets/meshes");
        assert!(fs::create_dir_all(&meshes).is_ok());
        let doc = r#"{"format":"genos-mesh-document","version":1,"mesh":{"slots":[]}}"#;
        let manifest = |fields: &str| format!(r#"{{"format":"genos-asset-manifest","version":1,{fields}}}"#);
        for (file, text) in [
            ("carbine.json", doc.to_owned()),
            ("carbine_albedo.png", "png".to_owned()),
            ("carbine.manifest", manifest(r#""name":"carbine","role":"weapon","description":"A test carbine.","tags":["boomstick"],"files":["assets/meshes/carbine.json","assets/meshes/carbine_albedo.png"]"#)),
            ("optic.json", doc.to_owned()),
            ("optic.manifest", manifest(r#""name":"optic","role":"attachment","category":"optic","description":"A sight.","files":["assets/meshes/optic.json"],"provides":[{"mount":"picatinny"}]"#)),
        ] {
            assert!(fs::write(meshes.join(file), text).is_ok());
        }
        let mut editor = Editor::new();
        editor.set_assets_root(&dir);
        let keys = |reply: &Value| -> Vec<String> { reply.get("rows").and_then(Value::as_array).map_or(&[][..], |r| r).iter().filter_map(|r| r.get("key").and_then(Value::as_str)).map(str::to_owned).collect() };
        let call = |editor: &mut Editor, args: &str| editor.asset_tree_call(&genos_json::parse(args).unwrap_or(Value::Null));
        let folded = call(&mut editor, r#"{"search":"carbine"}"#).unwrap_or(Value::Null);
        assert!(keys(&folded).contains(&"assets/meshes/carbine.json".to_owned()), "{folded:?}");
        assert!(!keys(&folded).iter().any(|k| k.ends_with("carbine_albedo.png") || k.ends_with(".manifest")), "{folded:?}");
        let shown = call(&mut editor, r#"{"companions":true}"#).unwrap_or(Value::Null);
        assert!(keys(&shown).contains(&"assets/meshes/carbine_albedo.png".to_owned()), "{shown:?}");
        assert_eq!(shown.get("companions").and_then(Value::as_bool), Some(true));
        // A tag is not in any path: only the catalogue search finds it.
        let tagged = call(&mut editor, r#"{"companions":false,"search":"boomstick"}"#).unwrap_or(Value::Null);
        assert_eq!(keys(&tagged).last().map(String::as_str), Some("assets/meshes/carbine.json"), "{tagged:?}");
        let scope = call(&mut editor, r#"{"search":"scope"}"#).unwrap_or(Value::Null);
        assert_eq!(keys(&scope).last().map(String::as_str), Some("assets/meshes/optic.json"), "{scope:?}");
        let attachments = call(&mut editor, r#"{"search":"","role":"attachment"}"#).unwrap_or(Value::Null);
        assert_eq!((attachments.get("role").and_then(Value::as_str), attachments.get("matches").and_then(Value::as_u64)), (Some("attachment"), Some(1)));
        assert!(call(&mut editor, r#"{"role":"wizard"}"#).is_err_and(|e| e.contains("no asset has role wizard")));
        assert!(editor.select_asset_path("assets/meshes/carbine_albedo.png").is_ok());
        let bill = editor.bill();
        assert!(bill.iter().any(|l| l.label == "Role" && l.value == "weapon"), "{bill:?}");
        assert!(bill.iter().any(|l| l.label.trim() == "Belongs to" && l.value == "carbine.json"));
        let _ = fs::remove_dir_all(&dir);
    }
}
