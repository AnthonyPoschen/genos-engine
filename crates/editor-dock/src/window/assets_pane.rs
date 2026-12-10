//! The docked Assets panel: scans project assets, filters by kind, and
//! feeds rich inspector rows into the Selection/Inspector panel on pick.

use std::fs;
use std::path::{Path, PathBuf};

use genos_assets::{Asset, Kind, Library};
use genos_json::Value;
use genos_ui::{Paint, Rect};

use crate::widgets::{fill, text, text_width, BUTTON, DIM, ROW_H, SELECT, TEXT};

use super::selection::{AssetKind, Line, Open};
use super::{inside, Editor};

/// Two presses on one asset row this close, in milliseconds, open a mesh.
const DOUBLE_CLICK_MS: u64 = 400;
/// Height of the filter bar at the top of the Assets leaf.
const BAR_H: f32 = 24.0;
/// Gap below the filter bar before the first asset row.
const LIST_TOP: f32 = 4.0;

const FILTERS: [(&str, Option<Kind>); 4] = [
    ("All", None),
    ("Mesh", Some(Kind::Mesh)),
    ("Tex", Some(Kind::Texture)),
    ("Scn", Some(Kind::Scene)),
];

/// Docked asset list state owned by [`Editor`].
pub(crate) struct AssetsPane {
    root: PathBuf,
    loaded: bool,
    entries: Vec<Asset>,
    filter: Option<Kind>,
    selected: Option<String>,
    scroll: usize,
    last_click: Option<(u64, usize)>,
    inspect_cache: Option<(String, Vec<Line>)>,
}

impl AssetsPane {
    pub(crate) fn new() -> Self {
        Self {
            root: PathBuf::from("."),
            loaded: false,
            entries: Vec::new(),
            filter: None,
            selected: None,
            scroll: 0,
            last_click: None,
            inspect_cache: None,
        }
    }

    pub(crate) fn set_root(&mut self, root: impl Into<PathBuf>) {
        self.root = root.into();
        self.refresh();
    }

    pub(crate) fn ensure_loaded(&mut self) {
        if !self.loaded {
            self.refresh();
        }
    }

