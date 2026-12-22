use std::collections::BTreeMap;

use genos_debug::Tools;
use genos_scene::FpsCounterSettings;
use genos_ui::{PanelCheck, PanelRow};

use super::{LiveScene, MenuLine};
use crate::{
    menu_layout::parse_menu_layout, setting_piece, Piece, ID_CONE_RESET, ID_FPS, ID_HDR_BLOOM,
    ID_LIGHT_GIZMOS,
};

#[derive(Default)]
pub(super) struct Registry(BTreeMap<String, (MenuLine, Part)>);

enum Part {
    Row,
    Check(u32),
    Slider,
}

impl Registry {
    pub(super) fn new(editor: &[MenuLine]) -> Result<Self, String> {
        let full = parse_menu_layout(include_str!("../../menu.txt"))?;
        let mut bindings = BTreeMap::new();
        for line in editor.iter().chain(&full) {
            let mut add = |key: &str, part| {
                bindings
                    .entry(key.to_owned())
                    .or_insert_with(|| (line.clone(), part));
            };
            match line.setting.as_str() {
                name if name.starts_with("scope_") => {}
                "enabled" if line.tab.as_deref() == Some("Reflections") => {
                    add("reflections_enabled", Part::Row);
                }
                "enabled" => add("fog_on", Part::Row),
                "water" => add("reflection_water", Part::Row),
                "hdr_bloom" => {
                    add("bloom", Part::Check(ID_HDR_BLOOM));
                    add("hdr_bloom_intensity", Part::Slider);
                }
                "fps" => {
                    add("fps_enabled", Part::Check(ID_FPS));
                    add("light_gizmos", Part::Check(ID_LIGHT_GIZMOS));
                    add("fps_rate_hz", Part::Slider);
                }
                name => add(name, Part::Row),
            }
        }
        Ok(Self(bindings))
    }
}

impl LiveScene {
    /// One current menu value or action per stable key. Pass only the keys in
    /// use for a frame, or `None` for discovery. Send actions to [`Self::apply`].
    #[must_use]
    pub fn ui_bindings(
        &self,
        tools: &Tools,
        requested: Option<&[String]>,
    ) -> Vec<(String, PanelRow)> {
        self.binding_rows(tools, requested)
            .filter_map(|(key, result)| result.ok().map(|row| (key.clone(), row)))
            .collect()
    }

    /// Declared menu targets with no live binding and the reason for each.
    #[must_use]
    pub fn ui_unavailable(&self, tools: &Tools) -> Vec<(String, String)> {
        self.binding_rows(tools, None)
            .filter_map(|(key, result)| result.err().map(|reason| (key.clone(), reason.to_owned())))
            .collect()
    }

    fn binding_rows<'a>(
        &'a self,
        tools: &'a Tools,
        requested: Option<&'a [String]>,
    ) -> impl Iterator<Item = (&'a String, Result<PanelRow, &'static str>)> {
        let fps = self.scene().fps_counter.effective();
        self.bindings
            .0
            .iter()
            .filter(move |(key, _)| requested.is_none_or(|names| names.contains(key)))
            .map(move |(key, (line, part))| (key, self.binding_row(tools, &fps, line, part)))
    }

    fn binding_row(
        &self,
        tools: &Tools,
        fps: &FpsCounterSettings,
        line: &MenuLine,
        part: &Part,
    ) -> Result<PanelRow, &'static str> {
        if self.loading() {
            return Err("Scene is loading");
        }
        let name = line.setting.as_str();
        match name {
            "hdr_save" => return Err("Writes the scene file"),
            name if name.starts_with("mesh_") => return Err("Requires the mesh viewer"),
            name if name.starts_with("limit_") && name != "limit_clamp" => {
                return Err("Requires a skeleton and can write the asset");
            }
            _ => {}
        }
        let piece = setting_piece(&self.app, tools.view_mode(), fps, name, line.tab.as_deref())
            .ok_or("Not available in this scene or build")?;
        let mut row = match piece {
            Piece::Check(check) => check_row(check),
            Piece::Row(row) => row,
        };
        match part {
            Part::Row if name == "scene" => {
                row.dropdown = None;
                self.scene_name().clone_into(&mut row.label);
            }
            Part::Row => {}
            Part::Slider => {
                row.checks.clear();
                if name == "fps" {
                    row.label = "FPS update rate".into();
                }
            }
            Part::Check(id) => {
                let check = row
                    .checks
                    .into_iter()
                    .find(|check| check.id == *id)
                    .ok_or("Checkbox is unavailable")?;
                row = check_row(check);
            }
        }
        if row.buttons.iter().any(|button| button.id != ID_CONE_RESET) {
            return Err("Action is unavailable for binding");
        }
        if row.label.trim().is_empty() {
            return Err("No value to display");
        }
        Ok(row)
    }
}

