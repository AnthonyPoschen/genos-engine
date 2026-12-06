//! The asset browser window: a tucked-away panel, opened on demand, that lists
//! the project's assets (`editor_asset_list`) with a kind filter, a search and
//! a used-in-scene switch, and shows a thumbnail of the chosen texture.
//!
//! It is a panel of its own, drawn with the dock's controls, and it keeps its
//! state here, so the frame loop holds two calls and nothing else. A person
//! opens it with Control, Shift and A (or the agent with
//! `editor_asset_panel`), clicks the search box to type, and picks a row. The
//! record is `docs/systems/asset-browser.md`.

use std::sync::Mutex;

use genos_assets::{Asset, Kind, Library, Query, Thumbnail};
use genos_input::InputCode;
use genos_ui::{
    button_panel_blocks, Action, Paint, PanelBlock, PanelButton, PanelCheck, PanelDropdown,
    PanelRow, PanelSection, Pointer, SliderStep, State, MENU_HIDE,
};

/// Rows of the list on one page.
const PAGE: usize = 8;
/// The longest search.
const SEARCH_MAX: usize = 60;
/// Longest edge of the thumbnail in texels, and the pixels each is drawn at.
const THUMB_EDGE: u32 = 32;
const TEXEL: f32 = 4.0;
/// The longest path a row shows before it keeps only the end.
const PATH_SHOWN: usize = 32;

const ID_KIND: u32 = 8000;
const ID_USED: u32 = 8001;
const ID_SEARCH: u32 = 8002;
const ID_PREV: u32 = 8003;
const ID_NEXT: u32 = 8004;
const ID_OPEN: u32 = 8005;
const ID_ROW: u32 = 8100;
const SECTION_FILTER: u32 = 8050;
const SECTION_LIST: u32 = 8051;
const SECTION_DETAIL: u32 = 8052;

/// The keys that type into the search: letters and digits, then marks.
const LETTERS: [(InputCode, char); 36] = [
    (InputCode::key_a, 'a'),
    (InputCode::key_b, 'b'),
    (InputCode::key_c, 'c'),
    (InputCode::key_d, 'd'),
    (InputCode::key_e, 'e'),
    (InputCode::key_f, 'f'),
    (InputCode::key_g, 'g'),
    (InputCode::key_h, 'h'),
    (InputCode::key_i, 'i'),
    (InputCode::key_j, 'j'),
    (InputCode::key_k, 'k'),
    (InputCode::key_l, 'l'),
    (InputCode::key_m, 'm'),
    (InputCode::key_n, 'n'),
    (InputCode::key_o, 'o'),
    (InputCode::key_p, 'p'),
    (InputCode::key_q, 'q'),
    (InputCode::key_r, 'r'),
    (InputCode::key_s, 's'),
    (InputCode::key_t, 't'),
    (InputCode::key_u, 'u'),
    (InputCode::key_v, 'v'),
    (InputCode::key_w, 'w'),
    (InputCode::key_x, 'x'),
    (InputCode::key_y, 'y'),
    (InputCode::key_z, 'z'),
    (InputCode::key_0, '0'),
    (InputCode::key_1, '1'),
    (InputCode::key_2, '2'),
    (InputCode::key_3, '3'),
    (InputCode::key_4, '4'),
    (InputCode::key_5, '5'),
    (InputCode::key_6, '6'),
    (InputCode::key_7, '7'),
    (InputCode::key_8, '8'),
    (InputCode::key_9, '9'),
];
const MARKS: [(InputCode, char, char); 3] = [
    (InputCode::key_period, '.', '.'),
    (InputCode::key_minus, '-', '_'),
    (InputCode::key_slash, '/', '/'),
];

