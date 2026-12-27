use genos_character_outfit::tops::TOOL;
use genos_character_outfit::{args, fs, json, list, read, save, Path, Result};
fn main() -> Result {
    let Some(a) = args("soldier-tops-gate-doc DOC POSE_CLIPS OUT_DIR") else {
        return Ok(());
    };
    let [doc, clips, dir] = &a[..] else {
        return Err("expected doc clips out_dir".into());
    };
    fs::create_dir_all(dir)?;
    let work = Path::new(dir).join("gate.gmesh");
    fs::copy(doc, &work)?;
    let table = read(clips)?;
    let mut cmds = vec![json!({"command":"set_clip_sets","clip_sets":[]})];
    cmds.extend_from_slice(list(&table["normal"])?);
    cmds.extend_from_slice(list(&table["production"]).unwrap_or_default());
    let path = Path::new(dir).join("gate_commands.json");
    save(&path, &json!(cmds))?;
    let status = std::process::Command::new(TOOL)
        .arg(&work)
        .arg(&path)
        .output()?;
    fs::remove_file(path)?;
    let hist = Path::new(dir).join("gate.gmesh.history.json");
    if hist.exists() {
        fs::remove_file(hist)?;
    }
    if !status.status.success() {
        return Err(String::from_utf8_lossy(&status.stderr).to_string().into());
    }
    println!("{} pose clips -> {}", cmds.len() - 1, work.display());
    Ok(())
}
