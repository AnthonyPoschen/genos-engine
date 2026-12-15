//! Color editing inside a workspace submenu. Each gesture shares the preview
//! and undo path used by light sliders.
use super::super::{color_value, FieldValue, SceneHandle};
use super::picker::{Picker, Track};
use super::Editor;
use genos_json::{object, string, Value};

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub handle: SceneHandle,
    pub picker: Picker,
    expected: FieldValue,
    brightness: f64,
    pub drag: Option<Track>,
}

impl Palette {
    pub fn current(&self, editor: &Editor) -> bool {
        editor.selection == Some(self.handle)
            && color_value(&editor.scene, self.handle) == Some(self.expected)
    }
}

impl Editor {
    pub(super) fn light_picker(&self, h: SceneHandle) -> Option<Picker> {
        let rgb = self.light_rgb(h).ok()?;
        Some(Picker::new(self.inspector_light(h).picker_color(rgb)))
    }

    fn current_palette(&self) -> Option<Palette> {
        self.workspace
            .submenu
            .as_ref()?
            .palette
            .filter(|p| p.current(self))
    }

    pub(super) fn palette_json(&self) -> Value {
        self.current_palette().map_or(Value::Null, |p| {
            object([
                (
                    "id",
                    string(format!("{}:{}", p.handle.index(), p.handle.generation())),
                ),
                ("hex", string(p.picker.hex())),
                ("dragging", genos_json::bool(p.drag.is_some())),
            ])
        })
    }

    pub(super) fn open_palette(&self, h: SceneHandle) -> Result<Palette, String> {
        Ok(Palette {
            handle: h,
            picker: self.light_picker(h).ok_or("No color on this light")?,
            expected: color_value(&self.scene, h).ok_or("Light is unavailable")?,
            brightness: self.inspector_light(h).sliders[0].value,
            drag: None,
        })
    }

    pub(super) fn begin_pick(
        &mut self,
        h: SceneHandle,
        track: Track,
        x: f32,
        y: f32,
    ) -> Result<(), String> {
        let Some(p) = self.current_palette().filter(|p| p.handle == h) else {
            return Ok(());
        };
        self.begin_light_gesture(h, self.inspector_light(h))?;
        self.update_pick(p, track, x, y, true)
    }

    pub(super) fn update_pick(
        &mut self,
        mut palette: Palette,
        track: Track,
        x: f32,
        y: f32,
        down: bool,
    ) -> Result<(), String> {
        let h = palette.handle;
        palette.picker = track.at(x, y);
        if let Err(error) = self.preview_color(h, palette.picker.rgb(), palette.brightness) {
            self.workspace.submenu = None;
            self.finish_tool(false)?;
            return Err(error);
        }
        if !down {
            self.finish_inspector_light(h)?;
        }
        palette.expected = color_value(&self.scene, h).ok_or("Light is unavailable")?;
        palette.drag = down.then_some(track);
        if let Some(menu) = &mut self.workspace.submenu {
            menu.palette = Some(palette);
        }
        Ok(())
    }
}
