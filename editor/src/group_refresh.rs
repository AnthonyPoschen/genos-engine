//! Pick up planning groups saved by a separate project server.
use genos_editor_dock::Editor;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const INTERVAL: Duration = Duration::from_millis(500);

pub(super) struct Watch {
    next: Instant,
    path: PathBuf,
    stamp: Option<(u64, Option<SystemTime>)>,
}

fn stamp(path: &Path) -> Option<(u64, Option<SystemTime>)> {
    let metadata = path.metadata().ok()?;
    Some((metadata.len(), metadata.modified().ok()))
}

impl Watch {
    pub(super) fn new(editor: &Editor) -> Self {
        let path = editor.cell_group_path();
        Self {
            stamp: stamp(&path),
            path,
            next: Instant::now() + INTERVAL,
        }
    }

    pub(super) fn poll(&mut self, editor: &mut Editor, now: Instant) {
        if now < self.next {
            return;
        }
        self.next = now + INTERVAL;
        // Include the path so switching scenes cannot mask an external edit
        // between the scene load and this check, even for equal file sizes.
        let path = editor.cell_group_path();
        let current = stamp(&path);
        if self.path != path || self.stamp != current {
            self.path = path;
            self.stamp = current;
            editor.refresh_cell_groups();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_editor_picks_up_new_groups_after_the_poll_interval() -> Result<(), String> {
        let root = std::env::temp_dir().join(format!("genos-watch-{}", std::process::id()));
        let open = || {
            let mut editor = Editor::workspace();
            editor.set_assets_root(&root);
            editor.set_scene_name("airfield");
            editor.set_terrain_cells(Some(5120.));
            editor
        };
        let mut live = open();
        let mut watch = Watch::new(&live);
        let mut writer = open();
        writer.drive(r#"{"do":"cells","mark":[0,0]}"#)?;
        writer.drive(r#"{"do":"cells","group":"save","name":"Runway"}"#)?;
        let recall = r#"{"do":"cells","group":"recall","name":"Runway"}"#;
        watch.poll(
            &mut live,
            watch
                .next
                .checked_sub(Duration::from_millis(1))
                .ok_or("clock")?,
        );
        assert!(live.drive(recall).is_err());
        watch.poll(&mut live, watch.next);
        live.drive(recall)?;
        live.set_scene_name("auxiliary");
        writer.set_scene_name("auxiliary");
        writer.drive(r#"{"do":"cells","mark":[1,0]}"#)?;
        writer.drive(r#"{"do":"cells","group":"save","name":"Hangar"}"#)?;
        watch.poll(&mut live, watch.next);
        live.drive(r#"{"do":"cells","group":"recall","name":"Hangar"}"#)?;
        assert!(live.drive(recall).is_err());
        std::fs::remove_dir_all(root).map_err(|e| e.to_string())
    }
}