/// What the panel shows and what it was asked for.
struct Panel {
    open: bool,
    kind: Option<Kind>,
    search: String,
    typing: bool,
    used_in_scene: bool,
    page: usize,
    chosen: Option<String>,
    /// The scene the used-in-scene switch reads, and the assets it found.
    scene: String,
    library: Option<Library>,
    rows: Vec<Asset>,
    total: usize,
    thumbnail: Option<Thumbnail>,
    stale: bool,
    ui: State,
    placed: bool,
    /// Why the list is empty or short, when it is not the filter.
    note: String,
    /// Mesh path queued for the host to open in the mesh viewer.
    pending_open: Option<String>,
}

static PANEL: Mutex<Option<Panel>> = Mutex::new(None);

fn with<T>(act: impl FnOnce(&mut Panel) -> T) -> T {
    let mut held = PANEL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    act(held.get_or_insert_with(Panel::new))
}

impl Panel {
    fn new() -> Self {
        Self {
            open: false,
            kind: None,
            search: String::new(),
            typing: false,
            used_in_scene: false,
            page: 0,
            chosen: None,
            scene: String::new(),
            library: None,
            rows: Vec::new(),
            total: 0,
            thumbnail: None,
            stale: true,
            ui: State::default(),
            placed: false,
            note: String::new(),
            pending_open: None,
        }
    }

    /// Read the project again and rebuild the page.
    fn refresh(&mut self) {
        self.stale = false;
        let library = Library::scan(&genos_scene_lib::repo_root());
        self.note.clear();
        let only = if self.used_in_scene {
            match library.used_in(&self.scene) {
                Ok(used) => Some(used),
                Err(err) => {
                    self.note = err;
                    None
                }
            }
        } else {
            None
        };
        let page = library.list(&Query {
            kind: self.kind,
            text: (!self.search.is_empty()).then(|| self.search.clone()),
            only,
            offset: self.page * PAGE,
            limit: Some(PAGE),
        });
        if page.items.is_empty() && self.page > 0 {
            self.page = 0;
            self.stale = true;
        }
        self.total = page.total;
        self.rows = page.items;
        self.thumbnail = self.chosen.as_deref().and_then(|path| library.thumbnail(path, THUMB_EDGE).ok());
        self.library = Some(library);
    }

    fn change(&mut self) {
        self.page = 0;
        self.stale = true;
    }

    fn kind_names() -> Vec<String> {
        std::iter::once("all").chain(Kind::ALL.iter().map(|k| k.name())).map(str::to_owned).collect()
    }

