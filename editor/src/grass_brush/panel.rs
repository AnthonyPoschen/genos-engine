use super::*;
use genos_json::{array, int, object};
const PAGE: usize = 6;
const LEFT: f32 = 14.;
const TOP: f32 = 68.;
const W: f32 = 320.;
const ROW: f32 = 28.;

pub(super) struct Panel {
    pub enabled: bool,
    pub inspect: bool,
    pub selected: Option<usize>,
    pub density: u32,
    pub litter: bool,
    pub ratio: f32,
    pub width: f32,
    pub seed: u32,
    pub pressed: bool,
    pub capture: bool,
    page: usize,
    weights: Vec<(String, u32)>,
}

impl Panel {
    pub fn new(live: &LiveScene) -> Result<Self, String> {
        let mut weights: Vec<_> = (0..8).map(|i| (format!("grass:{i}"), 10)).collect();
        if let Some(dir) = std::env::var_os("GENOS_SCENES") {
            let file = PathBuf::from(dir).join(format!("{}.flora.json", live.scene_name()));
            if file.is_file() {
                let json =
                    genos_json::parse(&std::fs::read_to_string(&file).map_err(|e| e.to_string())?)?;
                for id in json
                    .get("meshes")
                    .and_then(Value::as_array)
                    .ok_or("expected flora meshes")?
                {
                    let id = id
                        .as_str()
                        .filter(|s| !s.trim().is_empty())
                        .ok_or("invalid flora mesh")?;
                    if !weights.iter().any(|(name, _)| name == id) {
                        weights.push((id.to_owned(), 0));
                    }
                }
            }
        }
        Ok(Self {
            enabled: false,
            inspect: false,
            selected: None,
            density: 225,
            litter: false,
            ratio: 0.6,
            width: 0.025,
            seed: 13,
            pressed: false,
            capture: false,
            page: 0,
            weights,
        })
    }
    pub fn mix(&self) -> Result<Vec<(String, u32)>, String> {
        let active: Vec<_> = self
            .weights
            .iter()
            .filter(|(_, w)| *w > 0)
            .cloned()
            .collect();
        if active.is_empty() {
            return Err("Set at least one weight".into());
        }
        if active.len() == 8
            && active
                .iter()
                .enumerate()
                .all(|(i, (id, w))| id == &format!("grass:{i}") && *w == active[0].1)
        {
            return Ok(vec![]);
        }
        Ok(active)
    }
    fn load(&mut self, mut mix: Vec<(String, u32)>) {
        for (i, (_, w)) in self.weights.iter_mut().enumerate() {
            *w = if mix.is_empty() && i < 8 { 10 } else { 0 };
        }
        for (id, weight) in mix.drain(..) {
            if let Some((_, w)) = self.weights.iter_mut().find(|(name, _)| *name == id) {
                *w = weight;
            } else {
                self.weights.push((id, weight));
            }
        }
        self.page = 0;
    }
}

fn row_y(i: usize) -> f32 {
    TOP + ROW * f32::from(u16::try_from(i).unwrap_or_default())
}
fn rect(out: &mut Vec<ScreenRect>, x: f32, y: f32, w: f32, h: f32, color: [f32; 3]) {
    out.push(ScreenRect { x, y, w, h, color });
}
fn label(out: &mut Vec<ScreenRect>, text: &str, x: f32, y: f32, color: [f32; 3]) {
    let (glyphs, _) = genos_ui::small_text(text, 0., 0., color);
    out.extend(glyphs.into_iter().map(|p| ScreenRect {
        x: x + p.x * 2.,
        y: y + p.y * 2.,
        w: p.w * 2.,
        h: p.h * 2.,
        color: p.color,
    }));
}

