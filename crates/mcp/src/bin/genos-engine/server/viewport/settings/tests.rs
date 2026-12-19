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
    assert!(hit(640., 276., 36.) == Some(Action::Settings));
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
    let world = author_world.get_with(&picture, Some(&restored.prefs));
    assert!(world.scene.sky.is_none());
    let mut captures = Worlds::default();
    let agent = other.picture(None)?;
    let world = captures.get(&agent);
    assert!(world.scene.sky.is_some());
    assert!(!world.scene.fps_counter.enabled);
    assert_eq!(agent.revision, 1);
    assert!(!agent.dirty);
    assert_eq!(fs::read_to_string(&project.scene)?, source);
    Ok(())
}
