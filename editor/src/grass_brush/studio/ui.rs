use super::{Rect, Library, panel, Action, ScreenRect, Point, Field, Studio, Kind, Dialog, Slider, Patch, EdgePattern, FLOORS};

type Color = [f32; 3];
const BAR: Color = [0.047, 0.091, 0.12];
const PANEL: Color = [0.071, 0.134, 0.17];
const SLOT: Color = [0.105, 0.19, 0.236];
const KEY: Color = [0.155, 0.274, 0.33];
const ON: Color = [0.105, 0.32, 0.319];
const MINT: Color = [0.46, 0.92, 0.80];
const GOLD: Color = [1., 0.756, 0.405];
const WHITE: Color = [0.923, 0.964, 0.974];
const MUTED: Color = [0.646, 0.77, 0.826];

fn box_at(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}
fn floor_color(data: &Library, name: &str) -> Color {
    if let Some((_, m)) = data.materials.iter().find(|(n, _)| n == name) {
        return std::array::from_fn(|i| (f32::from(m.low[i]) + f32::from(m.high[i])) / 510.);
    }
    match name {
        "litter" => [0.64, 0.52, 0.27],
        "dirt" => [0.84, 0.49, 0.31],
        _ => [0.55, 0.78, 0.36],
    }
}
fn px(i: usize) -> f32 {
    f32::from(u16::try_from(i).unwrap_or(u16::MAX))
}
fn slots(h: f32) -> usize {
    usize::try_from(genos_math::floor_i32(f64::from(h)))
        .unwrap_or(1)
        .max(1)
}

