use super::{Rect, Point, Studio, EditorInput, panel, Action, Slider, EditorKey, Dialog, FLOORS, Edge, Row, Plant, Field};

fn inside(r: Rect, [x, y]: Point) -> bool {
    x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
}
impl Studio {
    pub(super) fn input(
        &mut self,
        p: &EditorInput,
        previous: [bool; 3],
        panel: &panel::Panel,
    ) -> Option<Action> {
        let old = self.cursor;
        self.cursor = [p.x, p.y];
        let hit = self
            .hits
            .iter()
            .rev()
            .find(|(r, _)| inside(*r, self.cursor))
            .map(|(_, a)| *a);
        let mut action = hit.filter(|_| p.buttons[0] && !previous[0]);
        if !p.buttons[0] {
            self.sliding = None;
        }
        if let Some(Action::Slide(slider)) = action {
            self.sliding = Some(slider);
        }
        if let Some(slider) = self.sliding {
            if let Some((r, _)) = self.hits.iter().find(|(_, a)| *a == Action::Slide(slider)) {
                let t = ((p.x - r.x) / r.w).clamp(0., 1.);
                match slider {
                    Slider::Time => self.set_hour((t * 1440.).round().min(1439.) / 60.),
                    Slider::Blend => {
                        let blend = (t * 100.).round() / 100.;
                        if blend.to_bits() != self.edge().blend.to_bits() {
                            self.change_edge(|e| e.blend = blend);
                        }
                    }
                }
            }
            return None;
        }
        for key in &p.keys {
            if *key == EditorKey::Clear {
                action = Some(if self.dialog.is_some() {
                    Action::Cancel
                } else {
                    Action::Back
                });
            }
            if let Some(
                Dialog::Name { text, replace, .. } | Dialog::Numeric { text, replace, .. },
            ) = &mut self.dialog
            {
                match key {
                    EditorKey::Char(c) if !c.is_control() => {
                        if *replace {
                            text.clear();
                            *replace = false;
                        }
                        if text.chars().count() < 42 {
                            text.push(*c);
                        }
                    }
                    EditorKey::Backspace => {
                        if *replace {
                            text.clear();
                            *replace = false;
                        } else {
                            text.pop();
                        }
                    }
                    EditorKey::Enter => action = Some(Action::Accept),
                    EditorKey::Find
                    | EditorKey::Undo
                    | EditorKey::UndoAgent
                    | EditorKey::Redo
                    | EditorKey::Delete
                    | EditorKey::Duplicate
                    | EditorKey::Frame
                    | EditorKey::SelectParent
                    | EditorKey::Clear
                    | EditorKey::Move
                    | EditorKey::Rotate
                    | EditorKey::Scale
                    | EditorKey::Char(_)
                    | EditorKey::Up
                    | EditorKey::Down
                    | EditorKey::Left
                    | EditorKey::Right => {}
                }
            }
        }
        if self.dialog.is_none() {
            if !p.buttons[0] {
                self.drag = false;
            }
            if inside(self.view, self.cursor) && hit.is_none() {
                if !previous[0] && p.buttons[0] {
                    self.drag = true;
                }
                if p.wheel != 0. {
                    self.zoom(p.wheel);
                }
            }
            if self.drag && previous[0] {
                self.orbit.yaw -= (p.x - old[0]) * 0.009;
                self.orbit.pitch = (self.orbit.pitch + (p.y - old[1]) * 0.007)
                    .clamp(-genos_scene::PITCH_LIMIT, -0.055);
                self.pose();
            }
            if p.wheel != 0. {
                if let Some(Action::Change(field, _) | Action::EnterValue(field)) = hit {
                    action = Some(Action::Change(field, p.wheel > 0.));
                }
            }
        }
        let action = action?;
        self.notice.clear();
        if action == Action::Back && self.data != self.original {
            self.dialog = Some(Dialog::Discard);
        } else if matches!(
            action,
            Action::Back | Action::Discard | Action::Save | Action::Place
        ) {
            return Some(action);
        } else if let Err(error) = self.perform(action, p.shift, panel) {
            self.notice = error;
        }
        self.refresh();
        None
    }
    fn zoom(&mut self, steps: f32) {
        self.orbit.distance = (self.orbit.distance * 0.86f32.powf(steps)).clamp(2., 75.);
        self.pose();
    }
    fn select(&mut self, g: Option<usize>, t: usize) {
        if let Some(i) = self.group {
            self.samples[i] = (self.seed, self.density, self.height);
        }
        if let Some(i) = g {
            if i == self.samples.len() {
                self.samples.push((self.seed, self.density, self.height));
            }
            (self.seed, self.density, self.height) = self.samples[i];
        }
        self.litter = None;
        self.edges = false;
        self.materials = false;
        self.regions = false;
        self.edge_target = None;
        self.edge_offset = 0;
        self.group = g;
        self.terrain = t;
        self.row = 0;
        self.plant = 0;
        self.offset[2] = 0;
        self.dirty_preview = true;
    }