    fn blocks(&self) -> Vec<PanelBlock> {
        let names = Self::kind_names();
        let kind_at = self.kind.and_then(|k| Kind::ALL.iter().position(|a| *a == k)).map_or(0, |at| at + 1);
        let steps = names
            .iter()
            .enumerate()
            .map(|(at, name)| SliderStep { name: name.clone(), value: f64::from(u32::try_from(at).unwrap_or(0)) })
            .collect();
        let search = if self.typing { format!("{}_", self.search) } else if self.search.is_empty() { "-".into() } else { self.search.clone() };
        let pages = self.total.div_ceil(PAGE).max(1);
        let mut filter = vec![
            PanelRow {
                label: "Kind".into(),
                buttons: Vec::new(),
                slider: None,
                dropdown: Some(PanelDropdown::new(ID_KIND, f64::from(u32::try_from(kind_at).unwrap_or(0)), steps)),
                checks: Vec::new(),
            },
            PanelRow {
                label: "Search".into(),
                buttons: vec![PanelButton { id: ID_SEARCH, text: search, selected: self.typing }],
                slider: None,
                dropdown: None,
                checks: Vec::new(),
            },
            PanelRow {
                label: String::new(),
                buttons: Vec::new(),
                slider: None,
                dropdown: None,
                checks: vec![PanelCheck { id: ID_USED, text: "Used in scene".into(), on: self.used_in_scene }],
            },
            PanelRow {
                label: format!("{} found", self.total),
                buttons: vec![
                    PanelButton { id: ID_PREV, text: "Prev".into(), selected: false },
                    PanelButton { id: ID_NEXT, text: format!("Next {}/{pages}", self.page + 1), selected: false },
                ],
                slider: None,
                dropdown: None,
                checks: Vec::new(),
            },
        ];
        if !self.note.is_empty() {
            filter.push(PanelRow { label: self.note.clone(), buttons: Vec::new(), slider: None, dropdown: None, checks: Vec::new() });
        }
        let rows = self
            .rows
            .iter()
            .enumerate()
            .map(|(at, asset)| PanelRow {
                label: String::new(),
                buttons: vec![PanelButton {
                    id: ID_ROW + u32::try_from(at).unwrap_or(0),
                    text: shown(&asset.path),
                    selected: self.chosen.as_deref() == Some(asset.path.as_str()),
                }],
                slider: None,
                dropdown: None,
                checks: Vec::new(),
            })
            .collect();
        let mut blocks = vec![
            PanelBlock::Section(PanelSection::new(SECTION_FILTER, "Filter", false, filter)),
            PanelBlock::Section(PanelSection::new(SECTION_LIST, "Assets", false, rows)),
        ];
        if let Some(asset) = self.chosen_asset() {
            let mut detail = vec![
                PanelRow {
                    label: format!("{}  {}", asset.kind.name(), format_bytes(asset.bytes)),
                    buttons: Vec::new(),
                    slider: None,
                    dropdown: None,
                    checks: Vec::new(),
                },
                PanelRow {
                    label: shown(&asset.path),
                    buttons: Vec::new(),
                    slider: None,
                    dropdown: None,
                    checks: Vec::new(),
                },
            ];
            if asset.kind == Kind::Mesh {
                detail.push(PanelRow {
                    label: String::new(),
                    buttons: vec![PanelButton { id: ID_OPEN, text: "Open in viewer".into(), selected: false }],
                    slider: None,
                    dropdown: None,
                    checks: Vec::new(),
                });
            }
            blocks.push(PanelBlock::Section(PanelSection::new(SECTION_DETAIL, "Selected", false, detail)));
        }
        blocks
    }

    fn chosen_asset(&self) -> Option<&Asset> {
        let path = self.chosen.as_deref()?;
        self.rows
            .iter()
            .find(|asset| asset.path == path)
            .or_else(|| self.library.as_ref().and_then(|lib| lib.assets().iter().find(|asset| asset.path == path)))
    }

    fn act(&mut self, action: &Action) {
        match *action {
            Action::Select { id: ID_KIND, value } => {
                self.kind = Kind::ALL
                    .iter()
                    .enumerate()
                    .find(|(i, _)| (f64::from(u32::try_from(i + 1).unwrap_or(0)) - value).abs() < 0.5)
                    .map(|(_, k)| *k);
                self.change();
            }
            Action::Toggle { id: ID_USED, on } => {
                self.used_in_scene = on;
                self.change();
            }
            Action::Press(ID_SEARCH) => self.typing = !self.typing,
            Action::Press(ID_PREV) => {
                self.page = self.page.saturating_sub(1);
                self.stale = true;
            }
            Action::Press(ID_NEXT) => {
                if (self.page + 1) * PAGE < self.total {
                    self.page += 1;
                    self.stale = true;
                }
            }
            Action::Press(ID_OPEN) => {
                if let Some(asset) = self.chosen_asset().filter(|asset| asset.kind == Kind::Mesh) {
                    self.pending_open = Some(asset.path.clone());
                }
            }
            Action::Press(id) if id == MENU_HIDE => self.open = false,
            Action::Press(id) if (ID_ROW..ID_ROW + 100).contains(&id) => {
                let at = usize::try_from(id - ID_ROW).unwrap_or(0);
                let picked = self.rows.get(at).cloned();
                if let Some(asset) = picked {
                    if self.chosen.as_deref() == Some(asset.path.as_str()) && asset.kind == Kind::Mesh {
                        self.pending_open = Some(asset.path);
                    } else {
                        self.chosen = Some(asset.path);
                        self.stale = true;
                    }
                } else {
                    self.chosen = None;
                    self.stale = true;
                }
            }
            _ => {}
        }
    }

