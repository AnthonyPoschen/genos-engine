//! The docked Assets panel: scans project assets, shows them as a folder tree
//! with a kind filter and a fuzzy search, and feeds rich inspector rows into
//! the Selection/Inspector panel on pick.
//!
//! The rows are logical assets (`docs/systems/asset-organization.md`): a
//! companion file (a map, a material legend, a `.weapon` rig, a manifest)
//! folds under its main file and is hidden until `+F` shows it. A role filter
//! steps through the roles, the search adds the catalogue's hits (description,
//! tags, synonyms), and the foot shows the row's role and description.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use genos_assets::{Asset, Catalogue, Index, Kind, Library};
use genos_json::Value;
use genos_ui::dock;
use genos_ui::{Paint, Rect};

use crate::widgets::{fill, px, text, text_width, ADVANCE, BUTTON, DIM, FIELD, HOT, ROW_H, SELECT, TEXT};

use super::assets_tree::{self, Tree, TreeRow};
use super::selection::{AssetKind, Line, Open};
use super::{inside, view_rect, Editor, EditorKey};

/// Two presses on one asset row this close, in milliseconds, open a mesh.
const DOUBLE_CLICK_MS: u64 = 400;
/// Height of the filter bar at the top of the Assets leaf.
const BAR_H: f32 = 24.0;
/// Height of the search box under the filter bar.
const SEARCH_H: f32 = 22.0;
/// Gap below the search box before the first tree row.
const LIST_TOP: f32 = 4.0;
/// Height of the two path lines at the bottom of the leaf.
const FOOT_H: f32 = 44.0;
/// Pixels each folder level indents its rows.
const INDENT: f32 = 14.0;
/// The longest search.
const SEARCH_MAX: usize = 60;
/// Rows an `editor_asset_tree` reply lists when `limit` is not given.
const DEFAULT_ROWS: usize = 200;
/// The Assets leaf is never narrower than this while the window is at least
/// twice as wide: a file name three folders deep fits.
pub(crate) const ASSETS_MIN_W: f32 = 384.0;
/// The split in `dock::editor_tree` whose first side is the Assets leaf.
const ASSETS_SPLIT: u32 = 2;

const FILTERS: [(&str, Option<Kind>); 4] = [
    ("All", None),
    ("Mesh", Some(Kind::Mesh)),
    ("Tex", Some(Kind::Texture)),
    ("Scn", Some(Kind::Scene)),
];

/// Where the panel's keys go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    None,
    Search,
    Tree,
}

impl Focus {
    const fn name(self) -> &'static str {
        match self {
            Focus::None => "none",
            Focus::Search => "search",
            Focus::Tree => "tree",
        }
    }
}

/// Docked asset tree state owned by [`Editor`].
pub(crate) struct AssetsPane {
    root: PathBuf,
    loaded: bool,
    entries: Vec<Asset>,
    filter: Option<Kind>,
    search: String,
    /// Folders a person opened, for the session. Used with no search.
    open: BTreeSet<String>,
    /// Folders closed by hand during the present search. A new search clears it.
    search_closed: BTreeSet<String>,
    tree: Option<Tree>,
    focus: Focus,
    /// The keyboard row: an asset path or a folder key.
    cursor: Option<String>,
    hovered: Option<String>,
    selected: Option<String>,
    scroll: usize,
    last_click: Option<(u64, String)>,
    last_content: Option<Rect>,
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

/// What a press or a key asks the editor to do.
pub(crate) enum PressOutcome {
    Handled,
    Selected,
    OpenMesh(String),
}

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
            focus: Focus::None,
            cursor: None,
            hovered: None,
            selected: None,
            scroll: 0,
            last_click: None,
            last_content: None,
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

    /// The next role filter: all, then each role in order.
    fn step_role(&mut self) {
        let roles = self.roles();
        let at = self.role.as_ref().and_then(|r| roles.iter().position(|x| x == r));
        self.role = match at {
            None => roles.first().cloned(),
            Some(i) => roles.get(i + 1).cloned(),
        };
        self.scroll = 0;
        self.tree = None;
    }

