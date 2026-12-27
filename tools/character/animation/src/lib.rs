//! Offline clip authoring for the soldier rig. Positions are metres, rotations Euler degrees.
pub mod rig;
use std::io::Read;
use std::{fs, path::Path};
pub type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
/// # Errors
/// Reports file or JSON errors with the source path.
pub fn read<T: serde::de::DeserializeOwned>(path: impl AsRef<Path>) -> Result<T> {
    let p = path.as_ref();
    Ok(
        serde_json::from_slice(&fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?)
            .map_err(|e| format!("{}: {e}", p.display()))?,
    )
}
/// # Errors
/// Reports file and serialization errors before publishing the document.
pub fn write(path: impl AsRef<Path>, doc: &impl serde::Serialize) -> Result {
    let p = path.as_ref();
    let dir = p.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let mut f = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut f, doc)?;
    f.persist(p)?;
    println!("wrote {}", p.display());
    Ok(())
}
pub const SKEL: &str = "assets/rigs/humanoid.skeleton";
/// # Errors
/// Fails when a new key is needed and the OS random source is unavailable.
pub fn key(path: &str) -> Result<String> {
    if let Ok(doc) = read::<serde_json::Value>(path) {
        if let Some(key) = doc["key"].as_str() {
            return Ok(key.into());
        }
    }
    let mut bytes = [0; 8];
    fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(format!("{:016x}", u64::from_ne_bytes(bytes)))
}