    fn type_keys(&mut self, pressed: &dyn Fn(InputCode) -> bool, shift: bool) {
        if pressed(InputCode::key_enter) {
            self.typing = false;
        } else if pressed(InputCode::key_escape) {
            self.typing = false;
            self.search.clear();
            self.change();
        } else if pressed(InputCode::key_backspace) {
            self.search.pop();
            self.change();
        } else if pressed(InputCode::key_space) {
            self.search.push(' ');
            self.change();
        } else if self.search.len() < SEARCH_MAX {
            let before = self.search.len();
            for (code, letter) in LETTERS {
                if pressed(code) {
                    self.search.push(if shift { letter.to_ascii_uppercase() } else { letter });
                }
            }
            for (code, plain, shifted) in MARKS {
                if pressed(code) {
                    self.search.push(if shift { shifted } else { plain });
                }
            }
            if self.search.len() != before {
                self.change();
            }
        }
    }
}

/// A path as a row shows it: the whole path, or its end after `..`.
fn shown(path: &str) -> String {
    let count = path.chars().count();
    if count <= PATH_SHOWN {
        return path.to_owned();
    }
    let tail: String = path.chars().skip(count - (PATH_SHOWN - 2)).collect();
    format!("..{tail}")
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        let tenths = bytes.saturating_mul(10) / (1024 * 1024);
        format!("{}.{} MB", tenths / 10, tenths % 10)
    } else if bytes >= 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{bytes} B")
    }
}

/// Whether the panel is open.
pub fn is_open() -> bool {
    with(|panel| panel.open)
}

/// Open or close the panel.
pub fn set_open(open: bool) {
    with(|panel| {
        panel.open = open;
        panel.stale = true;
        if !open {
            panel.typing = false;
        }
    });
}

/// Toggle the panel open or closed.
pub fn toggle() {
    with(|panel| {
        panel.open = !panel.open;
        panel.stale = true;
        panel.typing = false;
    });
}

/// Whether the panel is taking typed keys, so the mesh viewer's note does not.
pub fn typing() -> bool {
    with(|panel| panel.open && panel.typing)
}

/// The panel's keys for one frame: Control, Shift and A opens or closes it,
/// and while the search is being typed the letters are the search's. Returns
/// whether the keys were the panel's this frame.
pub fn keys(pressed: &dyn Fn(InputCode) -> bool, shift: bool, control: bool) -> bool {
    with(|panel| {
        if control && shift && pressed(InputCode::key_a) {
            panel.open = !panel.open;
            panel.stale = true;
            panel.typing = false;
            return true;
        }
        if !(panel.open && panel.typing) {
            return false;
        }
        panel.type_keys(pressed, shift);
        true
    })
}

/// What a frame of the panel adds to the picture and takes from the pointer.
pub struct Drawn {
    pub paints: Vec<Paint>,
    pub look_capture: bool,
    pub blur: bool,
    /// Mesh path the person asked to open in the mesh viewer.
    pub open_mesh: Option<String>,
}

/// Draw the panel when it is open, for scene `scene`, and apply what was pressed.
pub fn draw(scene: &str, viewport: [f32; 2], camera: &genos_scene::Camera, pointer: Pointer) -> Option<Drawn> {
    with(|panel| {
        if !panel.open {
            return None;
        }
        if panel.scene != scene {
            scene.clone_into(&mut panel.scene);
            panel.stale = true;
        }
        if panel.stale {
            panel.refresh();
        }
        if !panel.placed {
            panel.placed = true;
            panel.ui.panel_offset = [16.0, 36.0];
        }
        let blocks = panel.blocks();
        let frame = button_panel_blocks(&mut panel.ui, "Assets", &blocks, viewport, camera, pointer);
        let mut paints = frame.paints;
        for action in &frame.actions {
            panel.act(action);
        }
        if let Some(thumb) = &panel.thumbnail {
            let at = [16.0, viewport[1] - TEXEL * f32::from(u16::try_from(thumb.height).unwrap_or(0)) - 48.0];
            paints.extend(thumbnail_paints(thumb, at));
        }
        Some(Drawn {
            paints,
            look_capture: frame.look_capture,
            blur: frame.consumed.blur,
            open_mesh: panel.pending_open.take(),
        })
    })
}

