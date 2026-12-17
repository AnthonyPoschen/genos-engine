use super::{Options, Trial, WindSea};
use genos_input::{character_controller, ActionMap, InputCode, InputSystem};
use genos_math::{f32_from_f64, Vec3};
use genos_render::ScreenRect;
use genos_scene::water::WaterAppearance;
use genos_ui::{button_panel, Action, PanelButton, PanelRow, PanelSlider, Pointer, State};
use genos_window::{FocusGate, Frame, Window};

const SCENES: [&str; 3] = ["river", "lake", "ocean"];
const VIEWS: [&str; 7] = ["follow", "open", "deck", "under", "dive", "bed", "surface"];
const RESET: u32 = 10;
const PAUSE: u32 = 11;
const VIEW: u32 = 12;
const WAKE: u32 = 13;
const MASS: u32 = 14;
const OFFSET: u32 = 15;
const POWER: u32 = 16;
const LOOP: u32 = 17;
const FOAM: u32 = 18;
const RED: u32 = 19;
const GREEN: u32 = 20;
const BLUE: u32 = 21;
const CLARITY: u32 = 22;
const RESTORE: u32 = 23;
const REFLECT: u32 = 24;
const CAUSTICS: u32 = 25;
const SCENE_WAVES: u32 = 26;
const CALM: u32 = 27;
const CHOP: u32 = 28;
const ROUGH: u32 = 29;
const WIND: u32 = 30;
const HEADING: u32 = 31;
const FETCH: u32 = 32;
const EYE: u32 = 33;
const SEAS: [(u32, &str, f32, f32); 3] = [
    (CALM, "Calm", 0.0, 5000.0),
    (CHOP, "Chop", 9.0, 2500.0),
    (ROUGH, "Rough", 19.0, 6500.0),
];

pub(super) struct Controls {
    state: State,
    focus: FocusGate,
    input: InputSystem,
    movement: ActionMap,
    pointer: Pointer,
    pub paused: bool,
    hidden: bool,
    repeat: bool,
    // The trial has one region per scene. Keep tweaks when switching views or loads.
    looks: [Option<WaterAppearance>; SCENES.len()],
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            state: State::default(),
            focus: FocusGate::default(),
            input: InputSystem::new(),
            movement: character_controller(),
            pointer: Pointer::default(),
            paused: false,
            hidden: false,
            repeat: false,
            looks: [None; SCENES.len()],
        }
    }
}

impl Controls {
    pub fn read(&mut self, window: &Window, frame: &Frame) {
        let gated = self.focus.gate(frame);
        self.input.begin_frame();
        window.write_devices(&mut self.input, &gated);
        self.pointer = Pointer {
            x: frame.pointer_x,
            y: frame.pointer_y,
            down: gated.mouse_left || gated.capture_click,
            wheel_y: gated.wheel_y,
            ..Pointer::default()
        };
    }

    pub fn forces(&self, options: &Options) -> (f32, f32) {
        let axis = self.movement.axis_2d(&self.input, "move");
        (
            (options.thrust + axis.y * 6500.0).clamp(-10_000.0, 10_000.0),
            (options.turn + axis.x * 900.0).clamp(-2_000.0, 2_000.0),
        )
    }

    pub fn override_look(&self, options: &Options) -> Option<WaterAppearance> {
        self.looks[scene_index(options)]
    }

    pub fn repeat(&self) -> bool {
        self.repeat
    }

    pub fn appearance(&self, trial: &Trial, options: &Options) -> WaterAppearance {
        self.override_look(options)
            .or_else(|| trial.scene.water.appearance(0))
            .unwrap_or_default()
    }

    pub fn panel(
        &mut self,
        trial: &Trial,
        options: &mut Options,
        frame: &Frame,
        overlay: &mut Vec<ScreenRect>,
    ) -> bool {
        let mut restart = self.keys(options);
        if !self.hidden {
            let viewport = [frame.width, frame.height].map(|n| f32_from_f64(f64::from(n)));
            let ui = self.layout(trial, options, viewport);
            overlay.extend(ui.paints.into_iter().map(|p| ScreenRect {
                x: p.x,
                y: p.y,
                w: p.w,
                h: p.h,
                color: p.color,
            }));
            for action in ui.actions {
                restart |= self.apply(trial, options, action);
            }
        }
        restart
    }