    fn accept(&mut self) -> Result<(), String> {
        if let Some(Dialog::Numeric { field, text, .. }) = &self.dialog {
            self.set_number(*field, &text.clone())?;
            self.dialog = None;
            self.dirty_preview = true;
            return Ok(());
        }
        let Some(Dialog::Name {
            group,
            create,
            text,
            ..
        }) = &self.dialog
        else {
            return Ok(());
        };
        let selected = self.selected_terrain();
        if matches!(self.dialog, Some(Dialog::Name { material: true, .. })) {
            self.data.create_material(text, selected)?;
            self.offset[3] = self.data.materials.len() + FLOORS.len() - 1;
            self.dialog = None;
            self.dirty_preview = true;
            return Ok(());
        }
        match (*group, *create) {
            (true, true) => {
                let g = self.data.create_group(text, selected)?;
                self.select(Some(g), selected);
                self.offset[0] = g;
            }
            (false, true) => {
                let t = self.data.create_terrain(text)?;
                self.select(None, t);
                self.offset[1] = t;
            }
            (true, false) => self
                .data
                .rename_group(self.group.ok_or("Select a group")?, text)?,
            (false, false) => self.data.rename_terrain(self.terrain, text)?,
        }
        self.dialog = None;
        self.dirty_preview = true;
        Ok(())
    }

