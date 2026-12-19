use super::Project;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

struct Sandbox(PathBuf);

impl Sandbox {
    fn new(name: &str) -> std::io::Result<Self> {
        let path = std::env::temp_dir().join(format!("genos-{name}-{}", std::process::id()));
        fs::create_dir(&path)?;
        let sandbox = Self(path.canonicalize()?);
        fs::create_dir(sandbox.0.join(".genos"))?;
        fs::write(
            sandbox.0.join(".genos/project.toml"),
            "scene = \"main.scene\"",
        )?;
        fs::write(sandbox.0.join("main.scene"), "name main")?;
        Ok(sandbox)
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn discovery_stops_at_an_explicit_root_or_checkout_boundary(
) -> Result<(), Box<dyn std::error::Error>> {
    let sandbox = Sandbox::new("discovery")?;
    let child = sandbox.0.join("child");
    fs::create_dir(&child)?;
    assert_eq!(Project::discover(&child, false)?.root, sandbox.0);
    assert!(Project::discover(&child, true).is_err());
    fs::write(child.join(".git"), "gitdir: ../missing")?;
    assert!(Project::discover(&child, false).is_err());
    Ok(())
}

#[test]
fn standalone_project_rejects_other_roots_and_redirected_scene_files(
) -> Result<(), Box<dyn std::error::Error>> {
    let game = Sandbox::new("game")?;
    let other = Sandbox::new("other")?;
    let project = Project::discover(&game.0, true)?;
    project.select(&game.0)?.verify()?;
    assert!(project.select(&other.0).is_err());
    fs::remove_file(&project.scene)?;
    symlink(other.0.join("main.scene"), &project.scene)?;
    assert!(project.verify().is_err());
    assert!(Project::discover(&game.0, true).is_err());
    Ok(())
}

#[test]
fn play_uses_only_the_configured_executable_in_this_checkout(
) -> Result<(), Box<dyn std::error::Error>> {
    let home = Sandbox::new("play")?;
    let other = Sandbox::new("play-other")?;
    let config = home.0.join(".genos/project.toml");
    let program = home.0.join("game");
    let scene = "scene = \"main.scene\"\n";
    assert!(Project::discover(&home.0, true)?.game_executable().is_err());
    fs::write(&config, format!("{scene}game = \"game\""))?;
    let project = Project::discover(&home.0, true)?;
    assert!(project.game_executable().is_err());
    fs::write(&program, "")?;
    assert_eq!(project.game_executable()?, program);
    fs::remove_file(&program)?;
    symlink(other.0.join("main.scene"), &program)?;
    assert!(project.game_executable().is_err());
    fs::write(&config, format!("{scene}game = \"../game\""))?;
    assert!(Project::discover(&home.0, true).is_err());
    Ok(())
}