    fn keys(&mut self, options: &mut Options) -> bool {
        let keyboard = &self.input.keyboard;
        self.hidden ^= keyboard.pressed(InputCode::key_f1);
        self.paused ^= keyboard.pressed(InputCode::key_p);
        if keyboard.pressed(InputCode::key_v) {
            cycle_view(options);
        }
        for (key, scene) in [InputCode::key_1, InputCode::key_2, InputCode::key_3]
            .into_iter()
            .zip(SCENES)
        {
            if keyboard.pressed(key) {
                options.scene = scene.into();
                return true;
            }
        }
        keyboard.pressed(InputCode::key_r)
    }

    fn apply(&mut self, trial: &Trial, options: &mut Options, action: Action) -> bool {
        if let Action::Press(id) = action {
            match id {
                0..=2 => {
                    options.scene = SCENES[usize::try_from(id).unwrap_or_default()].into();
                    return true;
                }
                RESET => return true,
                SCENE_WAVES | CALM | CHOP | ROUGH => {
                    options.wind = SEAS
                        .iter()
                        .find(|s| s.0 == id)
                        .map(|&(_, _, speed, fetch)| WindSea {
                            speed,
                            heading_degrees: options.wind.map_or(180.0, |w| w.heading_degrees),
                            fetch,
                        });
                    return true;
                }
                CAUSTICS => options.effects.caustics = !options.effects.caustics,
                REFLECT => options.effects.reflections = !options.effects.reflections,
                RESTORE => self.looks[scene_index(options)] = None,
                PAUSE => self.paused = !self.paused,
                VIEW => cycle_view(options),
                FOAM => options.crest_foam = !options.crest_foam,
                WAKE => options.wake = !options.wake,
                LOOP => self.repeat = !self.repeat,
                _ => {}
            }
        }
        if let Action::Slide { id, value } = action {
            let value = f32_from_f64(value);
            match id {
                MASS => options.cargo = value,
                OFFSET => options.offset = value,
                POWER => options.thrust = value,
                EYE => options.eye_height = value,
                WIND | HEADING | FETCH => {
                    if let Some(wind) = &mut options.wind {
                        match id {
                            WIND => wind.speed = value,
                            HEADING => wind.heading_degrees = value,
                            _ => wind.fetch = value,
                        }
                        return true;
                    }
                }
                RED | GREEN | BLUE | CLARITY => {
                    let mut look = self.appearance(trial, options);
                    match id {
                        RED => look.color[0] = value,
                        GREEN => look.color[1] = value,
                        BLUE => look.color[2] = value,
                        _ => look.clarity = value.clamp(0.05, 20.0),
                    }
                    self.looks[scene_index(options)] = Some(look);
                }
                _ => {}
            }
            return id == MASS || id == OFFSET;
        }
        false
    }