    fn perform(&mut self, a: Action, large: bool, panel: &panel::Panel) -> Result<(), String> {
        match a {
            Action::Regions => self.regions = !self.regions,
            Action::Materials => {
                self.materials = !self.materials;
                self.offset[3] = self
                    .data
                    .materials
                    .iter()
                    .position(|(n, _)| *n == self.data.terrains[self.terrain].ground)
                    .map_or(0, |i| i + FLOORS.len());
            }
            Action::NewMaterial => {
                self.dialog = Some(Dialog::Name {
                    material: true,
                    group: false,
                    create: true,
                    text: String::new(),
                    replace: false,
                });
            }
            Action::New(group) => {
                if group && self.data.terrains.is_empty() {
                    return Err("Create a terrain first".into());
                }
                self.dialog = Some(Dialog::Name {
                    material: false,
                    group,
                    create: true,
                    text: String::new(),
                    replace: false,
                });
            }
            Action::Rename => {
                let text = if let Some(g) = self.group {
                    self.data.groups[g].name.clone()
                } else {
                    self.data.terrains[self.terrain].name.clone()
                };
                self.dialog = Some(Dialog::Name {
                    material: false,
                    group: self.group.is_some(),
                    create: false,
                    text,
                    replace: true,
                });
            }
            Action::EnterValue(field) => {
                self.dialog = Some(Dialog::Numeric {
                    field,
                    text: self.number(field),
                    replace: true,
                });
            }
            Action::Accept => self.accept()?,
            Action::Cancel => self.dialog = None,
            Action::Group(g) => self.select(Some(g), self.data.groups[g].rows[0].terrain),
            Action::Terrain(t) => self.select(None, t),
            Action::EditTerrain => {
                self.offset[1] = self.selected_terrain();
                self.select(None, self.selected_terrain());
            }
            Action::Row(i) => {
                if self.group.is_some() {
                    self.row = i;
                } else {
                    self.plant = i;
                }
            }
            Action::Scroll(4, start) => self.edge_offset = start,
            Action::Scroll(index, start) => self.offset[index] = start,
            Action::Litter(i) => self.litter = i,
            Action::Edges => {
                self.materials = false;
                self.edges = !self.edges;
                self.edge_target = None;
                self.edge_offset = 0;
            }
            Action::Source(next) => {
                let n = self.data.groups[self.group.ok_or("Select a group")?]
                    .rows
                    .len();
                self.row = if next {
                    (self.row + 1) % n
                } else {
                    (self.row + n - 1) % n
                };
                self.edge_target = None;
                self.edge_offset = 0;
                self.offset[2] = self.row;
            }
            Action::Target(index) => self.edge_target = index,
            Action::Pattern(pattern) => self.change_edge(|e| e.pattern = pattern),
            Action::Inherit => {
                let src = self.selected_terrain();
                let t = &mut self.data.terrains[src];
                if let Some(id) = self.edge_target {
                    t.edges.remove(&id);
                } else {
                    t.edge = Edge::default();
                }
                self.repaint_edges();
            }
            Action::GroundOnly => self.ground_only = !self.ground_only,
            Action::ClearPlants => {
                self.data.terrains[self.terrain].clear();
                self.plant = 0;
                self.dirty_preview = true;
            }
            Action::View(i) => self.preset(i),
            Action::Zoom(closer) if self.regions => {
                if let Some(p) = &mut self.patch {
                    p.extent = (p.extent * if closer { 0.5 } else { 2. }).clamp(5., 655_360.);
                    self.dirty_preview = true;
                }
            }
            Action::Zoom(closer) => self.zoom(if closer { 1. } else { -1. }),
            Action::Ground(i) => {
                self.data.terrains[self.terrain].ground = self.data.material_name(i).to_owned();
                self.dirty_preview = true;
            }
            Action::Add => {
                if let Some(g) = self.group {
                    let n = self.data.groups[g].rows.len();
                    if n == 16 {
                        return Err("A group holds up to 16 terrains".into());
                    }
                    if n == self.data.terrains.len() {
                        return Err("Create another terrain first".into());
                    }
                }
                self.offset[3] = 0;
                self.dialog = Some(Dialog::Choose);
            }
            Action::Pick(i) => {
                if let Some(g) = self.group {
                    let rows = &mut self.data.groups[g].rows;
                    self.row = rows.len();
                    rows.push(Row::new(i));
                    self.offset[2] = self.row;
                } else {
                    let id = panel.library[i].clone();
                    let sites = self.data.plant_layer(self.group, self.terrain);
                    if sites && id.starts_with("grass:") {
                        return Err("Choose a shrub or tree for this layer".into());
                    }
                    let scale = if !sites && self.trees.contains(&id) {
                        [7. / self.height, 10. / self.height]
                    } else {
                        [0.85, 1.2]
                    };
                    let t = &mut self.data.terrains[self.terrain];
                    self.plant = t.plants.len();
                    t.add(Plant {
                        id,
                        weight: 1,
                        scale,
                    });
                    self.offset[2] = self.plant;
                }
                self.dialog = None;
                self.dirty_preview = true;
            }
            Action::Duplicate => {
                let t = &mut self.data.terrains[self.terrain];
                t.split();
                let plants = &mut t.plants;
                plants.insert(self.plant + 1, plants[self.plant].clone());
                self.plant += 1;
                self.offset[2] = self.plant;
                self.dirty_preview = true;
            }
            Action::Remove => {
                if let Some(g) = self.group {
                    let rows = &mut self.data.groups[g].rows;
                    if rows.len() == 1 {
                        return Err("Keep at least one terrain".into());
                    }
                    rows.remove(self.row);
                    self.row = self.row.min(rows.len() - 1);
                } else {
                    let t = &mut self.data.terrains[self.terrain];
                    t.remove(self.plant);
                    self.plant = self.plant.min(t.plants.len().saturating_sub(1));
                }
                self.dirty_preview = true;
            }
            Action::Change(field, up) => {
                self.adjust(field, up, large);
                self.dirty_preview = true;
            }
            Action::Back | Action::Discard | Action::Save | Action::Place | Action::Slide(_) => {
                return Err("Unexpected studio action".into())
            }
        }
        Ok(())
    }
    fn adjust(&mut self, field: Field, up: bool, large: bool) {
        let sign = if up { 1. } else { -1. };
        let step = sign * if large { 10. } else { 1. };
        let change = |value: u32, delta: u32| {
            if up {
                value.saturating_add(delta)
            } else {
                value.saturating_sub(delta)
            }
        };
        let weight =
            |value: u32| change(value, if large { (value / 10).max(10) } else { 1 }).max(1);
        match field {
            Field::DebrisWeight(i) => {
                let rule = &mut self.data.litter[self.litter.unwrap_or_default()];
                rule.set_weight(i, weight(rule.weight(i)));
            }
            Field::Litter(i) => {
                let rule = &mut self.data.litter[self.litter.unwrap_or_default()];
                let (lo, hi, delta) = rule.limits(i);
                rule.values[i] = (rule.values[i] + f64::from(step)*delta).clamp(lo,hi);
            }
            Field::Grain(i) => {
                let m = &mut self.data.materials[i].1;
                m.scale = (m.scale + step * 0.05).clamp(0.05, 100.);
            }
            Field::Colour(..) => {}
            Field::Seed => self.seed = change(self.seed, if large { 10 } else { 1 }),
            Field::Density => {
                self.density = change(self.density, if large { 10 } else { 1 }).clamp(1, 225);
            }
            Field::Height => self.height = (self.height + step * 0.05).clamp(0.05, 30.),
            Field::Coverage(kind) => {
                let t = &mut self.data.terrains[self.terrain];
                t.set_density(
                    kind,
                    (t.density(kind) + f64::from(step) * 0.01).clamp(0., 1.),
                );
            }
            Field::Variance | Field::Region => {
                if let Some(g) = self.group {
                    let row = &mut self.data.groups[g].rows[self.row];
                    if field == Field::Variance {
                        row.variance =
                            ((row.variance * 100.).round() + step * 5.).clamp(0., 100.) / 100.;
                    } else {
                        row.region = (row.region + step * 10.).clamp(1., 100_000.);
                    }
                }
            }
            Field::Weight => {
                let target = if let Some(g) = self.group {
                    &mut self.data.groups[g].rows[self.row].weight
                } else {
                    let terrain = &mut self.data.terrains[self.terrain];
                    terrain.split();
                    &mut terrain.plants[self.plant].weight
                };
                *target = weight(*target);
            }
            Field::Min | Field::Max => {
                if let Some(g) = self.group {
                    let r = &mut self.data.groups[g].rows[self.row];
                    if field == Field::Min {
                        r.clump[0] = (r.clump[0] + step * 0.5).clamp(1., r.clump[1]);
                    } else {
                        r.clump[1] = (r.clump[1] + step * 0.5).clamp(r.clump[0], 10000.);
                    }
                } else {
                    let p = &mut self.data.terrains[self.terrain].plants[self.plant];
                    if field == Field::Min {
                        p.scale[0] =
                            (p.scale[0] + step * 0.1).clamp(0.01f32.min(p.scale[1]), p.scale[1]);
                    } else {
                        p.scale[1] =
                            (p.scale[1] + step * 0.1).clamp(p.scale[0], p.scale[0].max(100.));
                    }
                }
            }
        }
    }
}