    /// The role and description of the logical asset a path belongs to.
    fn about(&self, path: &str) -> Option<String> {
        let l = self.catalogue.as_ref()?.owner_of(path)?;
        let description = if l.described { l.description.as_str() } else { "no description" };
        Some(format!("{}: {description}", l.role))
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

    /// The panel takes the keys: the search box or the tree has focus.
    pub(crate) fn focused(&self) -> bool {
        self.focus != Focus::None
    }

    /// A press outside the panel leaves the keys to the editor.
    pub(crate) fn blur(&mut self) {
        self.focus = Focus::None;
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
            ("focus", genos_json::string(self.focus.name())),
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
            self.scroll = 0;
            self.tree = None;
        }
    }

    fn set_companions(&mut self, on: bool) {
        self.companions = on;
        self.scroll = 0;
        self.tree = None;
    }

    fn set_filter(&mut self, kind: Option<Kind>) {
        self.filter = kind;
        self.scroll = 0;
        self.last_click = None;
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

    fn list_top(content: Rect) -> f32 {
        content.y + BAR_H + SEARCH_H + LIST_TOP
    }

    fn list_bottom(content: Rect) -> f32 {
        content.y + content.h - FOOT_H
    }

    fn row_capacity(content: Rect) -> usize {
        let mut count = 0usize;
        let mut y = Self::list_top(content);
        while y + ROW_H <= Self::list_bottom(content) {
            count += 1;
            y += ROW_H;
        }
        count
    }

    pub(crate) fn scroll(&mut self, content: Rect, wheel: f32) {
        let total = self.tree().rows.len();
        let most = total.saturating_sub(Self::row_capacity(content).max(1));
        self.scroll = if wheel > 0.0 {
            self.scroll.saturating_sub(2)
        } else {
            (self.scroll + 2).min(most)
        };
    }

    /// The row under the pointer, for the path line.
    pub(crate) fn hover(&mut self, content: Rect, x: f32, y: f32) {
        self.hovered = if inside(content, x, y) { self.row_at(content, y).map(|(_, row)| row.key) } else { None };
    }

    fn row_at(&mut self, content: Rect, y: f32) -> Option<(usize, TreeRow)> {
        let top = Self::list_top(content);
        if y < top || y >= Self::list_bottom(content) {
            return None;
        }
        let mut offset = 0usize;
        let mut line = top;
        while line + ROW_H <= y {
            line += ROW_H;
            offset += 1;
        }
        let index = self.scroll + offset;
        if line + ROW_H > Self::list_bottom(content) {
            return None;
        }
        self.tree().rows.get(index).cloned().map(|row| (index, row))
    }

    pub(crate) fn paint(&mut self, rects: &mut Vec<Paint>, content: Rect) {
        self.ensure_loaded();
        self.last_content = Some(content);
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
        let (role_rect, files_rect) = toggle_rects(content);
        fill(rects, files_rect, if self.companions { SELECT } else { BUTTON });
        text(rects, "+F", files_rect.x + 4.0, files_rect.y + 2.0, TEXT, files_rect.w - 4.0);
        fill(rects, role_rect, if self.role.is_some() { SELECT } else { BUTTON });
        let label = self.role.as_deref().unwrap_or("Role");
        text(rects, &assets_tree::ellipsize(label, chars_in(role_rect.w - 6.0)), role_rect.x + 4.0, role_rect.y + 2.0, TEXT, role_rect.w - 4.0);
        self.paint_search(rects, content);

        let cap = Self::row_capacity(content);
        let total = self.tree().rows.len();
        self.scroll = self.scroll.min(total.saturating_sub(cap.max(1)));
        if total == 0 {
            let empty = if self.search.is_empty() { "No assets" } else { "No match" };
            text(rects, empty, content.x + 8.0, Self::list_top(content) + 4.0, DIM, content.w - 16.0);
        }
        let scroll = self.scroll;
        let (selected, cursor, focus) = (self.selected.clone(), self.cursor.clone(), self.focus);
        let tree = self.tree.as_ref().map_or(&[][..], |tree| tree.rows.as_slice());
        let mut y = Self::list_top(content);
        for row in tree.iter().skip(scroll).take(cap) {
            let band = Rect { x: content.x + 4.0, y, w: (content.w - 8.0).max(0.0), h: ROW_H - 2.0 };
            if selected.as_deref() == Some(row.key.as_str()) {
                fill(rects, band, SELECT);
            } else if focus == Focus::Tree && cursor.as_deref() == Some(row.key.as_str()) {
                fill(rects, band, HOT);
            }
            paint_row(rects, band, row);
            y += ROW_H;
        }
        self.paint_foot(rects, content);
    }

    fn paint_search(&mut self, rects: &mut Vec<Paint>, content: Rect) {
        let rect = search_rect(content);
        fill(rects, rect, FIELD);
        if self.focus == Focus::Search {
            fill(rects, Rect { h: 2.0, y: rect.y + rect.h - 2.0, ..rect }, SELECT);
        }
        let matches = self.tree().matches;
        let count = if self.search.is_empty() && self.filter.is_none() {
            self.entries.len().to_string()
        } else {
            format!("{matches}/{}", self.entries.len())
        };
        let count_w = text_width(&count);
        text(rects, &count, rect.x + rect.w - count_w - 4.0, rect.y + 3.0, DIM, count_w + 1.0);
        let room = (rect.w - count_w - 16.0).max(0.0);
        let chars = chars_in(room);
        if self.search.is_empty() {
            text(rects, "Search", rect.x + 4.0, rect.y + 3.0, DIM, room);
        } else {
            // A long search shows its end, where the caret is.
            let skip = self.search.chars().count().saturating_sub(chars.saturating_sub(1));
            let tail: String = self.search.chars().skip(skip).collect();
            text(rects, &tail, rect.x + 4.0, rect.y + 3.0, TEXT, room);
        }
        if self.focus == Focus::Search {
            let typed = self.search.chars().count().min(chars.saturating_sub(1));
            fill(rects, Rect { x: rect.x + 4.0 + px(typed) * ADVANCE, y: rect.y + 3.0, w: 2.0, h: 16.0 }, TEXT);
        }
    }

    /// The full path of the hovered row, or else of the selection, on two
    /// lines broken after a folder.
    fn paint_foot(&self, rects: &mut Vec<Paint>, content: Rect) {
        let Some(path) = self.hovered.as_deref().or(self.selected.as_deref()) else {
            return;
        };
        let y = Self::list_bottom(content);
        fill(rects, Rect { x: content.x, y, w: content.w, h: 1.0 }, BUTTON);
        let room = (content.w - 12.0).max(0.0);
        let (first, second) = match self.about(path) {
            Some(about) => (assets_tree::ellipsize(path, chars_in(room)), assets_tree::ellipsize(&about, chars_in(room))),
            None => assets_tree::two_lines(path, chars_in(room)),
        };
        text(rects, &first, content.x + 6.0, y + 3.0, DIM, room);
        text(rects, &second, content.x + 6.0, y + 3.0 + ROW_H, DIM, room);
    }

    /// Handle a left press inside the Assets leaf.
    pub(crate) fn press(&mut self, content: Rect, x: f32, y: f32, now_ms: u64) -> PressOutcome {
        self.ensure_loaded();
        for (_, kind, rect) in filter_rects(content) {
            if inside(rect, x, y) {
                self.set_filter(kind);
                return PressOutcome::Handled;
            }
        }
        let ref_rect = refresh_rect(content);
        if ref_rect.w >= 28.0 && inside(ref_rect, x, y) {
            self.refresh();
            return PressOutcome::Handled;
        }
        let (role_rect, files_rect) = toggle_rects(content);
        if inside(files_rect, x, y) {
            self.set_companions(!self.companions);
            return PressOutcome::Handled;
        }
        if inside(role_rect, x, y) {
            self.step_role();
            return PressOutcome::Handled;
        }
        if inside(search_rect(content), x, y) {
            self.focus = Focus::Search;
            return PressOutcome::Handled;
        }
        let Some((_, row)) = self.row_at(content, y) else {
            self.focus = Focus::Tree;
            return PressOutcome::Handled;
        };
        self.focus = Focus::Tree;
        self.cursor = Some(row.key.clone());
        if row.folder() {
            self.set_open(&row.key, !row.open);
            self.last_click = None;
            return PressOutcome::Handled;
        }
        let double = matches!(
            &self.last_click,
            Some((prev_ms, prev)) if *prev == row.key && now_ms.saturating_sub(*prev_ms) <= DOUBLE_CLICK_MS
        );
        self.last_click = Some((now_ms, row.key.clone()));
        self.pick(&row.key, double)
    }

    /// Select an asset row; `open` asks for the mesh viewer as a double click does.
    fn pick(&mut self, path: &str, open: bool) -> PressOutcome {
        let Some(asset) = self.entries.iter().find(|entry| entry.path == path).cloned() else {
            return PressOutcome::Handled;
        };
        if self.selected.as_deref() != Some(path) {
            let lines = build_inspector_lines(&self.root, &asset, self.catalogue.as_ref(), self.index.as_ref());
            self.selected = Some(asset.path.clone());
            self.inspect_cache = Some((asset.path.clone(), lines));
        }
        if open && matches!(asset.kind, Kind::Mesh | Kind::Model) {
            return PressOutcome::OpenMesh(asset.path);
        }
        PressOutcome::Selected
    }

    /// The keys while the panel has focus. Letters type into the search;
    /// arrows walk the tree; Enter opens; Escape clears the search, then lets go.
    pub(crate) fn keys(&mut self, keys: &[EditorKey]) -> PressOutcome {
        let mut outcome = PressOutcome::Handled;
        for key in keys {
            let step = match key {
                EditorKey::Char(ch) => {
                    let mut next = self.search.clone();
                    next.push(*ch);
                    self.set_search(&next);
                    self.focus = Focus::Search;
                    PressOutcome::Handled
                }
                EditorKey::Backspace => {
                    let mut next = self.search.clone();
                    next.pop();
                    self.set_search(&next);
                    self.focus = Focus::Search;
                    PressOutcome::Handled
                }
                EditorKey::Clear => {
                    if self.search.is_empty() {
                        self.focus = Focus::None;
                    } else {
                        self.set_search("");
                    }
                    PressOutcome::Handled
                }
                EditorKey::Up => self.walk(-1),
                EditorKey::Down => self.walk(1),
                EditorKey::Right => self.side(true),
                EditorKey::Left => self.side(false),
                EditorKey::Enter => self.enter(),
                EditorKey::Undo
                | EditorKey::UndoAgent
                | EditorKey::Redo
                | EditorKey::Delete
                | EditorKey::Duplicate
                | EditorKey::Frame
                | EditorKey::Find
                | EditorKey::SelectParent
                | EditorKey::Move
                | EditorKey::Rotate
                | EditorKey::Scale => PressOutcome::Handled,
            };
            if !matches!(step, PressOutcome::Handled) {
                outcome = step;
            }
        }
        outcome
    }

    fn cursor_index(&mut self) -> Option<usize> {
        let cursor = self.cursor.clone()?;
        self.tree().rows.iter().position(|row| row.key == cursor)
    }

    fn walk(&mut self, by: isize) -> PressOutcome {
        let total = self.tree().rows.len();
        if total == 0 {
            return PressOutcome::Handled;
        }
        let from_search = self.focus == Focus::Search;
        self.focus = Focus::Tree;
        let at = match (self.cursor_index(), from_search) {
            (Some(at), false) => at.saturating_add_signed(by).min(total - 1),
            _ => 0,
        };
        self.move_to(at)
    }

    fn move_to(&mut self, at: usize) -> PressOutcome {
        let Some(row) = self.tree().rows.get(at).cloned() else {
            return PressOutcome::Handled;
        };
        self.cursor = Some(row.key.clone());
        if let Some(content) = self.last_content {
            let cap = Self::row_capacity(content).max(1);
            if at < self.scroll {
                self.scroll = at;
            } else if at >= self.scroll + cap {
                self.scroll = at + 1 - cap;
            }
        }
        if row.folder() {
            PressOutcome::Handled
        } else {
            self.pick(&row.key, false)
        }
    }

    /// Right opens a folder, then steps into it; Left closes it, then steps out.
    fn side(&mut self, right: bool) -> PressOutcome {
        self.focus = Focus::Tree;
        let Some(at) = self.cursor_index() else {
            return self.walk(0);
        };
        let rows = &self.tree().rows;
        let row = rows[at].clone();
        let parent = rows[..at].iter().rposition(|other| other.depth + 1 == row.depth && other.folder());
        match (right, row.folder(), row.open) {
            (true, true, false) => {
                self.set_open(&row.key, true);
                PressOutcome::Handled
            }
            (true, true, true) => self.move_to(at + 1),
            (false, true, true) => {
                self.set_open(&row.key, false);
                PressOutcome::Handled
            }
            (false, _, _) => parent.map_or(PressOutcome::Handled, |up| self.move_to(up)),
            (true, false, _) => PressOutcome::Handled,
        }
    }

    fn enter(&mut self) -> PressOutcome {
        if self.focus == Focus::Search {
            return self.walk(0);
        }
        let Some(at) = self.cursor_index() else {
            return self.walk(0);
        };
        let row = self.tree().rows[at].clone();
        if row.folder() {
            self.set_open(&row.key, !row.open);
            PressOutcome::Handled
        } else {
            self.pick(&row.key, true)
        }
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
            self.scroll = 0;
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
        let (filter, search, focus) = (self.filter, self.search.clone(), self.focus);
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
            ("focus", genos_json::string(focus.name())),
            ("total", count(total)),
            ("matches", count(tree.matches)),
            ("rows_total", count(tree.rows.len())),
            ("rows", genos_json::array(rows)),
            ("open", genos_json::array(open)),
            ("selected", selected.map_or(Value::Null, genos_json::string)),
            ("cursor", cursor.map_or(Value::Null, genos_json::string)),
            ("min_width", genos_json::float(f64::from(ASSETS_MIN_W))),
            ("role", role.map_or_else(|| genos_json::string("all"), genos_json::string)),
            ("companions", genos_json::bool(companions)),
        ])
    }
}

