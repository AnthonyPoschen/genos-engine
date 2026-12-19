//! Translate in the plane through the picked point. Only release writes.
use genos_gizmo::{Picture, Pixel};
use genos_mcp::{
    json::{self, object, string, Value},
    ProjectPicture, ProjectSession,
};
use genos_scene::{look_direction, Vec3};

pub(super) struct Drag {
    handle: String,
    revision: u64,
    origin: Vec3,
    right: Vec3,
    up: Vec3,
    start: Pixel,
    last: Pixel,
}

pub(super) fn revision(value: u64) -> Result<Value, String> {
    Ok(json::int(i64::try_from(value).map_err(|e| e.to_string())?))
}

// Both commands run on the single writer thread before another request
// can interleave. A failed save leaves the accepted edit in the journal.
pub(super) fn edit_and_save(
    session: &ProjectSession,
    command: &str,
    args: &Value,
) -> Result<(), String> {
    let edited = session.execute(command, args)?;
    let accepted = edited
        .get("revision")
        .ok_or("edit returned no revision")?
        .clone();
    session
        .execute("scene.save", &object([("expected_revision", accepted)]))
        .map_err(|error| format!("Unsaved. {error}"))?;
    Ok(())
}

impl Drag {
    pub fn pick(
        session: &ProjectSession,
        view: &ProjectPicture,
        at: Pixel,
        width: f32,
        height: f32,
    ) -> Result<Option<Self>, String> {
        let c = &view.camera;
        let picture = Picture::looking(
            c.position,
            look_direction(c.yaw, c.pitch),
            width,
            height,
            c.view_tan,
            c.parallel_half,
        );
        let ray = picture.ray(at);
        let pick = genos_scene::pick::pick_ray(&view.scene, ray.origin, ray.direction);
        let Some(index) = pick.handle.and_then(|h| view.scene.solid_index(h)) else {
            session.execute("editor.select", &object([]))?;
            return Ok(None);
        };
        let handle = format!(
            "solid:{}",
            view.solid_ids.get(index).ok_or("Unknown solid")?
        );
        session.execute("editor.select", &object([("handle", string(&handle))]))?;
        let depth =
            pick.distance.unwrap_or_default() * ray.direction.normalize().dot(picture.forward);
        let unit = picture.world_per_pixel(depth);
        Ok(Some(Self {
            handle,
            revision: view.revision,
            origin: view.scene.solid(index).position,
            right: picture.right * unit,
            up: picture.up * unit,
            start: at,
            last: at,
        }))
    }

    pub fn update(
        &mut self,
        session: &ProjectSession,
        view: &ProjectPicture,
        at: Pixel,
        down: bool,
    ) -> Result<(), String> {
        if view.revision != self.revision {
            return Err("Scene changed during drag. Pick again.".into());
        }
        if down && self.last == at {
            return Ok(());
        }
        self.last = at;
        if self.start.distance(at) < 2. {
            if view.preview {
                session.execute("editor.preview", &object([]))?;
            }
            return Ok(());
        }
        let pos =
            self.origin + self.right * (at.x - self.start.x) - self.up * (at.y - self.start.y);
        let mut args = object([
            ("handle", string(&self.handle)),
            (
                "position",
                json::array(
                    [pos.x, pos.y, pos.z]
                        .map(|v| json::float(f64::from(v)))
                        .to_vec(),
                ),
            ),
        ]);
        if down {
            session.execute("editor.preview", &args)?;
        } else {
            crate::wire::fields(&mut args)?
                .push(("expected_revision".into(), revision(self.revision)?));
            edit_and_save(session, "set_object", &args)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use genos_mcp::ProjectScene;
    use std::fs;

    #[test]
    fn release_saves_the_picked_document_and_rejects_a_concurrent_change() -> Result<(), String> {
        let root = std::env::temp_dir().join(format!("genos-drag-{}", crate::server::nonce()?));
        fs::create_dir(&root).map_err(|e| e.to_string())?;
        let path = root.join("yard.scene");
        let source="name yard\nkind stress\ncheckpoint open 0 1.7 8 look 0 1 0\ncheck open mean 8\nsolid 1:1 0 0 0 0 2 4\n";
        fs::write(&path, source).map_err(|e| e.to_string())?;
        let read = || fs::read_to_string(&path).map_err(|e| e.to_string());
        let scene = ProjectScene::open(&path)?;
        let author = scene.connect_as("author".into());
        let other = scene.connect_as("agent".into());
        let start = Pixel::new(400., 240.);
        let end = Pixel::new(435., 240.);
        let pick = || {
            Drag::pick(&author, &author.picture(None)?, start, 800., 480.)?
                .ok_or_else(|| "missed solid".to_string())
        };
        let mut drag = pick()?;
        drag.update(&author, &author.picture(None)?, end, true)?;
        assert_eq!(read()?, source);
        assert!(author.picture(None)?.preview);
        assert!(!other.picture(None)?.preview);
        drag.update(&author, &author.picture(None)?, end, false)?;
        let saved = read()?;
        assert_ne!(saved, source);
        let view = other.picture(None)?;
        assert!(!view.dirty);
        assert_eq!(view.revision, 2);
        let mut stale = pick()?;
        other.execute(
            "set_object",
            &object([
                ("handle", string("solid:1")),
                ("expected_revision", revision(2)?),
                ("size", json::int(3)),
            ]),
        )?;
        assert!(stale
            .update(&author, &author.picture(None)?, end, false)
            .is_err());
        assert_eq!(read()?, saved);
        assert!(other.picture(None)?.dirty);
        fs::remove_dir_all(root).map_err(|e| e.to_string())
    }
}