struct Ui<'a> {
    panel: &'a mut panel::Panel,
    hits: Vec<(Rect, Action)>,
    out: Vec<ScreenRect>,
    cursor: Point,
}
impl Ui<'_> {
    fn fill(&mut self, r: Rect, color: Color) {
        self.out.push(ScreenRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            color,
        });
    }
    fn text(&mut self, r: Rect, label: &str, fg: Color, bg: Color) {
        self.panel.font.paint(r, label, fg, bg, |p| {
            self.out.push(ScreenRect {
                x: p.x,
                y: p.y,
                w: p.w,
                h: p.h,
                color: p.color,
            });
        });
    }
    fn button(&mut self, r: Rect, label: &str, a: Action, accent: bool) {
        let [x, y] = self.cursor;
        let hover = x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h;
        let bg = if accent {
            MINT
        } else if hover {
            [0.22, 0.41, 0.46]
        } else {
            KEY
        };
        self.fill(r, bg);
        let gap = ((r.w - self.panel.font.width(label)) * 0.5).round().max(4.);
        self.text(
            box_at(r.x + gap, r.y, r.w - gap - 3., r.h),
            label,
            if accent { BAR } else { WHITE },
            bg,
        );
        self.hits.push((r, a));
    }
    fn step(&mut self, r: Rect, label: &str, field: Field) {
        self.hits.push((r, Action::EnterValue(field)));
        self.fill(r, SLOT);
        self.text(box_at(r.x + 9., r.y, r.w - 80., r.h), label, WHITE, SLOT);
        for (i, caption) in ["-", "+"].iter().enumerate() {
            self.button(
                box_at(r.x + r.w - 64. + px(i) * 33., r.y, 31., r.h),
                caption,
                Action::Change(field, i != 0),
                false,
            );
        }
    }
    fn list(
        &mut self,
        r: Rect,
        s: &mut Studio,
        section: usize,
        len: usize,
        height: f32,
        title: &str,
    ) -> std::ops::Range<usize> {
        let count = slots((r.h - 34.) / height);
        let start = s.offset[section].min(len.saturating_sub(count));
        s.offset[section] = start;
        let end = (start + count).min(len);
        let label = if len > count {
            format!("{title}  {}-{end}/{len}", start + 1)
        } else {
            format!("{title}   {len}")
        };
        self.text(box_at(r.x, r.y, r.w - 65., 28.), &label, MUTED, PANEL);
        if start > 0 {
            self.button(
                box_at(r.x + r.w - 62., r.y, 28., 26.),
                "<",
                Action::Scroll(section, start.saturating_sub(count)),
                false,
            );
        }
        if end < len {
            self.button(
                box_at(r.x + r.w - 30., r.y, 28., 26.),
                ">",
                Action::Scroll(section, end),
                false,
            );
        }
        start..end
    }
    fn item(&mut self, r: Rect, a: Action, on: bool) -> Color {
        let bg = if on { ON } else { SLOT };
        self.fill(r, bg);
        self.hits.push((r, a));
        if on {
            self.fill(box_at(r.x, r.y, 3., r.h), MINT);
        }
        bg
    }
    fn library(&mut self, s: &mut Studio, w: f32, h: f32) {
        self.fill(box_at(0., 56., w, h - 56.), PANEL);
        let x = 16.;
        let span = w - 32.;
        let split = (h * 0.485).round();
        for (i, (top, end, title, len)) in [
            (70., split, "GROUPS", s.data.groups.len()),
            (split + 12., h - 10., "TERRAINS", s.data.terrains.len()),
        ]
        .into_iter()
        .enumerate()
        {
            let rows = self.list(box_at(x, top, span, end - top - 45.), s, i, len, 50., title);
            for (slot, index) in rows.enumerate() {
                let y = top + 34. + px(slot) * 50.;
                let r = box_at(x, y, span, 46.);
                let (name, summary, ground, action, active) = if i == 0 {
                    let g = &s.data.groups[index];
                    let count = g.rows.len();
                    (
                        &g.name,
                        format!("{count} terrain{}", if count == 1 { "" } else { "s" }),
                        None,
                        Action::Group(index),
                        s.group == Some(index),
                    )
                } else {
                    let t = &s.data.terrains[index];
                    (
                        &t.name,
                        format!("{}  /  {} plants", t.ground, t.plants.len()),
                        Some(floor_color(&s.data, &t.ground)),
                        Action::Terrain(index),
                        s.group.is_none() && s.terrain == index,
                    )
                };
                let bg = self.item(r, action, active);
                if let Some(color) = ground {
                    self.fill(box_at(x + 11., y + 15., 15., 15.), color);
                }
                let pad = if i == 0 { 12. } else { 36. };
                self.text(
                    box_at(x + pad, y + 2., span - pad - 4., 21.),
                    name,
                    if active { MINT } else { WHITE },
                    bg,
                );
                self.text(
                    box_at(x + pad, y + 23., span - pad - 4., 20.),
                    &summary,
                    MUTED,
                    bg,
                );
            }
            self.button(
                box_at(x, end - 39., span, 34.),
                if i == 0 {
                    "+ New group"
                } else {
                    "+ New terrain"
                },
                Action::New(i == 0),
                false,
            );
        }
        self.fill(box_at(x, split + 2., span, 1.), KEY);
    }

    fn inspector(&mut self, s: &mut Studio, x: f32, w: f32, h: f32) {
        self.fill(box_at(x - 16., 56., w + 32., h - 56.), PANEL);
        if s.data.terrains.is_empty() {
            return;
        }
        if let Some(active) = s.litter {
            self.text(box_at(x,65.,w,32.),"LITTER DEFAULTS",MINT,PANEL);
            self.text(box_at(x,100.,w,26.),"Shared across all groups",MUTED,PANEL);
            let width = w / px(s.data.litter.len());
            for (i, rule) in s.data.litter.iter().enumerate() {
                self.button(box_at(x+px(i)*width,138.,width-3.,31.),&rule.name,Action::Litter(Some(i)),i==active);
            }
            let rule = &s.data.litter[active];
            for (i,label) in ["Chance (%)","Min pieces","Max pieces","Inner radius (m)","Outer radius (m)"].iter().enumerate(){
                let digits = if matches!(i, 1|2) {0} else {2};
                self.step(box_at(x,186.+px(i)*41.,w,36.),&format!("{label}  {:.digits$}",rule.values[i]),Field::Litter(i));
            }
            self.text(box_at(x,400.,w,27.),"Debris and relative weight",MINT,PANEL);
            for (i,(id,weight)) in rule.pieces().enumerate(){
                let y=430.+px(i)*35.;
                if y+31.>h-60. {break;}
                self.step(box_at(x,y,w,31.), &format!("{weight}   {}",id.trim_end_matches(".glb")),Field::DebrisWeight(i));
            }
            self.button(box_at(x,h-52.,w,36.),"Back to mix",Action::Litter(None),false);
            return;
        }
        let group = s.group.is_some();
        let sites = s.data.plant_layer(s.group, s.terrain);
        let name = if let Some(i) = s.group {
            &s.data.groups[i].name
        } else {
            &s.data.terrains[s.terrain].name
        };
        self.text(
            box_at(x, 68., w - 87., 22.),
            if sites && !group {
                "PLANT PALETTE"
            } else if group {
                "GROUP TEMPLATE"
            } else {
                "TERRAIN TEMPLATE"
            },
            MUTED,
            PANEL,
        );
        self.text(box_at(x, 93., w - 87., 26.), name, MINT, PANEL);
        if !sites {
            self.button(
                box_at(x + w - 81., 62., 81., 29.),
                if s.edges { "Mix" } else { "Edges" },
                Action::Edges,
                s.edges,
            );
        }
        self.button(
            box_at(x + w - 81., 95., 81., 29.),
            "Rename",
            Action::Rename,
            false,
        );
        self.fill(box_at(x, 129., w, 1.), KEY);
        if s.edges {
            self.edges(s, x, w, h);
            return;
        }
        let (top, len, selected) = if let Some(i) = s.group {
            (145., s.data.groups[i].rows.len(), s.row)
        } else {
            let t = &s.data.terrains[s.terrain];
            if s.materials {
                self.materials(s, x, w, h);
                return;
            }
            if sites {
                self.text(box_at(x, 144., w, 32.), "Plant layer", MINT, PANEL);
                self.text(box_at(x, 183., w, 32.), "Density controls how many sites fill.", MUTED, PANEL);
            } else {
                self.button(
                    box_at(x, 144., w, 32.),
                    &format!("Material    /    {}    >", t.ground),
                    Action::Materials,
                    false,
                );
                self.step(
                    box_at(x, 183., w, 32.),
                    &format!("Grass density   {:.1}%", t.density(Kind::Grass) * 100.),
                    Field::Coverage(Kind::Grass),
                );
            }
            self.step(
                box_at(x, 221., w, 32.),
                &format!(
                    "Shrubs/trees density   {:.1}%",
                    t.density(Kind::Plant) * 100.
                ),
                Field::Coverage(Kind::Plant),
            );
            (267., t.plants.len(), s.plant)
        };
        let settings = h - if group { 296. } else { 220. };
        let rows = self.list(
            box_at(x, top, w, settings - top - if group { 80. } else { 48. }),
            s,
            2,
            len,
            44.,
            if group { "TERRAIN MIX" } else { "MIX BY TYPE" },
        );
        let totals = if let Some(g) = s.group {
            [s.data.groups[g]
                .rows
                .iter()
                .map(|r| f64::from(r.weight))
                .sum::<f64>(); 2]
        } else {
            let t = &s.data.terrains[s.terrain];
            [t.total(Kind::Grass), t.total(Kind::Plant)]
        };
        for (n, i) in rows.enumerate() {
            let y = top + 34. + px(n) * 44.;
            let bg = self.item(box_at(x, y, w, 40.), Action::Row(i), selected == i);
            let (label, weight, accent, total) = if let Some(g) = s.group {
                let row = &s.data.groups[g].rows[i];
                let terrain = &s.data.terrains[row.terrain];
                let color = floor_color(&s.data, &terrain.ground);
                self.fill(box_at(x + 12., y + 11., 18., 18.), color);
                (terrain.name.clone(), row.weight, color, totals[0])
            } else {
                let p = &s.data.terrains[s.terrain].plants[i];
                self.panel
                    .gallery
                    .draw(&mut self.out, &p.id, x + 6., y + 1., 38., 38.);
                (
                    self.panel.label(&p.id),
                    p.weight,
                    MINT,
                    totals[usize::from(Kind::of(&p.id) == Kind::Plant)],
                )
            };
            let fraction = genos_math::f32_from_f64(f64::from(weight) / total);
            self.text(box_at(x + 46., y, w - 118., 33.), &label, WHITE, bg);
            self.text(
                box_at(x + w - 62., y, 60., 33.),
                &format!("{:.1}%", fraction * 100.),
                MUTED,
                bg,
            );
            self.fill(box_at(x + 46., y + 33., (w - 56.) * fraction, 3.), accent);
        }
        if len == 0 {
            self.text(
                box_at(x, top + 40., w, 26.),
                "No plants selected",
                MUTED,
                PANEL,
            );
        }
        if let Some(g) = s.group {
            if let Some(patch) = &s.patch {
                let name = &s.data.terrains[s.data.groups[g].rows[s.row].terrain].name;
                self.text(
                    box_at(x, settings - 76., w, 26.),
                    &format!("Patch   {:.1}%  /  {name}", patch.percentage(s.row)),
                    MINT,
                    PANEL,
                );
            }
        }
        let split = if group { (w - 6.) / 2. } else { (w - 12.) / 3. };
        self.button(
            box_at(x, settings - 43., split, 32.),
            if group { "+ Terrain" } else { "+ Plant" },
            Action::Add,
            false,
        );
        if len > usize::from(group) {
            self.button(
                box_at(x + split + 6., settings - 43., split, 32.),
                "Remove",
                Action::Remove,
                false,
            );
        }
        if len == 0 {
            return;
        }
        if !group {
            self.button(
                box_at(x + 2. * split + 12., settings - 43., split, 32.),
                "Clear mix",
                Action::ClearPlants,
                false,
            );
        }
        let (weight, range) = if let Some(g) = s.group {
            let row = &s.data.groups[g].rows[selected];
            (row.weight, row.clump)
        } else {
            let plant = &s.data.terrains[s.terrain].plants[selected];
            (plant.weight, plant.scale)
        };
        let label = if group { "Clump" } else { "Scale" };
        let unit = if group { " m" } else { "x" };
        self.step(
            box_at(x, settings, w, 32.),
            &format!("Weight   {weight}"),
            Field::Weight,
        );
        self.step(
            box_at(x, settings + 38., w, 32.),
            &format!("{label} min   {:.2}{unit}", range[0]),
            Field::Min,
        );
        self.step(
            box_at(x, settings + 76., w, 32.),
            &format!("{label} max   {:.2}{unit}", range[1]),
            Field::Max,
        );
        if let Some(g) = s.group {
            let row = &s.data.groups[g].rows[s.row];
            self.step(
                box_at(x, settings + 114., w, 32.),
                &format!("Weight range   +/- {:.1}%", row.variance * 100.),
                Field::Variance,
            );
            self.step(
                box_at(x, settings + 152., w, 32.),
                &format!("Region   {:.1} m", row.region),
                Field::Region,
            );
            self.button(
                box_at(x, settings + 194., w, 34.),
                if sites { "Edit plant palette" } else { "Edit selected terrain" },
                Action::EditTerrain,
                false,
            );
        } else {
            self.button(
                box_at(x, settings + 118., w, 34.),
                "Duplicate plant",
                Action::Duplicate,
                false,
            );
        }
        self.text(
            box_at(x, h - 57., w, 21.),
            "Click to type   /   Shift for larger steps",
            MUTED,
            PANEL,
        );
        self.text(
            box_at(x, h - 32., w, 21.),
            "Shared across linked zones",
            GOLD,
            PANEL,
        );
    }
}
impl Ui<'_> {
    fn dialog(&mut self, s: &mut Studio, w: f32, h: f32) {
        self.hits.clear();
        let tall = matches!(s.dialog, Some(Dialog::Choose));
        let height = if tall { 476. } else { 204. };
        let x = (w / 2. - 224.).round();
        let y = ((h - height) / 2.).round();
        self.fill(box_at(x - 3., y - 3., 454., height + 6.), KEY);
        self.fill(box_at(x, y, 448., height), PANEL);
        let slot = box_at(x + 290., y + height - 51., 138., 34.);
        match &s.dialog {
            Some(Dialog::Name {
                material,
                group,
                create,
                text,
                replace,
            }) => {
                let what = if *material {
                    "material"
                } else if *group {
                    "group"
                } else {
                    "terrain"
                };
                let verb = if *create { "New" } else { "Rename" };
                self.text(
                    box_at(x + 20., y + 13., 408., 30.),
                    &format!("{verb} {what} template"),
                    MINT,
                    PANEL,
                );
                let bg = if *replace { ON } else { BAR };
                self.fill(box_at(x + 20., y + 54., 408., 44.), bg);
                self.text(
                    box_at(x + 30., y + 54., 389., 44.),
                    &format!("{text}|"),
                    WHITE,
                    bg,
                );
                self.button(
                    slot,
                    if *create { "Create" } else { "Rename" },
                    Action::Accept,
                    true,
                );
            }
            Some(Dialog::Numeric {
                field,
                text,
                replace,
            }) => {
                let label = match field {
                    Field::Variance => "Regional weight variation (0 to 100%)",
                    Field::Region => "Region size in metres",
                    Field::DebrisWeight(_) => "Debris weight",
                    Field::Litter(i) => ["Chance (%)","Minimum pieces","Maximum pieces","Inner radius (m)","Outer radius (m)"][*i],
                    Field::Grain(_) => "Grain scale in metres",
                    Field::Colour(_, false) => "Dark colour (RRGGBB)",
                    Field::Colour(_, true) => "Light colour (RRGGBB)",
                    Field::Weight => "Planting weight",
                    Field::Seed => "Patch seed",
                    Field::Density => "Density",
                    Field::Height => "Base height in metres",
                    Field::Coverage(Kind::Grass) => "Grass density (%)",
                    Field::Coverage(Kind::Plant) => "Shrub and tree density (%)",
                    Field::Min if s.group.is_some() => "Minimum clump size in metres",
                    Field::Max if s.group.is_some() => "Maximum clump size in metres",
                    Field::Min => "Minimum scale",
                    Field::Max => "Maximum scale",
                };
                self.text(box_at(x + 20., y + 13., 408., 30.), label, MINT, PANEL);
                let bg = if *replace { ON } else { BAR };
                self.fill(box_at(x + 20., y + 54., 408., 44.), bg);
                self.text(
                    box_at(x + 30., y + 54., 389., 44.),
                    &format!("{text}|"),
                    WHITE,
                    bg,
                );
                self.button(slot, "Set value", Action::Accept, true);
            }
            Some(Dialog::Discard) => {
                self.text(
                    box_at(x + 20., y + 20., 408., 32.),
                    "Discard template changes?",
                    GOLD,
                    PANEL,
                );
                self.text(
                    box_at(x + 20., y + 59., 408., 32.),
                    "The saved library will stay unchanged.",
                    WHITE,
                    PANEL,
                );
                self.button(slot, "Discard", Action::Discard, false);
            }
            Some(Dialog::Choose) => {
                let options: Vec<_> = if let Some(g) = s.group {
                    (0..s.data.terrains.len())
                        .filter(|i| !s.data.groups[g].rows.iter().any(|r| r.terrain == *i))
                        .collect()
                } else {
                    let sites = s.data.plant_layer(s.group, s.terrain);
                    (0..self.panel.library.len())
                        .filter(|&i| !sites || !self.panel.library[i].starts_with("grass:"))
                        .collect()
                };
                let group = s.group.is_some();
                let range = self.list(
                    box_at(x + 20., y + 14., 408., 396.),
                    s,
                    3,
                    options.len(),
                    45.,
                    if group { "ADD TERRAIN" } else { "ADD PLANT" },
                );
                for (j, i) in range.enumerate() {
                    let top = y + 52. + px(j) * 45.;
                    let id = options[i];
                    let bg = self.item(box_at(x + 20., top, 408., 42.), Action::Pick(id), false);
                    let label = if group {
                        let t = &s.data.terrains[id];
                        self.fill(
                            box_at(x + 34., top + 11., 20., 20.),
                            floor_color(&s.data, &t.ground),
                        );
                        t.name.clone()
                    } else {
                        let key = &self.panel.library[id];
                        self.panel
                            .gallery
                            .draw(&mut self.out, key, x + 22., top + 1., 40., 40.);
                        self.panel.label(key)
                    };
                    self.text(box_at(x + 70., top, 350., 42.), &label, WHITE, bg);
                }
            }
            None => return,
        }
        if !s.notice.is_empty() {
            self.text(box_at(x + 20., y + 104., 408., 34.), &s.notice, GOLD, PANEL);
        }
        self.button(
            box_at(x + 20., y + height - 51., 118., 34.),
            "Cancel",
            Action::Cancel,
            false,
        );
    }
}