/// How many text cells fit in `width` pixels.
fn chars_in(width: f32) -> usize {
    let mut count = 0usize;
    while px(count + 1) * ADVANCE <= width {
        count += 1;
    }
    count
}

/// A small triangle: right when closed, down when open.
fn arrow(rects: &mut Vec<Paint>, x: f32, y: f32, open: bool) {
    for step in 0..4u8 {
        let s = f32::from(step);
        let long = 8.0 - 2.0 * s;
        let rect = if open {
            Rect { x: x + s, y: y + s * 1.5, w: long, h: 1.5 }
        } else {
            Rect { x: x + s * 1.5, y: y + s, w: 1.5, h: long }
        };
        fill(rects, rect, TEXT);
    }
}

fn paint_row(rects: &mut Vec<Paint>, band: Rect, row: &TreeRow) {
    let indent = band.x + 4.0 + INDENT * px(row.depth);
    let right = band.x + band.w - 4.0;
    if row.folder() {
        arrow(rects, indent, band.y + 5.0, row.open);
        let count = row.count.to_string();
        let count_w = text_width(&count);
        let left = indent + 14.0;
        let room = (right - count_w - 8.0 - left).max(0.0);
        text(rects, &assets_tree::ellipsize(&row.label, chars_in(room)), left, band.y + 1.0, TEXT, room);
        text(rects, &count, right - count_w, band.y + 1.0, DIM, count_w + 1.0);
    } else {
        let tag = row.kind.map_or("", kind_tag);
        let tag_w = text_width(tag);
        text(rects, tag, indent, band.y + 1.0, DIM, tag_w + 1.0);
        let left = indent + tag_w + 6.0;
        let room = (right - left).max(0.0);
        text(rects, &assets_tree::ellipsize(&row.label, chars_in(room)), left, band.y + 1.0, TEXT, room);
    }
}