    pub(crate) fn refresh(&mut self) {
        self.loaded = true;
        let mut list = Library::scan(&self.root).assets().to_vec();
        list.sort_by(|a, b| kind_rank(a.kind).cmp(&kind_rank(b.kind)).then_with(|| a.path.cmp(&b.path)));
        self.entries = list;
        if let Some(sel) = self.selected.clone() {
            if let Some(asset) = self.entries.iter().find(|entry| entry.path == sel).cloned() {
                let lines = build_inspector_lines(&self.root, &asset);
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
        let lines = build_inspector_lines(&self.root, &asset);
        self.selected = Some(asset.path.clone());
        self.inspect_cache = Some((asset.path.clone(), lines));
        Ok(asset)
    }

    pub(crate) fn inspector_lines(&self) -> Vec<Line> {
        self.inspect_cache
            .as_ref()
            .map_or_default(|(_, lines)| lines.clone())
    }

    fn visible(&self) -> Vec<&Asset> {
        self.entries
            .iter()
            .filter(|entry| self.filter.is_none_or(|kind| entry.kind == kind))
            .collect()
    }

    fn row_capacity(content: Rect) -> usize {
        let mut count = 0usize;
        let mut y = content.y + BAR_H + LIST_TOP;
        while y + ROW_H <= content.y + content.h - 2.0 {
            count += 1;
            y += ROW_H;
        }
        count
    }

    pub(crate) fn scroll(&mut self, content: Rect, wheel: f32) {
        self.ensure_loaded();
        let total = self.visible().len();
        let cap = Self::row_capacity(content).max(1);
        let most = total.saturating_sub(cap);
        self.scroll = if wheel > 0.0 {
            self.scroll.saturating_sub(2)
        } else {
            (self.scroll + 2).min(most)
        };
    }

    pub(crate) fn paint(&mut self, rects: &mut Vec<Paint>, content: Rect) {
        self.ensure_loaded();
        for (label, kind, rect) in filter_rects(content) {
            let active = self.filter == kind;
            fill(rects, rect, if active { SELECT } else { BUTTON });
            text(rects, label, rect.x + 5.0, rect.y + 2.0, TEXT, rect.w - 6.0);
        }
        let ref_rect = refresh_rect(content);
        if ref_rect.w >= 28.0 {
            fill(rects, ref_rect, BUTTON);
            text(rects, "Ref", ref_rect.x + 4.0, ref_rect.y + 2.0, TEXT, ref_rect.w - 4.0);
        }

        let cap = Self::row_capacity(content);
        let visible_len = self.visible().len();
        let most = visible_len.saturating_sub(cap.max(1));
        self.scroll = self.scroll.min(most);
        let visible = self.visible();

        if visible.is_empty() {
            text(
                rects,
                "No assets",
                content.x + 8.0,
                content.y + BAR_H + LIST_TOP + 4.0,
                DIM,
                content.w - 16.0,
            );
            return;
        }

        let mut y = content.y + BAR_H + LIST_TOP;
        for asset in visible.iter().skip(self.scroll) {
            if y + ROW_H > content.y + content.h - 2.0 {
                break;
            }
            let row = Rect {
                x: content.x + 4.0,
                y,
                w: (content.w - 8.0).max(0.0),
                h: ROW_H - 2.0,
            };
            let is_selected = self.selected.as_deref() == Some(asset.path.as_str());
            if is_selected {
                fill(rects, row, SELECT);
            }
            let tag = kind_tag(asset.kind);
            let name = short_name(&asset.path);
            let label = format!("{tag} {name}");
            text(rects, &label, row.x + 4.0, row.y + 1.0, TEXT, row.w - 8.0);
            y += ROW_H;
        }
    }

    /// Handle a left press inside the Assets leaf. Returns `Some(path)` when a
    /// mesh should open directly in the Mesh Viewer (double click).
    pub(crate) fn press(
        &mut self,
        content: Rect,
        x: f32,
        y: f32,
        now_ms: u64,
    ) -> PressOutcome {
        self.ensure_loaded();
        for (_, kind, rect) in filter_rects(content) {
            if inside(rect, x, y) {
                self.filter = kind;
                self.scroll = 0;
                self.last_click = None;
                return PressOutcome::Handled;
            }
        }
        let ref_rect = refresh_rect(content);
        if ref_rect.w >= 28.0 && inside(ref_rect, x, y) {
            self.refresh();
            return PressOutcome::Handled;
        }
        let hit = {
            let visible = self.visible();
            let mut found = None;
            let mut top = content.y + BAR_H + LIST_TOP;
            for (offset, asset) in visible.iter().skip(self.scroll).enumerate() {
                if top + ROW_H > content.y + content.h - 2.0 {
                    break;
                }
                if y >= top && y < top + ROW_H {
                    found = Some((self.scroll + offset, (*asset).clone()));
                    break;
                }
                top += ROW_H;
            }
            found
        };
        if let Some((index, asset)) = hit {
            let path = asset.path.clone();
            let kind = asset.kind;
            let double = matches!(
                self.last_click,
                Some((prev_ms, prev_idx))
                    if prev_idx == index && now_ms.saturating_sub(prev_ms) <= DOUBLE_CLICK_MS
            );
            self.last_click = Some((now_ms, index));
            let lines = build_inspector_lines(&self.root, &asset);
            self.selected = Some(path.clone());
            self.inspect_cache = Some((path.clone(), lines));
            if double && matches!(kind, Kind::Mesh | Kind::Model) {
                return PressOutcome::OpenMesh(path);
            }
            return PressOutcome::Selected;
        }
        PressOutcome::Handled
    }
}

pub(crate) enum PressOutcome {
    Handled,
    Selected,
    OpenMesh(String),
}

impl Editor {
    /// Set the project root scanned by the docked Assets panel.
    pub fn set_assets_root(&mut self, root: impl Into<PathBuf>) {
        self.assets.set_root(root);
    }

    pub(super) fn press_assets(&mut self, content: Rect, x: f32, y: f32) -> Result<(), String> {
        match self.assets.press(content, x, y, self.live.now_ms) {
            PressOutcome::Handled => Ok(()),
            PressOutcome::Selected => {
                self.selection = None;
                self.extra.clear();
                self.live.reset_panel();
                Ok(())
            }
            PressOutcome::OpenMesh(path) => {
                self.selection = None;
                self.extra.clear();
                self.live.reset_panel();
                self.open_file(&path)
            }
        }
    }

    pub(super) fn select_asset_path(&mut self, path: &str) -> Result<(), String> {
        self.assets.select_path(path)?;
        self.selection = None;
        self.extra.clear();
        self.live.reset_panel();
        Ok(())
    }
}

fn filter_rects(content: Rect) -> Vec<(&'static str, Option<Kind>, Rect)> {
    let mut x = content.x + 4.0;
    let y = content.y + 3.0;
    let max_x = refresh_rect(content).x - 4.0;
    let mut out = Vec::new();
    for (label, kind) in FILTERS {
        let w = text_width(label) + 7.0;
        if x + w > max_x {
            break;
        }
        out.push((label, kind, Rect { x, y, w, h: BAR_H - 6.0 }));
        x += w + 2.0;
    }
    out
}

fn refresh_rect(content: Rect) -> Rect {
    let w = text_width("Ref") + 8.0;
    Rect {
        x: (content.x + content.w - w - 4.0).max(content.x + 4.0),
        y: content.y + 3.0,
        w,
        h: BAR_H - 6.0,
    }
}

const fn kind_rank(kind: Kind) -> u8 {
    match kind {
        Kind::Mesh => 0,
        Kind::Model => 1,
        Kind::Texture => 2,
        Kind::Scene => 3,
        Kind::Material => 4,
        Kind::Sound => 5,
        Kind::Script => 6,
        Kind::Source => 7,
        Kind::Skeleton => 8,
        Kind::ClipSet => 9,
        Kind::Animator => 10,
        Kind::MaterialRecipe => 11,
        Kind::Weapon => 12,
    }
}

const fn kind_tag(kind: Kind) -> &'static str {
    match kind {
        Kind::Mesh => "[M]",
        Kind::Model => "[G]",
        Kind::Texture => "[T]",
        Kind::Scene => "[S]",
        Kind::Material => "[X]",
        Kind::Sound => "[A]",
        Kind::Script => "[R]",
        Kind::Source => "[F]",
        Kind::Skeleton => "[K]",
        Kind::ClipSet => "[C]",
        Kind::Animator => "[N]",
        Kind::MaterialRecipe => "[P]",
        Kind::Weapon => "[W]",
    }
}

fn short_name(path: &str) -> &str {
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

fn build_inspector_lines(root: &Path, asset: &Asset) -> Vec<Line> {
    let mut lines = vec![
        Line::new("Asset", short_name(&asset.path)),
        Line::new("Kind", asset.kind.name()),
        Line::new("Path", &asset.path),
        Line::new("Size", format_bytes(asset.bytes)),
    ];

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
        Kind::Texture => {
            if let Some((w, h)) = png_dimensions(&full) {
                lines.push(Line::new("Format", "PNG"));
                lines.push(Line::new("Dimensions", format!("{w} x {h}")));
            } else if let Some(ext) = full.extension().and_then(|e| e.to_str()) {
                lines.push(Line::new("Format", ext.to_ascii_uppercase()));
            }
        }
        Kind::Scene | Kind::Material | Kind::Sound | Kind::Script | Kind::Source | Kind::Skeleton | Kind::ClipSet | Kind::Animator | Kind::MaterialRecipe | Kind::Weapon => {
            if let Some(ext) = full.extension().and_then(|e| e.to_str()) {
                lines.push(Line::new("Format", ext.to_ascii_uppercase()));
            }
        }
    }
    append_references(root, asset, &mut lines);
    lines
}

/// Rows past this many in one reference list are counted, not listed.
const MAX_REFERENCE_ROWS: usize = 24;

/// The asset's key, what it uses and what uses it (ADR 0047). Each row names
/// the field that holds the reference; opening a row selects that asset.
fn append_references(root: &Path, asset: &Asset, lines: &mut Vec<Line>) {
    let index = genos_assets::Index::build(root);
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
}