impl Studio {
    pub(super) fn draw(
        &mut self,
        panel: &mut panel::Panel,
        [width, height]: Point,
    ) -> Vec<ScreenRect> {
        let scale = (width / 1152.).min(height / 676.).clamp(0.1, 1.);
        let [w, h] = [width / scale, height / scale];
        let mut ui = Ui {
            panel,
            hits: vec![],
            out: vec![],
            cursor: self.cursor.map(|v| v / scale),
        };
        let left = (w * 0.20).clamp(228., 320.).round();
        let right = (w * 0.263).clamp(306., 410.).round();
        let mid = w - left - right;
        ui.fill(box_at(0., 0., w, 56.), BAR);
        ui.fill(box_at(18., 17., 5., 22.), MINT);
        ui.text(box_at(34., 0., 140., 56.), "FLORA STUDIO", MINT, BAR);
        ui.button(
            box_at(175., 11., 118., 34.),
            "Back to map",
            Action::Back,
            false,
        );
        let status = if !self.notice.is_empty() {
            &self.notice
        } else if self.data != self.original {
            "Unsaved changes"
        } else {
            "Preview only"
        };
        ui.text(
            box_at(312., 0., w - 782., 56.),
            status,
            if self.data == self.original {
                MUTED
            } else {
                GOLD
            },
            BAR,
        );
        if !self.data.litter.is_empty() {
            ui.button(box_at(w-448.,11.,127.,34.),"Litter",Action::Litter(Some(self.litter.unwrap_or_default())),self.litter.is_some());
        }
        let sites = self.data.plant_layer(self.group, self.terrain);
        ui.button(
            box_at(w - 311., 11., 136., 34.),
            "Save library",
            Action::Save,
            self.group.is_none(),
        );
        if self.group.is_some() {
            ui.button(
                box_at(w - 165., 11., 149., 34.),
                if self.data == self.original {
                    "Place group"
                } else {
                    "Save & place"
                },
                Action::Place,
                true,
            );
        }
        ui.library(self, left, h);
        ui.inspector(self, w - right + 16., right - 32., h);
        ui.fill(box_at(left, 56., mid, 53.), SLOT);
        ui.text(
            box_at(left + 14., 56., mid - 463., 53.),
            if self.regions {
                "REGION MAP"
            } else if mid > 635. {
                "LIVE   /   32 x 32 m"
            } else {
                "32 x 32 m"
            },
            MINT,
            SLOT,
        );
        let end = w - right;
        if self.regions {
            ui.text(
                box_at(end - 403., 67., 300., 31.),
                "Select a terrain to compare its share",
                MUTED,
                SLOT,
            );
        } else {
            ui.button(
                box_at(end - 446., 67., 116., 31.),
                "Ground only",
                Action::GroundOnly,
                self.ground_only,
            );
            for (i, label) in ["Orbit", "Top", "Low"].iter().enumerate() {
                ui.button(
                    box_at(end - 321. + px(i) * 74., 67., 69., 31.),
                    label,
                    Action::View(i),
                    false,
                );
            }
        }
        ui.button(
            box_at(end - 91., 67., 35., 31.),
            "-",
            Action::Zoom(false),
            false,
        );
        ui.button(
            box_at(end - 50., 67., 35., 31.),
            "+",
            Action::Zoom(true),
            false,
        );
        let bottom = if self.regions { h - 92. } else { h - 126. };
        self.view = box_at(
            left * scale,
            109. * scale,
            mid * scale,
            (bottom - 109.) * scale,
        );
        if self.patch.is_none() || !self.failure.is_empty() {
            ui.fill(box_at(left, 109., mid, bottom - 109.), BAR);
            let message = if self.failure.is_empty() {
                "Create a terrain to preview a patch"
            } else {
                &self.failure
            };
            ui.text(
                box_at(left + 22., h * 0.5, mid - 44., 36.),
                message,
                GOLD,
                BAR,
            );
        }
        ui.fill(box_at(left, bottom, mid, h - bottom), BAR);
        if !self.regions {
            let minutes = (self.daylight.hour * 60.).round().min(1439.);
            let label = format!(
                "Time of day   {:02.0}:{:02.0}",
                (minutes / 60.).floor(),
                minutes % 60.
            );
            ui.text(
                box_at(left + 14., bottom + 5., 181., 30.),
                &label,
                WHITE,
                BAR,
            );
            ui.slider(
                box_at(left + 197., bottom + 5., mid - 218., 30.),
                Slider::Time,
                minutes / 1440.,
            );
        }
        let [grass, shrubs, trees] = self.patch.as_ref().map_or([0; 3], Patch::counts);
        ui.text(
            box_at(left + 14., h - 86., mid - 235., 30.),
            &if self.regions {
                "Local targets before clump placement".to_owned()
            } else if sites {
                format!("{} plants on 25 sample sites", shrubs + trees)
            } else {
                format!("{grass} grass  /  {shrubs} shrubs  /  {trees} trees")
            },
            WHITE,
            BAR,
        );
        if let Some(g) = self.group {
            ui.button(
                box_at(end - 169., h - 85., 156., 30.),
                if self.regions {
                    "3D patch"
                } else {
                    "Region map"
                },
                Action::Regions,
                self.regions,
            );
            if self.regions && self.failure.is_empty() {
                if let Some(p) = &self.patch {
                    let name = &self.data.terrains[self.data.groups[g].rows[self.row].terrain].name;
                    ui.regions(p, self.row, name, box_at(left, 109., mid, bottom - 109.));
                    self.view.w = 0.;
                }
            }
        }
        let span = (mid - 40.) / 3.;
        for (i, (field, label)) in [
            (Field::Seed, format!("Seed {}", self.seed)),
            (Field::Density, format!("Density {}", self.density)),
            (Field::Height, format!("Base {:.2} m", self.height)),
        ]
        .into_iter()
        .enumerate()
        {
            if (self.regions || sites) && i > 0 {
                continue;
            }
            ui.step(
                box_at(left + 13. + px(i) * (span + 7.), h - 47., span, 34.),
                &label,
                field,
            );
        }
        if sites && !self.regions {
            ui.text(
                box_at(left + 20. + span, h - 47., mid - 32. - span, 34.),
                "Scale is relative to each original model.",
                MUTED,
                BAR,
            );
        }
        if self.dialog.is_some() {
            ui.dialog(self, w, h);
        }
        for r in &mut ui.out {
            r.x *= scale;
            r.y *= scale;
            r.w *= scale;
            r.h *= scale;
        }
        self.hits = ui
            .hits
            .into_iter()
            .map(|(r, a)| {
                (
                    box_at(r.x * scale, r.y * scale, r.w * scale, r.h * scale),
                    a,
                )
            })
            .collect();
        ui.out
    }
}

