//! One landscape per viewport, independent of the current edit or preview.
use super::{preferences::Preferences, studio, ProjectPicture};
use genos_render::World;
use genos_scene::{Camera, Scene, Vec3};
use genos_scene_lib::Entry;
use genos_scene_program::ProjectTerrain;
use std::{sync::Arc, thread::JoinHandle};

type Loaded = Result<Box<ProjectTerrain>, String>;

#[derive(Default)]
pub(super) struct Worlds {
    last: Option<Arc<Scene>>,
    solids: Option<World>,
    terrain: Option<(Arc<Entry>, Loaded)>,
    loading: Option<(Arc<Entry>, JoinHandle<Loaded>)>,
}

impl Worlds {
    pub fn invalidate(&mut self) {
        self.last = None;
        if matches!(self.terrain, Some((_, Err(_)))) {
            self.terrain = None;
        }
    }

    pub fn grid_bounds(&self) -> impl Iterator<Item = ([i32; 2], [u32; 2])> + '_ {
        self.terrain.iter()
            .filter_map(|(_, loaded)| loaded.as_ref().ok())
            .flat_map(|terrain| terrain.grid_bounds())
    }

    pub fn cell_m(&self) -> Option<f32> {
        match &self.terrain {
            Some((_, Ok(terrain))) => Some(terrain.cell_m()),
            _ => None,
        }
    }

    pub fn height(&self, eye: Vec3) -> Option<f32> {
        match &self.terrain {
            Some((_, Ok(terrain))) => terrain.height(eye),
            _ => None,
        }
    }

    /// Keep pumping input while a large landscape loads. A later scene choice
    /// supersedes the result without starting a second concurrent load.
    pub fn prepare(&mut self, picture: &ProjectPicture) -> Result<bool, String> {
        if self
            .loading
            .as_ref()
            .is_some_and(|(_, job)| job.is_finished())
        {
            if let Some((entry, job)) = self.loading.take() {
                let result = job
                    .join()
                    .unwrap_or_else(|_| Err("Terrain loader stopped".into()));
                if picture
                    .terrain
                    .as_ref()
                    .is_some_and(|wanted| Arc::ptr_eq(wanted, &entry))
                {
                    self.invalidate();
                    self.terrain = Some((entry, result));
                }
            }
        }
        self.discard_other(picture);
        let Some(entry) = &picture.terrain else {
            return Ok(true);
        };
        if self.terrain.is_some() {
            return Ok(true);
        }
        if self.loading.is_none() {
            let source = Arc::clone(entry);
            let job = std::thread::Builder::new()
                .name("project-terrain".into())
                .spawn(move || ProjectTerrain::open(&source).map(Box::new))
                .map_err(|e| e.to_string())?;
            self.loading = Some((Arc::clone(entry), job));
        }
        Ok(false)
    }

    fn discard_other(&mut self, picture: &ProjectPicture) {
        if self.terrain.as_ref().is_some_and(|(entry, _)| {
            picture
                .terrain
                .as_ref()
                .is_none_or(|next| !Arc::ptr_eq(entry, next))
        }) {
            self.terrain = None;
            self.invalidate();
        }
    }

    pub fn get(
        &mut self,
        picture: &ProjectPicture,
        camera: &mut Camera,
        prefs: Option<&Preferences>,
        preview: Option<&Scene>,
    ) -> Result<&World, String> {
        self.discard_other(picture);
        let changed = preview.is_some()
            || self
                .last
                .as_ref()
                .is_none_or(|old| !Arc::ptr_eq(old, &picture.scene));
        let scene = || preview.unwrap_or(&picture.scene).clone();
        self.last = preview.is_none().then(|| Arc::clone(&picture.scene));
        if let Some(entry) = &picture.terrain {
            self.solids = None;
            // A headless capture needs the actual pixels on the first call.
            if self.terrain.is_none() {
                let terrain = ProjectTerrain::open(entry).inspect_err(|_| self.last = None)?;
                self.terrain = Some((Arc::clone(entry), Ok(Box::new(terrain))));
            }
            let (_, result) = self.terrain.as_mut().ok_or("No terrain loaded")?;
            let terrain = result.as_mut().map_err(|e| e.clone())?;
            if changed {
                terrain.replace_solids(scene());
            }
            let world = terrain.frame(camera)?;
            if let Some(prefs) = prefs {
                prefs.apply(&mut world.scene);
            }
            return Ok(world);
        }
        if changed {
            self.solids = None;
        }
        Ok(self.solids.get_or_insert_with(|| studio(scene(), prefs)))
    }
}
