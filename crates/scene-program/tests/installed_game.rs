use genos_scene_program::LiveScene;
use std::{fs, path::Path};

#[test]
fn installed_scene_and_script_win_over_the_engine_room() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("genos-game-{}", std::process::id()));
    fs::create_dir_all(root.join("scenes"))?;
    let file = Path::new("scenes/start.scene");
    fs::write(
        root.join(file),
        "name room\nkind rhai\nrhai start.rhai\ncheckpoint open 0 1.7 8 look 0 1 0\ncheck open mean 8\n",
    )?;
    let out = root.join("session");
    assert!(LiveScene::open_game(&root, file, &out).is_err());
    fs::write(
        root.join("start.rhai"),
        include_str!("../../../examples/stress/scenes/room.rhai"),
    )?;
    let game = LiveScene::open_game(&root, file, &out)?;
    assert_eq!(game.entry().path.as_ref(), Some(&root.join(file)));
    drop(game);
    fs::remove_dir_all(root)?;
    Ok(())
}