/// A thumbnail as one square of paint per texel, from `at`.
fn thumbnail_paints(thumb: &Thumbnail, at: [f32; 2]) -> Vec<Paint> {
    let mut paints = Vec::new();
    let mut x = 0_u32;
    let mut y = 0_u32;
    for texel in thumb.rgb.chunks_exact(3) {
        if let [r, g, b] = *texel {
            let channel = |c: u8| f32::from(c) / 255.0;
            paints.push(Paint {
                x: at[0] + f32::from(u16::try_from(x).unwrap_or(0)) * TEXEL,
                y: at[1] + f32::from(u16::try_from(y).unwrap_or(0)) * TEXEL,
                w: TEXEL,
                h: TEXEL,
                color: [channel(r), channel(g), channel(b)],
                alpha: 1.0,
            });
        }
        x += 1;
        if x == thumb.width {
            x = 0;
            y += 1;
        }
    }
    paints
}

/// The kind filter an agent sets: every kind, or one.
#[derive(Clone, Copy)]
pub enum Pick {
    All,
    Only(Kind),
}

/// What `editor_asset_panel` may set, and the reply's view of the panel.
pub struct Ask<'a> {
    pub open: Option<bool>,
    pub kind: Option<Pick>,
    pub search: Option<&'a str>,
    pub used_in_scene: Option<bool>,
    pub choose: Option<&'a str>,
}

