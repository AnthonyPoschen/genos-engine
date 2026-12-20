use genos_load::MaterialSettings;
use std::{fs, io::ErrorKind};

pub(super) fn load(argument: Option<&str>) -> Result<MaterialSettings, String> {
    let file = match fs::read_to_string("materials.txt") {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("materials.txt: {e}")),
    };
    let settings = resolve(&file, argument)?;
    eprintln!("material_settings anisotropy={}", settings.anisotropy);
    Ok(settings)
}

fn resolve(file: &str, level: Option<&str>) -> Result<MaterialSettings, String> {
    let mut settings = MaterialSettings::parse(file).map_err(|e| format!("materials.txt: {e}"))?;
    if let Some(value) = level {
        settings.set_key("anisotropy", value)?;
    }
    if !(1..=16).contains(&settings.anisotropy) {
        return Err("anisotropy must be an integer from 1 to 16".into());
    }
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::resolve;

    #[test]
    fn launch_override_keeps_other_file_settings() -> Result<(), String> {
        assert_eq!(resolve("", None)?.anisotropy, 8);
        let file = "anisotropy 2\nmip_bias 1";
        assert_eq!(resolve(file, None)?.anisotropy, 2);
        let settings = resolve(file, Some("16"))?;
        assert_eq!(settings.anisotropy, 16);
        assert_eq!(settings.mip_bias.to_bits(), 1f32.to_bits());
        assert!(resolve("anisotropy 0", None).is_err());
        assert!(resolve(file, Some("17")).is_err());
        Ok(())
    }
}
