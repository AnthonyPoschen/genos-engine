//! A standalone game owns its window. Embedded Play leaves the editor's window alone.
use super::{Duration, Instant, Preview, Renderer, Window};
use genos_window::WindowMode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Display {
    size: [u32; 2],
    fullscreen: bool,
    sync: Option<bool>,
    limit: Option<u32>,
}

impl Display {
    pub(super) fn opening() -> Self {
        Self { size: [1280, 720], fullscreen: false, sync: None, limit: None }
    }

    pub(super) fn read(project: &dyn Preview) -> Self {
        Self {
            size: project.window_size().unwrap_or(Self::opening().size),
            fullscreen: project.fullscreen(),
            sync: project.vsync(),
            limit: project.fps_limit().filter(|fps| *fps != 0),
        }
    }

    pub(super) fn open(self, id: &str, title: &str) -> Result<Window, String> {
        let [width, height] = self.size;
        Window::open_named_on(width, height, id, title, None)
    }
}

// A compositor acknowledges a mode change on a later pump. Apply a saved
// window size only once it has released the fullscreen surface.
#[derive(Default)]
pub(super) struct Output {
    current: Option<Display>,
    pending: Option<[u32; 2]>,
}

impl Output {
    pub(super) fn apply(
        &mut self,
        window: &mut Window,
        renderer: &mut Renderer,
        next: Display,
    ) -> Result<(), String> {
        if self.current != Some(next) {
            let was_full = self.current.is_some_and(|s| s.fullscreen);
            if was_full != next.fullscreen {
                let mode = if next.fullscreen {
                    WindowMode::Fullscreen
                } else {
                    WindowMode::Windowed
                };
                if let Err(reason) = window.set_mode(mode) {
                    eprintln!("game display: {reason}");
                }
            }
            if next.fullscreen {
                self.pending = None;
            } else if was_full || self.current.unwrap_or_else(Display::opening).size != next.size {
                self.pending = Some(next.size);
            }
            let present = renderer.set_vsync(next.sync)?;
            eprintln!("game display {next:?} present={present}");
            self.current = Some(next);
        }
        if window.mode() == WindowMode::Windowed {
            if let Some([w, h]) = self.pending.take() {
                if let Err(reason) = window.set_size(w, h) {
                    eprintln!("game display: {reason}");
                }
            }
        }
        Ok(())
    }

    pub(super) fn pace(&self, started: Instant) {
        if let Some(fps) = self.current.and_then(|s| s.limit) {
            let left = remaining(fps, started.elapsed());
            if !left.is_zero() {
                crate::wait_deadline(left);
            }
        }
    }
}

fn remaining(fps: u32, elapsed: Duration) -> Duration {
    Duration::from_secs_f64(1. / f64::from(fps)).saturating_sub(elapsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_cap_counts_frame_work_and_never_waits_on_an_overrun() {
        assert_eq!(
            remaining(50, Duration::from_millis(7)),
            Duration::from_millis(13)
        );
        assert_eq!(remaining(120, Duration::from_millis(10)), Duration::ZERO);
    }

    #[test]
    #[ignore = "requires a live desktop compositor with Vulkan"]
    fn resize_and_change_presentation() -> Result<(), String> {
        let mut d = Display {
            size: [640, 360],
            fullscreen: false,
            sync: None,
            limit: Some(60),
        };
        let mut output = Output::default();
        let mut window = d.open("genos-display", "Display test")?;
        let first = window.pump();
        let (renderer, permit) =
            Renderer::open(window.display, window.surface, first.width, first.height)?;
        let mut owner = genos_window::Lifecycle::new(window, renderer, permit);
        let window = &mut *owner.window;
        let renderer = &mut *owner.device;
        for (size, full, sync) in [
            ([640, 360], false, None),
            ([800, 480], false, Some(true)),
            ([800, 480], true, Some(false)),
            ([720, 405], false, None),
        ] {
            d.size = size;
            d.fullscreen = full;
            d.sync = sync;
            let until = Instant::now() + Duration::from_secs(4);
            loop {
                let started = Instant::now();
                output.apply(window, renderer, d)?;
                let f = window.pump();
                renderer.resize(f.width, f.height)?;
                let actual = [renderer.width(), renderer.height()];
                if sync == Some(true) {
                    assert_eq!(renderer.set_vsync(sync)?, "fifo");
                }
                let bytes = usize::try_from(f.width * f.height * 4).map_err(|e| e.to_string())?;
                renderer.present_pixels(f.width, f.height, &vec![128; bytes])?;
                output.pace(started);
                assert!(started.elapsed() >= Duration::from_micros(16_666));
                if full == (f.mode == WindowMode::Fullscreen) && (full || size == actual) {
                    eprintln!("actual={actual:?} mode={:?}", f.mode);
                    break;
                }
                assert!(
                    started < until,
                    "requested {d:?}, actual {actual:?} {:?}",
                    f.mode
                );
            }
        }
        Ok(())
    }
}