impl Brush {
    pub fn select(&mut self, live: &LiveScene, p: Vec3) {
        let Some(grass) = live.terrain_grass() else {
            return;
        };
        self.panel.selected = None;
        let Some((i, s)) = grass
            .strokes()
            .iter()
            .enumerate()
            .rev()
            .find(|(_, s)| (p.x - s.center[0]).hypot(p.z - s.center[1]) <= s.radius)
            .filter(|(_, s)| s.density > 0)
        else {
            self.note = "No paint here".into();
            return;
        };
        self.panel.selected = Some(i);
        self.panel.density = s.density;
        self.panel.litter = grass.is_litter(i);
        self.panel.width = s.width;
        self.panel.seed = s.seed;
        self.panel.ratio = s.length[0] / s.length[1];
        self.length = s.length[1];
        self.radius = s.radius;
        self.panel.load(grass.mix(i));
        self.note = format!("Area {} of {}", i + 1, grass.strokes().len());
    }
    fn apply_selected(&mut self, live: &mut LiveScene) -> Result<(), String> {
        let id = self.panel.selected.ok_or("Pick an area first")?;
        let grass = live.terrain_grass().ok_or("No terrain")?;
        let source = *grass.strokes().get(id).ok_or("Pick area again")?;
        let old = grass.to_json();
        let mut history = old.clone();
        let Value::Object(fields) = &mut history else {
            return Err("Invalid history".into());
        };
        let Some((_, Value::Array(entries))) = fields.iter_mut().find(|(key, _)| key == "strokes")
        else {
            return Err("Missing strokes".into());
        };
        let mut replacement = self.stroke(source.center).to_json();
        let mix = self.panel.mix()?;
        if let Value::Object(fields) = &mut replacement {
            if self.panel.litter {
                fields.push(("ground".into(), Value::String("litter".into())));
            }
            if !mix.is_empty() {
                fields.push((
                    "mix".into(),
                    array(
                        mix.into_iter()
                            .map(|(mesh, w)| {
                                object([
                                    ("mesh", Value::String(mesh)),
                                    ("weight", int(i64::from(w))),
                                ])
                            })
                            .collect(),
                    ),
                ));
            }
        }
        entries[id] = replacement;
        live.restore_grass(&history)?;
        self.undo = Some(old);
        self.export(live);
        Ok(())
    }
    pub fn stroke(&self, center: [f32; 2]) -> Stroke {
        Stroke {
            center,
            radius: self.radius,
            density: self.panel.density,
            length: [self.length * self.panel.ratio, self.length],
            width: self.panel.width,
            seed: self.panel.seed,
        }
    }
    pub fn menu(&mut self, live: &mut LiveScene, p: &mut EditorInput, enabled: bool) -> bool {
        self.panel.enabled = enabled;
        let pressed = p.buttons[0] && !self.panel.pressed;
        self.panel.pressed = p.buttons[0];
        if !p.buttons[0] {
            self.panel.capture = false;
        }
        if !enabled {
            return false;
        }
        if (428. ..510.).contains(&p.x) && (14. ..60.).contains(&p.y) {
            if pressed {
                self.active = !self.active;
                self.panel.inspect = true;
                self.panel.capture = true;
            }
            return true;
        }
        if !self.active || !(LEFT..LEFT + W).contains(&p.x) || !(TOP..row_y(16)).contains(&p.y) {
            return self.panel.capture;
        }
        if !pressed && p.wheel == 0. {
            return true;
        }
        if pressed {
            self.panel.capture = true;
        }
        let x = p.x - LEFT;
        let sign = if p.wheel != 0. {
            p.wheel.signum()
        } else if x < 272. {
            -1.
        } else {
            1.
        };
        let step = if p.ctrl { 10 } else { 1 };
        let change = |v: u32| {
            if sign > 0. {
                v.saturating_add(step)
            } else {
                v.saturating_sub(step)
            }
        };
        let row = (0..16).find(|i| p.y < row_y(i + 1)).unwrap_or(14);
        match row {
            0 if pressed => {
                self.panel.inspect = x < 160.;
                self.panel.selected = None;
                self.note.clear();
            }
            1 => {
                self.radius = (self.radius + sign * if p.ctrl { 1. } else { 0.1 }).clamp(0.1, 512.)
            }
            2 => {
                self.length = (self.length + sign * if p.ctrl { 0.1 } else { 0.01 }).clamp(0.03, 5.)
            }
            3 => self.panel.density = change(self.panel.density).clamp(1, 225),
            4 => self.panel.page = change_page(self.panel.page, self.panel.weights.len(), sign),
            5..=10 => {
                if let Some((_, w)) = self.panel.weights.get_mut(self.panel.page * PAGE + row - 5) {
                    *w = if pressed && x < 215. {
                        if *w == 0 { 10 } else { 0 }
                    } else {
                        change(*w)
                    };
                }
            }
            11 if pressed => {
                if x < 160. {
                    if let Err(e) = self.apply_selected(live) {
                        self.note = e;
                    }
                } else {
                    self.note = live
                        .save_grass()
                        .map_or_else(|e| e, |()| "Saved to scene".into());
                }
            }
            15 if pressed => self.panel.litter = !self.panel.litter,
            12 if pressed => {
                if x < 160. {
                    self.undo_last(live);
                } else {
                    self.active = false;
                }
            }
            _ => {}
        }
        true
    }
    pub fn draw_menu(&self, out: &mut Vec<ScreenRect>) {
        if !self.panel.enabled {
            return;
        }
        let fg = [0.88, 0.96, 1.];
        let accent = [0.38, 1., 0.84];
        let bg = [0.055, 0.11, 0.15];
        let tab = [0.16, 0.29, 0.36];
        rect(out, 428., 14., 82., 46., if self.active { tab } else { bg });
        label(out, "Flora", 438., 29., accent);
        if !self.active {
            return;
        }
        rect(out, LEFT, TOP, W, ROW * 15., bg);
        for (i, name) in ["Inspect", "Paint", "Apply", "Save", "Undo", "Close"]
            .iter()
            .enumerate()
        {
            let row = [0, 0, 11, 11, 12, 12][i];
            let x = LEFT + if i % 2 == 0 { 3. } else { 161. };
            let selected = i < 2 && (i == 0) == self.panel.inspect;
            rect(
                out,
                x,
                row_y(row) + 2.,
                155.,
                24.,
                if selected { accent } else { tab },
            );
            label(
                out,
                name,
                x + 14.,
                row_y(row) + 6.,
                if selected { bg } else { fg },
            );
        }
        rect(out, LEFT + 3., row_y(15) + 2., W - 6., 24., tab);
        label(
            out,
            if self.panel.litter {
                "Ground  Leaf litter"
            } else {
                "Ground  Grass"
            },
            LEFT + 10.,
            row_y(15) + 6.,
            accent,
        );
        let page = self.panel.page;
        let mut rows = vec![
            format!("Radius {:.1} m", self.radius),
            format!("Height {:.2} m", self.length),
            format!("Density {}", self.panel.density),
            format!(
                "Weights {}/{}",
                page + 1,
                self.panel.weights.len().div_ceil(PAGE)
            ),
        ];
        for (id, w) in self.panel.weights.iter().skip(page * PAGE).take(PAGE) {
            let name = Path::new(id)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(id);
            let short = if name.chars().count() > 13 {
                format!(
                    "{:.8}-{}",
                    name,
                    name.chars()
                        .skip(name.chars().count() - 4)
                        .collect::<String>()
                )
            } else {
                name.to_string()
            };
            rows.push(format!("{short} {w}"));
        }
        for (i, text) in rows.iter().enumerate() {
            let y = row_y(i + 1);
            label(
                out,
                text,
                LEFT + 9.,
                y + 6.,
                if i == 3 { accent } else { fg },
            );
            for (x, t) in [(225., "-"), (273., "+")] {
                rect(out, LEFT + x, y + 2., 43., 24., tab);
                label(out, t, LEFT + x + 16., y + 6., fg);
            }
        }
        label(
            out,
            if self.panel.inspect {
                "Pick area then Apply"
            } else {
                "Drag paint  Shift erase"
            },
            LEFT + 8.,
            row_y(13) + 6.,
            accent,
        );
        label(
            out,
            &format!("{:.24}", self.note),
            LEFT + 8.,
            row_y(14) + 6.,
            fg,
        );
    }
}
fn change_page(page: usize, n: usize, sign: f32) -> usize {
    if sign > 0. {
        (page + 1).min(n.saturating_sub(1) / PAGE)
    } else {
        page.saturating_sub(1)
    }
}
