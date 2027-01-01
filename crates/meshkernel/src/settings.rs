//! The mesh kernel's settings: the ceilings an edit must stay under.
//!
//! Each open document holds one [`MeshSettings`] value. Agents read it with
//! the `mesh_settings` command and change it with `set_mesh_settings`. The
//! text form (`to_text`, `parse`, `set_key`) follows
//! `docs/engine/settings-principles.md`. The value is not written into a
//! `.gmesh` file: a loaded document keeps the settings it had.

/// The default face ceiling: a sculpt master of 10 million faces.
pub const DEFAULT_MAX_FACES: usize = 10_000_000;

/// The settings of one open mesh document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeshSettings {
    /// The face ceiling for subdivision and for adding a loft to a document.
    pub max_faces: usize,
}

impl Default for MeshSettings {
    fn default() -> Self {
        Self { max_faces: DEFAULT_MAX_FACES }
    }
}

impl MeshSettings {
    /// The keys `set_key` takes.
    pub const KEYS: [&'static str; 1] = ["max_faces"];

    /// One `key value` line per setting.
    #[must_use]
    pub fn to_text(&self) -> String {
        format!("max_faces {}\n", self.max_faces)
    }

    /// Read the text form back. A key the text leaves out keeps its default.
    ///
    /// # Errors
    /// An unknown key or a value that does not read.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut settings = Self::default();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let (key, value) = line.split_once(char::is_whitespace).ok_or_else(|| format!("{line:?} is not `key value`"))?;
            settings.set_key(key, value.trim())?;
        }
        Ok(settings)
    }

    /// Set one setting from its text.
    ///
    /// # Errors
    /// An unknown key, or a value that does not read or is out of range.
    pub fn set_key(&mut self, key: &str, value: &str) -> Result<(), String> {
        match key {
            "max_faces" => {
                let n: usize = value.parse().map_err(|_| format!("max_faces is a whole number, not {value}"))?;
                if n == 0 {
                    return Err("max_faces is at least 1".into());
                }
                self.max_faces = n;
                Ok(())
            }
            other => Err(format!("{other} is not a mesh setting; the keys are {}", Self::KEYS.join(", "))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MeshSettings, DEFAULT_MAX_FACES};

    #[test]
    fn the_text_form_round_trips_and_names_bad_keys() {
        let mut s = MeshSettings::default();
        assert_eq!(s.max_faces, DEFAULT_MAX_FACES);
        s.set_key("max_faces", "5000000").ok();
        assert_eq!(MeshSettings::parse(&s.to_text()), Ok(s));
        assert!(s.set_key("max_faces", "0").is_err());
        assert!(s.set_key("max_face", "3").err().unwrap_or_default().contains("max_faces"));
    }
}
