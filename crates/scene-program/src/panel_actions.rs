//! What a press on the lighting program's menu reaches: the settings, and the
//! menu's own folds, tabs, and hide button.

use std::path::Path;

use genos_debug::Host;
use genos_render::Renderer;
use genos_scene::Camera;
use genos_ui::{Action, State, MENU_DOCK, MENU_HIDE, MENU_SHOW};

use super::{
    jump_camera, round_index, save_menu_folds, save_menu_tab, select, slide, tab_title, toggle,
    App, MenuFold, MenuLine, ID_CONE_RESET, ID_HDR_SAVE, ID_SCENE,
};

/// What a press on the panel reaches besides the app.
pub(crate) struct PanelCtx<'a> {
    pub(crate) ui: &'a State,
    pub(crate) menu_open: &'a mut bool,
    pub(crate) out: &'a Path,
    pub(crate) folds: &'a [MenuFold],
    pub(crate) menu: &'a [MenuLine],
}

/// Apply one slider, choice, toggle, or setting button. Any other action is
/// not a setting and does nothing here.
pub(crate) fn apply_setting(
    action: &Action,
    app: &mut App,
    camera: &mut Camera,
    tools: &mut genos_debug::Tools,
    renderer: Option<&mut Renderer>,
) -> Result<(), String> {
    match *action {
        Action::Slide { id, value } => slide(app, id, value)?,
        Action::Select { id, value } => {
            if let Some(renderer) = renderer {
                select(app, camera, tools, renderer, id, value)?;
            } else if id == ID_SCENE {
                select_scene(app, value, camera, tools)?;
            }
        }
        Action::Toggle { id, on } => toggle(app, id, on)?,
        Action::Press(id) if id == ID_HDR_SAVE => app.save_look_from_menu(),
        Action::Press(id) if id == ID_CONE_RESET => app.reset_cone_from_menu(),
        Action::Press(_)
        | Action::SetLamp { .. }
        | Action::ScaleIntensity(_)
        | Action::SetAntialias(_)
        | Action::ToggleBoxRun => {}
    }
    Ok(())
}

/// Apply what the menu reported: settings, then the menu's own presses.
pub(crate) fn apply_actions(
    actions: &[Action],
    app: &mut App,
    camera: &mut Camera,
    tools: &mut genos_debug::Tools,
    mut renderer: Option<&mut Renderer>,
    panel: &mut PanelCtx<'_>,
) -> Result<(), String> {
    for action in actions {
        apply_setting(action, app, camera, tools, renderer.as_deref_mut())?;
        if let Action::Press(id) = *action {
            if id == MENU_HIDE {
                *panel.menu_open = false;
            } else if id == MENU_SHOW {
                *panel.menu_open = true;
            } else if id == MENU_DOCK {
                let docked = !app.scene().menu.docked;
                app.scene().menu.docked = docked;
            } else if panel.folds.iter().any(|fold| fold.id == id) {
                save_menu_folds(panel.out, panel.ui, panel.folds)?;
            } else if let Some(name) = tab_title(panel.menu, id) {
                save_menu_tab(panel.out, name)?;
            }
        }
    }
    Ok(())
}

/// Switch catalog scene without a renderer (tests).
fn select_scene(
    app: &mut App,
    value: f64,
    camera: &mut Camera,
    tools: &mut genos_debug::Tools,
) -> Result<(), String> {
    let index = round_index(value);
    if index == app.index || index >= app.entries.len() {
        return Ok(());
    }
    let name = app.entries[index].name.clone();
    app.start_load(&name)?;
    tools.drop_scene_edits();
    jump_camera(app, None, camera)
}