fn check_row(mut check: PanelCheck) -> PanelRow {
    match check.id {
        ID_FPS => check.text = "Show FPS".into(),
        ID_LIGHT_GIZMOS => check.text = "Light gizmos".into(),
        _ => {}
    }
    PanelRow {
        label: check.text.clone(),
        checks: vec![check],
        buttons: Vec::new(),
        slider: None,
        dropdown: None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use genos_debug::Tools;
    use genos_scene::Camera;
    use genos_ui::Action;

    use super::LiveScene;

    fn open(name: &str) -> Result<LiveScene, String> {
        let out =
            std::env::temp_dir().join(format!("genos-bindings-{name}-{}", std::process::id()));
        let room = genos_scene_lib::parse_str(
            "name scratch\nkind rhai\nrhai examples/stress/scenes/room.rhai\n\
             checkpoint open 0 1.7 8 look 0 1 0\ncheck open mean 8\nreview Check the floor.",
        )?;
        let live = LiveScene::open_catalog(&out, "scratch", vec![room])?;
        std::fs::remove_dir_all(out).map_err(|err| err.to_string())?;
        Ok(live)
    }

    #[test]
    fn discovery_has_one_target_per_control_and_explains_missing_settings() -> Result<(), String> {
        let live = open("discover")?;
        let tools = Tools::new();
        let all = live.ui_bindings(&tools, None);
        let mut ids = BTreeSet::new();
        for (name, row) in &all {
            assert!(!row.label.trim().is_empty(), "{name}");
            let mut targets = row
                .checks
                .iter()
                .map(|c| c.id)
                .chain(row.slider.iter().map(|s| s.id))
                .chain(row.dropdown.iter().map(|d| d.id))
                .chain(row.buttons.iter().map(|b| b.id));
            if let Some(id) = targets.next() {
                assert!(ids.insert(id), "duplicate control {name}");
                assert!(targets.next().is_none(), "combined controls in {name}");
            }
        }
        let active: BTreeMap<_, _> = all.into_iter().collect();
        assert_eq!(active["scene"].label, "scratch");
        assert!(active["scene"].dropdown.is_none());
        assert_eq!(active["review"].label, "Check the floor.");
        assert_eq!(active["lighting_cone_reset"].buttons.len(), 1);
        assert!(active["hdr_exposure_mode"].dropdown.is_some());
        let preset = active["lighting_preset"].slider.as_ref().ok_or("preset")?;
        assert!(preset.steps.iter().any(|step| step.name == "low"));
        assert!(active["density"].slider.is_some());
        assert_eq!(active["light_gizmos"].checks.len(), 1);
        let unavailable: BTreeMap<_, _> = live.ui_unavailable(&tools).into_iter().collect();
        for name in ["sky", "mesh_workspace", "limit_bone", "hdr_save"] {
            assert_ne!(unavailable[name], "");
            assert!(!active.contains_key(name));
        }
        Ok(())
    }

    #[test]
    fn particle_slider_changes_world_space_lighting() -> Result<(), String> {
        let mut live = open("particles")?;
        let mut tools = Tools::new();
        let mut camera = Camera::opening();
        let keys = ["lighting_particle_quality".to_string()];
        for (value, grade) in [(3., "ultra"), (1., "medium"), (2., "high"), (0., "low")] {
            let rows = live.ui_bindings(&tools, Some(&keys));
            let slider = rows[0].1.slider.as_ref().ok_or("particle lighting")?;
            let action = Action::Slide { id: slider.id, value };
            live.apply(&[action], &mut camera, &mut tools, None)?;
            assert_eq!(live.scene().lighting.particle_quality.name(), grade);
            let rows = live.ui_bindings(&tools, Some(&keys));
            let shown = rows[0].1.slider.as_ref().ok_or("particle lighting")?;
            assert!((shown.value - value).abs() < f64::EPSILON);
        }
        Ok(())
    }

    #[test]
    fn selected_bindings_dispatch_to_their_own_settings_and_read_back() -> Result<(), String> {
        let mut live = open("dispatch")?;
        let mut tools = Tools::new();
        let mut camera = Camera::opening();
        let keys = [
            "fog_on",
            "reflections_enabled",
            "water_reflections",
            "crest_foam",
            "bloom",
            "hdr_bloom_intensity",
            "fps_enabled",
            "fps_rate_hz",
            "fps_rate_hz",
            "unknown",
            "hdr_save",
        ]
        .map(str::to_owned);
        let before: BTreeMap<_, _> = live.ui_bindings(&tools, Some(&keys)).into_iter().collect();
        assert_eq!(before.len(), 8);
        let fog = !before["fog_on"].checks[0].on;
        let reflections = before["reflections_enabled"].checks[0].on;
        let water_reflections = &before["water_reflections"].checks[0];
        assert_eq!(water_reflections.text, "Water SSR");
        assert!(water_reflections.on);
        let foam = &before["crest_foam"].checks[0];
        assert_eq!(foam.text, "Crest foam");
        assert!(!foam.on);
        let bloom = !before["bloom"].checks[0].on;
        let fps = !before["fps_enabled"].checks[0].on;
        let actions = [
            Action::Toggle {
                id: water_reflections.id,
                on: false,
            },
            Action::Toggle {
                id: foam.id,
                on: true,
            },
            Action::Toggle {
                id: before["fog_on"].checks[0].id,
                on: fog,
            },
            Action::Toggle {
                id: before["bloom"].checks[0].id,
                on: bloom,
            },
            Action::Slide {
                id: before["hdr_bloom_intensity"]
                    .slider
                    .as_ref()
                    .ok_or("intensity")?
                    .id,
                value: 0.75,
            },
            Action::Toggle {
                id: before["fps_enabled"].checks[0].id,
                on: fps,
            },
            Action::Slide {
                id: before["fps_rate_hz"].slider.as_ref().ok_or("rate")?.id,
                value: 12.0,
            },
        ];
        live.apply(&actions, &mut camera, &mut tools, None)?;
        let scene = live.scene();
        assert_eq!(scene.fog.enabled, fog);
        assert_eq!(scene.reflections.enabled, reflections);
        assert!(scene.reflections.water);
        assert!(!scene.reflections.water_reflections);
        assert!(scene.reflections.crest_foam);
        assert_eq!(scene.hdr.bloom, bloom);
        assert!((scene.hdr.bloom_intensity - 0.75).abs() < f64::EPSILON);
        assert_eq!(scene.fps_counter.enabled, fps);
        assert!((scene.fps_counter.rate_hz - 12.0).abs() < f32::EPSILON);
        let after: BTreeMap<_, _> = live.ui_bindings(&tools, Some(&keys)).into_iter().collect();
        assert_eq!(after["fog_on"].checks[0].on, fog);
        assert!(!after["water_reflections"].checks[0].on);
        assert!(after["crest_foam"].checks[0].on);
        assert_eq!(after["bloom"].checks[0].on, bloom);
        assert_eq!(after["fps_enabled"].checks[0].on, fps);
        let rate = after["fps_rate_hz"].slider.as_ref().ok_or("rate")?;
        assert!((rate.value - 12.0).abs() < f64::EPSILON);
        Ok(())
    }
}