impl Ui<'_> {
    fn slider(&mut self, track: Rect, slider: Slider, value: f32) {
        self.hits.push((track, Action::Slide(slider)));
        let thumb = track.w * value;
        self.fill(box_at(track.x, track.y + 13., track.w, 5.), KEY);
        self.fill(box_at(track.x, track.y + 13., thumb, 5.), MINT);
        self.fill(box_at(track.x + thumb - 5., track.y + 4., 10., 23.), WHITE);
    }
    fn edges(&mut self, s: &mut Studio, x: f32, w: f32, h: f32) {
        let source = s.selected_terrain();
        let t = &s.data.terrains[source];
        self.text(box_at(x, 139., w, 26.), "FROM TERRAIN", MUTED, PANEL);
        self.fill(box_at(x, 170., w, 34.), SLOT);
        self.fill(
            box_at(x + 9., 179., 16., 16.),
            floor_color(&s.data, &t.ground),
        );
        self.text(box_at(x + 34., 170., w - 106., 34.), &t.name, WHITE, SLOT);
        let targets: Vec<_> = if let Some(g) = s.group {
            let rows = &s.data.groups[g].rows;
            if rows.len() > 1 {
                self.button(
                    box_at(x + w - 64., 170., 30., 34.),
                    "<",
                    Action::Source(false),
                    false,
                );
                self.button(
                    box_at(x + w - 31., 170., 31., 34.),
                    ">",
                    Action::Source(true),
                    false,
                );
            }
            rows.iter()
                .map(|r| r.terrain)
                .filter(|id| *id != source)
                .collect()
        } else {
            (0..s.data.terrains.len())
                .filter(|id| *id != source)
                .collect()
        };
        let count = slots((h - 546.) / 36.);
        let start = s.edge_offset.min(targets.len().saturating_sub(count));
        self.text(box_at(x, 215., w - 65., 28.), "TOWARDS", MUTED, PANEL);
        if start > 0 {
            self.button(
                box_at(x + w - 64., 215., 30., 26.),
                "<",
                Action::Scroll(4, start.saturating_sub(count)),
                false,
            );
        }
        if start + count < targets.len() {
            self.button(
                box_at(x + w - 31., 215., 31., 26.),
                ">",
                Action::Scroll(4, start + count),
                false,
            );
        }
        self.button(
            box_at(x, 249., w, 32.),
            "Any neighbour",
            Action::Target(None),
            s.edge_target.is_none(),
        );
        for (i, &id) in targets.iter().skip(start).take(count).enumerate() {
            let y = 285. + 36. * px(i);
            let bg = self.item(
                box_at(x, y, w, 32.),
                Action::Target(Some(id)),
                s.edge_target == Some(id),
            );
            let target = &s.data.terrains[id];
            self.fill(
                box_at(x + 10., y + 9., 14., 14.),
                floor_color(&s.data, &target.ground),
            );
            self.text(box_at(x + 32., y, w - 110., 32.), &target.name, WHITE, bg);
            self.text(
                box_at(x + w - 74., y, 72., 32.),
                if t.edges.contains_key(&id) {
                    "Custom"
                } else {
                    "Default"
                },
                MUTED,
                bg,
            );
        }
        let edge = s.edge();
        let (label, low, high) = if edge.pattern == EdgePattern::Patches {
            ("Patch width", "Narrow", "Wide")
        } else {
            ("Blend", "Hard", "Soft")
        };
        let y = h - 256.;
        self.fill(box_at(x, y, w, 1.), KEY);
        self.text(
            box_at(x, y + 10., w, 28.),
            &format!("{label}   {:.0}%", 100. * edge.blend),
            WHITE,
            PANEL,
        );
        let track = box_at(x + 6., y + 38., w - 12., 30.);
        self.slider(track, Slider::Blend, edge.blend);
        self.text(box_at(x, y + 67., 104., 22.), low, MUTED, PANEL);
        self.text(box_at(x + w - 48., y + 67., 48., 22.), high, MUTED, PANEL);
        let part = (w - 12.) / 4.;
        for (i, (value, label)) in [
            (EdgePattern::Smooth, "Smooth"),
            (EdgePattern::Broken, "Broken"),
            (EdgePattern::Patches, "Patches"),
            (EdgePattern::Dirty, "Dirty"),
        ]
        .into_iter()
        .enumerate()
        {
            self.button(
                box_at(x + px(i) * (part + 4.), y + 102., part, 32.),
                label,
                Action::Pattern(value),
                edge.pattern == value,
            );
        }
        self.button(
            box_at(x, y + 146., w, 32.),
            if s.edge_target.is_some() {
                "Use terrain default"
            } else {
                "Reset edge"
            },
            Action::Inherit,
            false,
        );
        self.text(
            box_at(x, y + 188., w, 26.),
            "Changes the source side only",
            GOLD,
            PANEL,
        );
        self.text(
            box_at(x, y + 215., w, 26.),
            if targets.is_empty() || s.group.is_none() {
                "Preview edges in a mixed group"
            } else {
                "Shared by all matching groups"
            },
            MUTED,
            PANEL,
        );
    }
}

