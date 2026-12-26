use super::super::{
    toolbar::{hit, Action},
    Worlds,
};
use super::{Input, InputSystem, Key, Menu, Pixel, Project};
use genos_mcp::ProjectScene;
use std::{fs, path::PathBuf};

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn native_search_and_reopen_keep_the_agents_picture_and_source_intact(
) -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!("genos-private-display-{}", std::process::id()));
    fs::create_dir(&path)?;
    let dir = Folder(path.canonicalize()?);
    fs::create_dir(dir.0.join(".genos"))?;
    fs::write(dir.0.join(".genos/project.toml"), "scene = \"yard.scene\"")?;
    let source="name yard\nkind stress\ncheckpoint open 0 1.7 8 look 0 1 0\ncheck open mean 8\nsolid 1:1 2 0 0 0 2 4\n";
    fs::write(dir.0.join("yard.scene"), source)?;
    let project = Project::discover(&dir.0, true)?;
    let scene = ProjectScene::open_in(&project.root, &project.scene)?;
    let author = scene.connect_as("author".into());
    let other = scene.connect();
    let picture = author.picture(None)?;
    let config = dir.0.join("preferences.conf");
    let mut menu = Menu::new(Some(config.clone()));
    assert!(hit(640., 346., 36.) == Some(Action::Settings));
    assert!(hit(640., 290., 36.) == Some(Action::Cells));
    menu.open();
    let mut keys = InputSystem::new();
    let click = Input {
        keys: &keys,
        at: Pixel::new(338., 165.),
        size: [640., 360.],
        pressed: true,
        down: true,
        wheel: 0.,
    };
    menu.drive(&click, &project, &picture, &author)?;
    assert!(menu.prefs.fps().enabled);
    for key in [Key::key_s, Key::key_k, Key::key_y, Key::key_enter] {
        keys.begin_frame();
        keys.set_key(key, true);
        let input = Input {
            keys: &keys,
            at: Pixel::new(0., 0.),
            size: [640., 360.],
            pressed: false,
            down: false,
            wheel: 0.,
        };
        menu.drive(&input, &project, &picture, &author)?;
        keys.set_key(key, false);
    }
    menu.back();
    assert!(menu.visible());
    menu.back();
    assert!(!menu.visible());
    let restored = Menu::new(Some(config));
    assert!(restored.prefs.fps().enabled);
    let mut author_world = Worlds::default();
    let world = author_world.get(
        &picture,
        &mut picture.camera.clone(),
        Some(&restored.prefs),
        None,
    )?;
    assert!(world.scene.sky.is_none());
    let mut captures = Worlds::default();
    let agent = other.picture(None)?;
    let world = captures.get(&agent, &mut agent.camera.clone(), None, None)?;
    assert!(world.scene.sky.is_some());
    assert!(!world.scene.fps_counter.enabled);
    assert_eq!(agent.revision, 1);
    assert!(!agent.dirty);
    assert_eq!(fs::read_to_string(&project.scene)?, source);
    Ok(())
}

#[test]
fn history_writes_only_the_confirmed_limit_and_finds_agent_edits(
) -> Result<(), Box<dyn std::error::Error>> {
    use genos_mcp::json::{int, object, string};

    let path = std::env::temp_dir().join(format!("genos-history-menu-{}", std::process::id()));
    fs::create_dir(&path)?;
    let dir = Folder(path.canonicalize()?);
    fs::create_dir(dir.0.join(".genos"))?;
    fs::write(dir.0.join(".genos/project.toml"), "scene = \"yard.scene\"")?;
    fs::write(
        dir.0.join("yard.scene"),
        "name yard\nkind stress\ncheckpoint open 0 1.7 8 look 0 1 0\ncheck open mean 8\nsolid 1:1 2 0 0 0 2 4\n",
    )?;
    let project = Project::discover(&dir.0, true)?;
    let scene = ProjectScene::open_in(&project.root, &project.scene)?;
    let author = scene.connect_as("author".into());
    let agent = scene.connect_as("0123456789abcdef0123456789abcdef".into());
    agent.execute(
        "set_object",
        &object([
            ("handle", string("solid:1")),
            ("expected_revision", int(1)),
            ("size", int(3)),
        ]),
    )?;
    let picture = author.picture(None)?;
    let prefs = dir.0.join("preferences.conf");
    let mut menu = Menu::new(Some(prefs.clone()));
    menu.open();
    let mut keys = InputSystem::new();
    let mut drive = |menu: &mut Menu, key: Option<Key>, click: Option<f32>, wheel| {
        keys.begin_frame();
        if let Some(code) = key {
            keys.set_key(code, true);
        }
        let input = Input {
            keys: &keys,
            at: Pixel::new(150., click.unwrap_or(170.)),
            size: [640., 400.],
            pressed: click.is_some(),
            down: false,
            wheel,
        };
        let result = menu.drive(&input, &project, &picture, &author);
        if let Some(code) = key {
            keys.set_key(code, false);
        }
        result
    };
    drive(&mut menu, None, Some(346.), 0.)?;
    drive(&mut menu, None, Some(310.), 0.)?;
    for code in [Key::key_down, Key::key_down, Key::key_down, Key::key_enter] {
        drive(&mut menu, Some(code), None, 0.)?;
    }
    for code in [
        Key::key_6,
        Key::key_5,
        Key::key_5,
        Key::key_3,
        Key::key_7,
        Key::key_enter,
    ] {
        drive(&mut menu, Some(code), None, 0.)?;
    }
    let file = dir.0.join(".genos/history.json");
    assert!(!file.exists());
    agent.update_history(&object([("undo_limit", int(88))]))?;
    for code in [Key::key_backspace, Key::key_6, Key::key_enter] {
        drive(&mut menu, Some(code), None, 0.)?;
    }
    let persisted = genos_mcp::json::parse(&fs::read_to_string(file)?)?;
    assert_eq!(persisted.get("receipt_limit"), Some(&int(65536)));
    assert_eq!(persisted.get("undo_limit"), Some(&int(88)));
    assert!(!prefs.exists());
    drive(&mut menu, None, None, -1.)?;
    drive(&mut menu, None, Some(346.), 0.)?;
    let detail = menu.message.as_deref().ok_or("missing scene usage")?;
    assert!(detail.contains("yard") && detail.contains("Undo 1") && detail.contains("bytes"));
    for code in [Key::key_a, Key::key_b, Key::key_c, Key::key_enter] {
        drive(&mut menu, Some(code), None, 0.)?;
    }
    let detail = menu.message.as_deref().ok_or("missing activity detail")?;
    assert!(detail.contains("0123456789abcdef0123456789abcdef"));
    assert!(detail.contains("r2") && detail.contains("solid:1") && detail.contains("size"));
    Ok(())
}
