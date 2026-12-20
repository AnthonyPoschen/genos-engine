use genos_load::MaterialSettings;
use std::{fs, io::ErrorKind};

pub(super) fn load(argument: Option<&str>) -> Result<MaterialSettings, String> {
    let file = match fs::read_to_string("materials.txt") {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("materials.txt: {e}")),
    };
    let settings = resolve(&file, argument)?;
    eprintln!("material_settings anisotropy={}", settings.anisotropy.taps());
    Ok(settings)
}

fn resolve(file: &str, level: Option<&str>) -> Result<MaterialSettings, String> {
    let mut settings = MaterialSettings::parse(file).map_err(|e| format!("materials.txt: {e}"))?;
    if let Some(value) = level {
        settings.set_key("anisotropy", value)?;
    }
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::resolve;

    #[test]
    fn launch_override_keeps_other_file_settings() -> Result<(), String> {
        assert_eq!(resolve("", None)?.anisotropy.taps(), 8);
        let file = "anisotropy 4\nmip_bias 1";
        assert_eq!(resolve(file, None)?.anisotropy.taps(), 4);
        let settings = resolve(file, Some("16"))?;
        assert_eq!(settings.anisotropy.taps(), 16);
        assert_eq!(settings.mip_bias.to_bits(), 1f32.to_bits());
        for value in ["0", "1", "2", "5", "12", "17"] {
            assert!(resolve(&format!("anisotropy {value}"), None).is_err());
            assert!(resolve(file, Some(value)).is_err());
        }
        Ok(())
    }
}