/// Set the panel as an agent asked and describe it.
pub fn ask(ask: &Ask<'_>) -> genos_mcp::json::Value {
    use genos_mcp::json;
    with(|panel| {
        if let Some(open) = ask.open {
            panel.open = open;
            panel.stale = true;
        }
        if let Some(pick) = ask.kind {
            panel.kind = match pick {
                Pick::All => None,
                Pick::Only(kind) => Some(kind),
            };
            panel.change();
        }
        if let Some(search) = ask.search {
            panel.search = search.chars().take(SEARCH_MAX).collect();
            panel.change();
        }
        if let Some(used) = ask.used_in_scene {
            panel.used_in_scene = used;
            panel.change();
        }
        if let Some(path) = ask.choose {
            panel.chosen = (!path.is_empty()).then(|| path.to_owned());
            panel.stale = true;
        }
        json::object([
            ("open", json::bool(panel.open)),
            ("kind", panel.kind.map_or(json::Value::Null, |k| json::string(k.name()))),
            ("search", json::string(panel.search.clone())),
            ("used_in_scene", json::bool(panel.used_in_scene)),
            ("chosen", panel.chosen.clone().map_or(json::Value::Null, json::string)),
        ])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(path: &str) -> Asset {
        Asset { path: path.to_owned(), kind: Kind::Texture, bytes: 1 }
    }

    #[test]
    fn the_kind_dropdown_picks_one_kind_or_all() {
        let mut panel = Panel::new();
        panel.act(&Action::Select { id: ID_KIND, value: 2.0 });
        assert_eq!(panel.kind, Some(Kind::ALL[1]));
        assert!(panel.stale);
        panel.act(&Action::Select { id: ID_KIND, value: 0.0 });
        assert_eq!(panel.kind, None);
    }

    #[test]
    fn a_filter_change_goes_back_to_the_first_page() {
        let mut panel = Panel::new();
        panel.page = 3;
        panel.act(&Action::Toggle { id: ID_USED, on: true });
        assert!(panel.used_in_scene);
        assert_eq!(panel.page, 0);
    }

    #[test]
    fn paging_stays_inside_the_list() {
        let mut panel = Panel::new();
        panel.total = PAGE + 1;
        panel.act(&Action::Press(ID_PREV));
        assert_eq!(panel.page, 0);
        panel.act(&Action::Press(ID_NEXT));
        panel.act(&Action::Press(ID_NEXT));
        assert_eq!(panel.page, 1);
    }

    #[test]
    fn pressing_a_row_chooses_its_asset() {
        let mut panel = Panel::new();
        panel.rows = vec![asset("assets/a.png"), asset("assets/b.png")];
        panel.act(&Action::Press(ID_ROW + 1));
        assert_eq!(panel.chosen.as_deref(), Some("assets/b.png"));
        panel.act(&Action::Press(ID_ROW + 9));
        assert_eq!(panel.chosen, None);
    }

    #[test]
    fn a_chosen_mesh_opens_from_the_button_or_a_second_click() {
        let mut panel = Panel::new();
        panel.rows = vec![Asset { path: "assets/soldier.json".into(), kind: Kind::Mesh, bytes: 4096 }];
        panel.act(&Action::Press(ID_ROW));
        assert_eq!(panel.chosen.as_deref(), Some("assets/soldier.json"));
        assert_eq!(panel.pending_open, None);
        panel.act(&Action::Press(ID_OPEN));
        assert_eq!(panel.pending_open.take().as_deref(), Some("assets/soldier.json"));
        panel.act(&Action::Press(ID_ROW));
        assert_eq!(panel.pending_open.take().as_deref(), Some("assets/soldier.json"));
    }

    #[test]
    fn typing_edits_the_search_and_enter_or_escape_end_it() {
        let mut panel = Panel::new();
        panel.typing = true;
        panel.type_keys(&|code| code == InputCode::key_g || code == InputCode::key_1, false);
        panel.type_keys(&|code| code == InputCode::key_period, false);
        panel.type_keys(&|code| code == InputCode::key_p, true);
        assert_eq!(panel.search, "g1.P");
        panel.type_keys(&|code| code == InputCode::key_backspace, false);
        assert_eq!(panel.search, "g1.");
        panel.type_keys(&|code| code == InputCode::key_enter, false);
        assert!(!panel.typing);
        assert_eq!(panel.search, "g1.");
        panel.typing = true;
        panel.type_keys(&|code| code == InputCode::key_escape, false);
        assert!(!panel.typing);
        assert_eq!(panel.search, "");
    }

    #[test]
    fn a_long_path_shows_its_end() {
        assert_eq!(shown("assets/a.png"), "assets/a.png");
        let long = format!("{}/sponza.gltf", "folder".repeat(10));
        let text = shown(&long);
        assert_eq!(text.chars().count(), PATH_SHOWN);
        assert!(text.starts_with("..") && text.ends_with("sponza.gltf"));
    }

    #[test]
    fn a_thumbnail_is_one_square_per_texel() {
        let thumb = Thumbnail { width: 2, height: 2, rgb: vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255] };
        let paints = thumbnail_paints(&thumb, [10.0, 20.0]);
        assert_eq!(paints.len(), 4);
        assert_eq!((paints[1].x, paints[1].y), (10.0 + TEXEL, 20.0));
        assert_eq!((paints[2].x, paints[2].y), (10.0, 20.0 + TEXEL));
        assert_eq!(paints[0].color, [1.0, 0.0, 0.0]);
    }

    #[test]
    fn the_agent_asks_and_the_reply_is_the_panels_state() {
        let reply = ask(&Ask {
            open: Some(true),
            kind: Some(Pick::Only(Kind::Mesh)),
            search: Some("hull"),
            used_in_scene: Some(true),
            choose: Some("assets/hull.png"),
        });
        assert_eq!(reply.get("open").and_then(genos_mcp::json::Value::as_bool), Some(true));
        assert_eq!(reply.get("kind").and_then(genos_mcp::json::Value::as_str), Some("mesh"));
        assert_eq!(reply.get("search").and_then(genos_mcp::json::Value::as_str), Some("hull"));
        assert!(!typing());
        let cleared = ask(&Ask { open: Some(false), kind: Some(Pick::All), search: Some(""), used_in_scene: Some(false), choose: Some("") });
        assert_eq!(cleared.get("chosen"), Some(&genos_mcp::json::Value::Null));
    }
}
