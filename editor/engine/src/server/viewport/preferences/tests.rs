use super::{Preferences, Setting};
use genos_render::{Antialias, ViewMode};
use genos_scene::{Floor, LightingPreset, Scene, Sky, Vec3};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

struct Directory(PathBuf);

impl Directory {
    fn new(name: &str) -> std::io::Result<Self> {
        let dir =
            std::env::temp_dir().join(format!("genos-preferences-{name}-{}", std::process::id()));
        fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn fresh_viewport_uses_the_saved_display_without_editing_the_project() -> Result {
    let directory = Directory::new("display")?;
    let path = directory.0.join("genos/editor-display.conf");
    let mut preferences = Preferences::load(Some(path.clone()));
    assert!(!preferences.set(Setting::Fps, 0)?);
    assert!(!path.exists());
    preferences.set(Setting::Fps, 1)?;
    preferences.set(Setting::FpsHz, 11)?;
    preferences.set(Setting::View, 4)?;
    preferences.set(Setting::Antialias, 2)?;
    preferences.set(Setting::Preset, 3)?;
    preferences.set(Setting::Sky, 0)?;
    preferences.set(Setting::Fog, 1)?;
    preferences.set(Setting::ScopeDistortion, 17)?;
    preferences.set(Setting::ScopeDirt, 5)?;
    preferences.set(Setting::Clamp, 0)?;
    let reopened = Preferences::load(Some(path));
    assert_eq!(reopened.view(), ViewMode::Normal);
    assert_eq!(reopened.antialias(), Antialias::Taa);
    assert_eq!(reopened.control(Setting::FpsHz).text, "12 Hz");
    let mut studio = Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 1.,
        half_z: 1.,
        color: [1.; 3],
    });
    studio.sky = Some(Sky { color: [1.; 3] });
    let original = studio.lighting.preset;
    let client = Preferences::load(None);
    assert_eq!(client.antialias(), Antialias::Fxaa);
    assert_eq!(client.control(Setting::Preset).text, "scene");
    client.apply(&mut studio);
    assert_eq!(studio.lighting.preset, original);
    reopened.apply(&mut studio);
    assert!(studio.fps_counter.enabled);
    assert_eq!(studio.lighting.preset, LightingPreset::Low);
    assert!(studio.sky.is_none());
    assert!(studio.fog.enabled);
    assert!((studio.scope.distortion - 1.7).abs() < f32::EPSILON);
    assert!((studio.scope.dirt - 0.25).abs() < f32::EPSILON);
    assert!(!studio.animation.limits);
    Ok(())
}

#[test]
fn windows_keep_their_views_and_merge_only_changes_on_disk() -> Result {
    let directory = Directory::new("merge")?;
    let path = directory.0.join("editor-display.conf");
    let existing = "# retained\nfuture=theme\n";
    fs::write(&path, existing)?;
    let mut left = Preferences::load(Some(path.clone()));
    let mut right = Preferences::load(Some(path.clone()));
    left.set(Setting::Fps, 1)?;
    right.set(Setting::Bloom, 1)?;
    assert!(!right.fps().enabled);
    assert_eq!(left.control(Setting::Bloom).value, 0);
    let mut reopened = Preferences::load(Some(path.clone()));
    assert!(reopened.fps().enabled);
    assert_eq!(reopened.control(Setting::Bloom).value, 1);
    reopened.reset()?;
    assert_eq!(fs::read_to_string(&path)?, existing);
    Ok(())
}

#[test]
fn unwritable_or_damaged_files_keep_their_contents_and_allow_session_changes() -> Result {
    let directory = Directory::new("preserve")?;
    let path = directory.0.join("editor-display.conf");
    for data in ["not a setting", "scope_dirt=3", "fps_enabled=off"] {
        fs::write(&path, data)?;
        let readonly = data == "fps_enabled=off";
        if readonly {
            fs::set_permissions(&path, fs::Permissions::from_mode(0o400))?;
        }
        let mut preferences = Preferences::load(Some(path.clone()));
        assert_eq!(preferences.warning().is_some(), !readonly);
        assert!(preferences.set(Setting::Fps, 1).is_err());
        assert!(preferences.fps().enabled);
        assert!(preferences.warning().is_some());
        assert_eq!(fs::read_to_string(&path)?, data);
    }
    Ok(())
}