impl Editor {
    /// Set the project root scanned by the docked Assets panel.
    pub fn set_assets_root(&mut self, root: impl Into<PathBuf>) {
        self.assets.set_root(root);
    }

    /// The `editor_asset_tree` tool: set the kind, search, open folders or
    /// selection given, then reply with the docked Assets panel's rows.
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
            self.live.reset_panel();
        }
        Ok(reply)
    }

    /// Widen the Assets leaf to [`ASSETS_MIN_W`] when the window has room.
    pub(super) fn hold_assets_width(&mut self) {
        let placed = dock::layout(&self.root, view_rect(self.viewport));
        let Some(bar) = placed.splitters.iter().find(|bar| bar.id == ASSETS_SPLIT) else {
            return;
        };
        let span = bar.span.w - bar.rect.w;
        if span <= 0.0 {
            return;
        }
        let want = (ASSETS_MIN_W / span).min(0.5);
        if dock::ratio_of(&self.root, ASSETS_SPLIT).is_some_and(|ratio| ratio < want) {
            dock::set_ratio(&mut self.root, ASSETS_SPLIT, want);
        }
    }

    pub(super) fn press_assets(&mut self, content: Rect, x: f32, y: f32) -> Result<(), String> {
        let outcome = self.assets.press(content, x, y, self.live.now_ms);
        self.assets_outcome(outcome)
    }

    pub(super) fn assets_keys(&mut self, keys: &[EditorKey]) -> Result<(), String> {
        let outcome = self.assets.keys(keys);
        self.assets_outcome(outcome)
    }

    fn assets_outcome(&mut self, outcome: PressOutcome) -> Result<(), String> {
        match outcome {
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
                self.request_mesh(super::viewer_load::Target::File(path))
            }
        }
    }

    pub(super) fn select_asset_path(&mut self, path: &str) -> Result<(), String> {
        if self.tools.active() || self.workspace.drafting() {
            return Err("finish the request or preview before changing selection".into());
        }
        self.assets.select_path(path)?;
        self.selection = None;
        self.extra.clear();
        self.live.reset_panel();
        Ok(())
    }
}

fn search_rect(content: Rect) -> Rect {
    Rect { x: content.x + 4.0, y: content.y + BAR_H, w: (content.w - 8.0).max(0.0), h: SEARCH_H - 2.0 }
}

/// The role filter and the companion toggle, left of Ref.
fn toggle_rects(content: Rect) -> (Rect, Rect) {
    let right = refresh_rect(content).x - 2.0;
    let files_w = text_width("+F") + 8.0;
    let files = Rect { x: (right - files_w).max(content.x + 4.0), y: content.y + 3.0, w: files_w, h: BAR_H - 6.0 };
    let role_w = text_width("attachm") + 8.0;
    let role = Rect { x: (files.x - 2.0 - role_w).max(content.x + 4.0), y: content.y + 3.0, w: role_w, h: BAR_H - 6.0 };
    (role, files)
}

fn filter_rects(content: Rect) -> Vec<(&'static str, Option<Kind>, Rect)> {
    let mut x = content.x + 4.0;
    let y = content.y + 3.0;
    let max_x = toggle_rects(content).0.x - 4.0;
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
        Kind::Manifest => "[I]",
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