impl Ui<'_> {
    fn materials(&mut self, s: &mut Studio, x: f32, w: f32, h: f32) {
        let n = FLOORS.len() + s.data.materials.len();
        let y = h - 275.;
        let rows = self.list(box_at(x, 142., w, y - 144.), s, 3, n, 39., "MATERIALS");
        let selected = &s.data.terrains[s.terrain].ground;
        for (slot, id) in rows.enumerate() {
            let name = s.data.material_name(id);
            let top = 176. + px(slot) * 39.;
            let bg = self.item(box_at(x, top, w, 35.), Action::Ground(id), name == selected);
            self.fill(
                box_at(x + 9., top + 8., 19., 19.),
                floor_color(&s.data, name),
            );
            self.text(box_at(x + 40., top, w - 46., 35.), name, WHITE, bg);
        }
        self.button(
            box_at(x, y, w, 33.),
            "+ New material",
            Action::NewMaterial,
            false,
        );
        if let Some((i, (_, m))) = s
            .data
            .materials
            .iter()
            .enumerate()
            .find(|(_, (name, _))| name == selected)
        {
            for (j, (label, colour)) in [("Dark", m.low), ("Light", m.high)].into_iter().enumerate()
            {
                let field = Field::Colour(i, j == 1);
                let top = y + 48. + px(j) * 39.;
                let bg = self.item(box_at(x, top, w, 34.), Action::EnterValue(field), false);
                self.fill(
                    box_at(x + 9., top + 7., 20., 20.),
                    colour.map(|v| f32::from(v) / 255.),
                );
                self.text(
                    box_at(x + 40., top, w - 45., 34.),
                    &format!("{label}    #{}", s.number(field)),
                    WHITE,
                    bg,
                );
            }
            self.step(
                box_at(x, y + 126., w, 34.),
                &format!("Grain   {:.2} m", m.scale),
                Field::Grain(i),
            );
            self.text(
                box_at(x, y + 170., w, 26.),
                "Shared across linked terrains",
                GOLD,
                PANEL,
            );
        } else {
            self.text(
                box_at(x, y + 49., w, 30.),
                "Built-in material",
                MUTED,
                PANEL,
            );
        }
        self.button(
            box_at(x, h - 54., w, 36.),
            "Back to plant mix",
            Action::Materials,
            true,
        );
    }

    fn regions(&mut self, p: &Patch, row: usize, name: &str, r: Rect) {
        self.fill(r, BAR);
        let Some(shares) = p.shares.get(row) else {
            return;
        };
        let lo = shares.iter().copied().fold(1f32, f32::min);
        let hi = shares.iter().copied().fold(0f32, f32::max);
        let step = ((r.h - 93.).min(r.w - 36.) / 41.).floor();
        let x = r.x + (r.w - step * 41.) * 0.5;
        let y = r.y + (r.h - step * 41.) * 0.5;
        self.text(
            box_at(r.x + 16., r.y + 5., r.w - 32., 30.),
            &format!("Target share   /   {name}   /   {:.0} m across", p.extent),
            WHITE,
            BAR,
        );
        for (i, v) in shares.iter().enumerate() {
            let t = if hi - lo > 0.00001 {
                (v - lo) / (hi - lo)
            } else {
                0.5
            };
            let color = std::array::from_fn(|c| KEY[c] + (MINT[c] - KEY[c]) * t);
            self.fill(
                box_at(
                    x + px(i % 41) * step,
                    y + px(i / 41) * step,
                    step + 0.3,
                    step + 0.3,
                ),
                color,
            );
        }
        for (i, (title, value, c)) in [
            ("Low", lo, KEY),
            ("Centre", shares[840], GOLD),
            ("High", hi, MINT),
        ]
        .into_iter()
        .enumerate()
        {
            let left = r.x + 16. + px(i) * (r.w - 30.) / 3.;
            self.fill(box_at(left, r.y + r.h - 26., 13., 13.), c);
            self.text(
                box_at(left + 20., r.y + r.h - 34., (r.w - 30.) / 3. - 21., 28.),
                &format!("{title}  {:.1}%", value * 100.),
                WHITE,
                BAR,
            );
        }
        self.fill(box_at(x + 20. * step, y + 20. * step, step, step), GOLD);
    }
}