    fn layout(&mut self, trial: &Trial, options: &Options, viewport: [f32; 2]) -> genos_ui::Frame {
        let physics = &trial.camera.physics;
        let hull = &physics.bodies[trial.hull];
        let speed = hull.velocity.x.hypot(hull.velocity.z);
        let up = hull.orientation.rotate(Vec3::Y);
        let heel = (-hull.orientation.rotate(Vec3::Z).y)
            .atan2(up.y)
            .to_degrees();
        let volume = physics
            .water_load(trial.hull)
            .map_or(0.0, |load| load.volume_m3);
        let mut water = row("");
        water.buttons = (0..)
            .zip(SCENES)
            .map(|(id, name)| button(id, name, options.scene == name))
            .collect();
        if options.steps.is_none() {
            water.buttons.push(button(LOOP, "Loop", self.repeat));
        }
        let mut run = row("");
        run.buttons = vec![
            button(RESET, "Reset", false),
            button(
                PAUSE,
                if self.paused { "Run" } else { "Pause" },
                self.paused,
            ),
            button(VIEW, "View", false),
            button(WAKE, "Wake", options.wake),
        ];
        if options.scene == "ocean" {
            run.buttons.push(button(FOAM, "Foam", options.crest_foam));
        }
        let [power, mass, offset] = boat_controls(options);
        let hint = match options.scene.as_str() {
            "lake" => "Compare heel with no load.",
            "river" => "Drift beneath the road.",
            _ => "Watch pitch at the posts.",
        };
        let look = self.appearance(trial, options);
        let mut optics = row("");
        optics.buttons.push(button(RESTORE, "Restore", false));
        optics
            .buttons
            .push(button(REFLECT, "Reflect", options.effects.reflections));
        optics
            .buttons
            .push(button(CAUSTICS, "Caustics", options.effects.caustics));
        let mut rows = vec![
            water,
            run,
            row(&format!("{speed:.1} m/s   {volume:.2} m3   {heel:+.1} deg")),
            power,
            row(if options.scene == "ocean" {
                "Load and wind restart"
            } else {
                "Load changes restart"
            }),
            mass,
            offset,
        ];
        if options.scene == "ocean" {
            sea_controls(&mut rows, options.wind);
        }
        if options.view == "surface" {
            rows.push(eye_height(options.eye_height));
        }
        rows.extend([
            optics,
            tint(RED, "Red", look.color[0]),
            tint(GREEN, "Green", look.color[1]),
            tint(BLUE, "Blue", look.color[2]),
            tint(CLARITY, "Clarity", look.clarity),
            row(hint),
            row("W/S drive   A/D steer"),
            row("F1 hide   V view   R reset"),
        ]);
        button_panel(
            &mut self.state,
            "Boat trial",
            &rows,
            viewport,
            &trial.camera,
            self.pointer,
        )
    }
}

fn eye_height(height: f32) -> PanelRow {
    let mut eye = row("Eye");
    eye.slider = Some(PanelSlider::range(
        EYE,
        f64::from(height),
        -1.5,
        1.5,
        0.01,
        format!("{height:+.2} m"),
    ));
    eye
}

fn boat_controls(options: &Options) -> [PanelRow; 3] {
    let mut power = row("Thrust");
    power.slider = Some(PanelSlider::range(
        POWER,
        f64::from(options.thrust),
        -10000.0,
        10000.0,
        250.0,
        format!("{:.0} N", options.thrust),
    ));
    let mut mass = row("Load");
    mass.slider = Some(PanelSlider::range(
        MASS,
        f64::from(options.cargo),
        0.0,
        f64::from(options.cargo.max(1000.0)),
        25.0,
        format!("{:.0} kg", options.cargo),
    ));
    let mut offset = row("Offset");
    offset.slider = Some(PanelSlider::range(
        OFFSET,
        f64::from(options.offset),
        -0.75,
        0.75,
        0.05,
        format!("{:+.2} m", options.offset),
    ));
    [power, mass, offset]
}

fn sea_controls(rows: &mut Vec<PanelRow>, wind: Option<WindSea>) {
    let mut presets = row("");
    presets
        .buttons
        .push(button(SCENE_WAVES, "Scene", wind.is_none()));
    for (id, name, speed, fetch) in SEAS {
        let active =
            wind.is_some_and(|w| (w.speed - speed).abs() < 0.01 && (w.fetch - fetch).abs() < 0.01);
        presets.buttons.push(button(id, name, active));
    }
    rows.push(presets);
    if let Some(wind) = wind {
        for (id, label, value, min, max, step, unit) in [
            (WIND, "Wind", wind.speed, 0.0, 40.0, 1.0, "m/s"),
            (
                HEADING,
                "Heading",
                wind.heading_degrees,
                0.0,
                360.0,
                5.0,
                "deg",
            ),
            (
                FETCH,
                "Fetch",
                wind.fetch,
                f64::from(wind.fetch.min(250.0)),
                f64::from(wind.fetch.max(20_000.0)),
                250.0,
                "m",
            ),
        ] {
            let mut control = row(label);
            control.slider = Some(PanelSlider::range(
                id,
                f64::from(value),
                min,
                max,
                step,
                format!("{value:.0} {unit}"),
            ));
            rows.push(control);
        }
    }
}

fn scene_index(options: &Options) -> usize {
    SCENES
        .iter()
        .position(|name| *name == options.scene)
        .unwrap_or_default()
}