impl Studio {
    pub(super) fn number(&self, field: Field) -> String {
        match field {
            Field::DebrisWeight(i) => self.data.litter[self.litter.unwrap_or_default()].weight(i).to_string(),
            Field::Litter(i) => self.data.litter[self.litter.unwrap_or_default()].values[i].to_string(),
            Field::Grain(i) => format!("{:.2}", self.data.materials[i].1.scale),
            Field::Colour(i, light) => {
                let m = &self.data.materials[i].1;
                let [r, g, b] = if light { m.high } else { m.low };
                format!("{r:02X}{g:02X}{b:02X}")
            }
            Field::Variance | Field::Region => {
                let Some(g) = self.group else {
                    return String::new();
                };
                let row = &self.data.groups[g].rows[self.row];
                if field == Field::Variance {
                    format!("{:.2}", row.variance * 100.)
                } else {
                    row.region.to_string()
                }
            }
            Field::Seed => self.seed.to_string(),
            Field::Density => self.density.to_string(),
            Field::Height => format!("{:.3}", self.height),
            Field::Coverage(kind) => format!(
                "{:.1}",
                self.data.terrains[self.terrain].density(kind) * 100.
            ),
            Field::Weight | Field::Min | Field::Max => {
                let (weight, range) = if let Some(g) = self.group {
                    let r = &self.data.groups[g].rows[self.row];
                    (r.weight, r.clump)
                } else {
                    let p = &self.data.terrains[self.terrain].plants[self.plant];
                    (p.weight, p.scale)
                };
                if field == Field::Weight {
                    weight.to_string()
                } else {
                    range[usize::from(field == Field::Max)].to_string()
                }
            }
        }
    }
    fn set_number(&mut self, field: Field, text: &str) -> Result<(), String> {
        let unsigned = |low, high| {
            text.parse::<u32>()
                .ok()
                .filter(|v| (low..=high).contains(v))
                .ok_or_else(|| format!("Enter a whole number from {low} to {high}"))
        };
        let real = |low: f32, high: f32| {
            text.parse::<f32>()
                .ok()
                .filter(|v| (low..=high).contains(v))
                .ok_or_else(|| format!("Enter a value from {low} to {high}"))
        };
        match field {
            Field::DebrisWeight(i) => self.data.litter[self.litter.ok_or("Select a litter source")?]
                .set_weight(i, unsigned(1, u32::MAX)?),
            Field::Litter(i) => {
                let rule = &mut self.data.litter[self.litter.ok_or("Select a litter source")?];
                let (lo,hi,_) = rule.limits(i);
                rule.values[i] = text.parse::<f64>().ok().filter(|v| (lo..=hi).contains(v)
                      && (!matches!(i,1|2) || v.fract()==0.))
                    .ok_or_else(||format!("Use {lo} to {hi} and whole piece counts"))?;
            }
            Field::Grain(i) => self.data.materials[i].1.scale = real(0.05, 100.)?,
            Field::Colour(i, light) => {
                let hex = text.trim().trim_start_matches('#');
                if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err("Use six hex digits, like C1A780".into());
                }
                let [_, r, g, b] = u32::from_str_radix(hex, 16)
                    .map_err(|_| "Invalid colour")?
                    .to_be_bytes();
                let m = &mut self.data.materials[i].1;
                if light {
                    m.high = [r, g, b];
                } else {
                    m.low = [r, g, b];
                }
            }
            Field::Variance => {
                self.data.groups[self.group.ok_or("Select a group")?].rows[self.row].variance =
                    real(0., 100.)? / 100.;
            }
            Field::Region => {
                self.data.groups[self.group.ok_or("Select a group")?].rows[self.row].region =
                    real(1., 100_000.)?;
            }
            Field::Seed => self.seed = unsigned(0, u32::MAX)?,
            Field::Density => self.density = unsigned(1, 225)?,
            Field::Height => self.height = real(0.05, 30.)?,
            Field::Coverage(kind) => self.data.terrains[self.terrain]
                .set_density(kind, f64::from(real(0., 100.)?) / 100.),
            Field::Weight => {
                let value = unsigned(1, u32::MAX)?;
                if let Some(g) = self.group {
                    self.data.groups[g].rows[self.row].weight = value;
                } else {
                    let t = &mut self.data.terrains[self.terrain];
                    t.split();
                    t.plants[self.plant].weight = value;
                }
            }
            Field::Min | Field::Max => {
                let (range, lo, hi) = if let Some(g) = self.group {
                    (&mut self.data.groups[g].rows[self.row].clump, 1., 10000.)
                } else {
                    (
                        &mut self.data.terrains[self.terrain].plants[self.plant].scale,
                        0.01,
                        100.,
                    )
                };
                if field == Field::Min {
                    range[0] = real(lo, range[1])?;
                } else {
                    range[1] = real(range[0], hi)?;
                }
            }
        }
        Ok(())
    }
}