fn tint(id: u32, label: &str, value: f32) -> PanelRow {
    let mut control = row(&format!("{label:<7}"));
    let (min, max, step) = if id == CLARITY {
        (0.05, f64::from(value.max(3.0)), 0.05)
    } else {
        (0.0, 1.0, 0.01)
    };
    control.slider = Some(PanelSlider::range(
        id,
        f64::from(value),
        min,
        max,
        step,
        format!("{value:.2}"),
    ));
    control
}

fn row(label: &str) -> PanelRow {
    PanelRow {
        label: label.into(),
        buttons: Vec::new(),
        slider: None,
        dropdown: None,
        checks: Vec::new(),
    }
}

fn button(id: u32, text: &str, selected: bool) -> PanelButton {
    PanelButton {
        id,
        text: text.into(),
        selected,
    }
}

fn cycle_view(options: &mut Options) {
    let index = VIEWS
        .iter()
        .position(|&name| name == options.view)
        .unwrap_or_default();
    options.view = VIEWS[(index + 1) % VIEWS.len()].into();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drive_and_restart_on_a_different_surface() -> Result<(), String> {
        let mut controls = Controls::default();
        let mut options = Options::default();
        let mut trial = Trial::new(&options)?;
        controls.input.begin_frame();
        controls.input.set_key(InputCode::key_w, true);
        controls.input.set_key(InputCode::key_d, true);
        let (power, turn) = controls.forces(&options);
        for _ in 0..90 {
            trial.tick(power, turn);
        }
        let hull = &trial.camera.physics.bodies[trial.hull];
        assert!(hull.position.x > -4.0 && hull.orientation.rotate(Vec3::X).z > 0.1);
        controls.input.begin_frame();
        controls.input.set_key(InputCode::key_2, true);
        assert!(controls.keys(&mut options));
        let fresh = Trial::new(&options)?;
        assert_eq!(fresh.ticks, 0);
        assert_eq!(options.scene, "lake");
        assert_ne!(fresh.scene.water, trial.scene.water);
        controls.input.begin_frame();
        controls.input.set_key(InputCode::key_p, true);
        controls.input.set_key(InputCode::key_v, true);
        assert!(!controls.keys(&mut options));
        assert!(controls.paused && options.view == "open");
        Ok(())
    }

    #[test]
    fn the_dive_view_starts_in_the_water_on_all_three_scenes() -> Result<(), String> {
        let mut options = Options {
            view: "under".into(),
            ..Options::default()
        };
        cycle_view(&mut options);
        assert_eq!(options.view, "dive");
        for scene in SCENES {
            options.scene = scene.into();
            let trial = Trial::new(&options)?;
            let eye = trial.camera.position;
            let point = genos_scene::water::WidePos::new(eye.x.into(), eye.y.into(), eye.z.into());
            let water = trial.scene.water.sample(point, 0.0).ok_or("dry camera")?;
            assert!(water.immersion > 0.0 && water.immersion < water.depth);
        }
        Ok(())
    }

    #[test]
    fn colour_controls_are_local_to_the_selected_scene() -> Result<(), String> {
        let mut controls = Controls::default();
        let mut options = Options::default();
        let river = Trial::new(&options)?;
        let default = controls.appearance(&river, &options);
        for (id, value) in [(BLUE, 0.83), (CLARITY, 1.85)] {
            assert!(!controls.apply(&river, &mut options, Action::Slide { id, value }));
        }
        let changed = controls.appearance(&river, &options);
        assert!((changed.color[2] - 0.83).abs() < 1e-5);
        assert!((changed.clarity - 1.85).abs() < 1e-5);
        options.scene = "lake".into();
        let lake = Trial::new(&options)?;
        assert_eq!(
            Some(controls.appearance(&lake, &options)),
            lake.scene.water.appearance(0)
        );
        options.scene = "river".into();
        assert_eq!(controls.appearance(&river, &options), changed);
        assert!(!controls.apply(&river, &mut options, Action::Press(RESTORE)));
        assert_eq!(controls.appearance(&river, &options), default);
        Ok(())
    }

    #[test]
    fn switching_seas_changes_the_hull_motion_and_scene_restores_the_authored_waves(
    ) -> Result<(), String> {
        let mut controls = Controls::default();
        let mut options = Options {
            scene: "ocean".into(),
            cargo: 0.0,
            ..Options::default()
        };
        let original = Trial::new(&options)?;
        let mut measure = |id, direction| -> Result<(f32, f32), String> {
            assert!(controls.apply(&original, &mut options, Action::Press(id)));
            assert!(controls.apply(
                &original,
                &mut options,
                Action::Slide {
                    id: HEADING,
                    value: direction
                }
            ));
            let mut trial = Trial::new(&options)?;
            let mut pitch = 0.0_f32;
            let mut roll = 0.0_f32;
            for tick in 0..600 {
                trial.tick(0.0, 0.0);
                if tick >= 120 {
                    let pose = trial.camera.physics.bodies[trial.hull].orientation;
                    pitch = pitch.max(pose.rotate(Vec3::X).y.abs());
                    roll = roll.max(pose.rotate(Vec3::Z).y.abs());
                    assert!(pose.rotate(Vec3::Y).y > 0.7);
                }
            }
            Ok((pitch.asin().to_degrees(), roll.asin().to_degrees()))
        };
        let still = measure(CALM, 180.0)?;
        let head = measure(ROUGH, 180.0)?;
        let beam = measure(ROUGH, 90.0)?;
        eprintln!("peak pitch and roll in degrees, calm {still:?}, head {head:?}, beam {beam:?}");
        assert!(still.0 < 0.1 && still.1 < 0.1);
        assert!(head.0 > 3.0 && head.0 > beam.0);
        assert!(beam.1 > 3.0 && beam.1 > head.1);
        assert!(controls.apply(&original, &mut options, Action::Press(SCENE_WAVES)));
        assert_eq!(Trial::new(&options)?.scene.water, original.scene.water);
        Ok(())
    }

    #[test]
    fn toggle_surface_effects_during_an_ocean_run_without_restarting() -> Result<(), String> {
        let mut controls = Controls::default();
        let mut options = Options {
            scene: "ocean".into(),
            ..Options::default()
        };
        let trial = Trial::new(&options)?;
        let ui = controls.layout(&trial, &options, [1152.0, 648.0]);
        assert!(!options.crest_foam);
        assert!(options.effects.reflections && options.effects.caustics);
        for id in [FOAM, REFLECT, CAUSTICS] {
            assert!(ui.shown.iter().any(|s| s.id == id));
            assert!(!controls.apply(&trial, &mut options, Action::Press(id)));
        }
        assert!(options.crest_foam);
        assert!(!options.effects.reflections);
        assert!(!options.effects.caustics);
        Ok(())
    }

    #[test]
    fn clicking_a_scene_and_dragging_the_load_changes_flotation() -> Result<(), String> {
        let mut controls = Controls::default();
        let mut options = Options::default();
        let trial = Trial::new(&options)?;
        let viewport = [1152.0, 648.0];
        for (id, fraction) in [(1, 0.5), (MASS, 0.77)] {
            controls.pointer = Pointer::default();
            let ui = controls.layout(&trial, &options, viewport);
            let rect = ui
                .shown
                .iter()
                .find(|s| s.id == id)
                .ok_or("missing control")?
                .rect;
            controls.pointer = Pointer {
                x: rect.x + rect.w * fraction,
                y: rect.y + rect.h * 0.5,
                down: true,
                ..Pointer::default()
            };
            let click = controls.layout(&trial, &options, viewport);
            assert!(
                click.actions.into_iter().any(|action| controls.apply(
                    &trial,
                    &mut options,
                    action
                )),
                "control {id}"
            );
        }
        assert_eq!(options.scene, "lake");
        assert!(options.cargo > 500.0);
        options.offset = 0.0;
        let mut loaded = Trial::new(&options)?;
        for _ in 0..300 {
            loaded.tick(0.0, 0.0);
        }
        let load = loaded
            .camera
            .physics
            .water_load(loaded.hull)
            .ok_or("missing water load")?;
        assert!((load.volume_m3 - (2.0 + options.cargo / 1000.0)).abs() < 0.01);
        Ok(())
    }
}
