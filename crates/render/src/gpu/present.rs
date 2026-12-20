//! Vulkan presentation preferences for a standalone window.
use super::{check, present_name, Gpu, Presentation, Renderer};

const IMMEDIATE: i32 = 0;
const MAILBOX: i32 = 1;
const FIFO: i32 = 2;

fn choose(vsync: Option<bool>, modes: &[i32]) -> i32 {
    if vsync == Some(true) {
        return FIFO;
    }
    let order = if vsync == Some(false) {
        [IMMEDIATE, MAILBOX]
    } else {
        [MAILBOX, IMMEDIATE]
    };
    order
        .into_iter()
        .find(|mode| modes.contains(mode))
        .unwrap_or(FIFO)
}

impl Gpu {
    pub(super) fn choose_present(&self, target: Presentation) -> Result<i32, String> {
        if self.vsync == Some(true) {
            return Ok(FIFO);
        }
        let mut count = 0u32;
        unsafe {
            check(
                (target.surface_modes)(
                    self.physical,
                    target.surface,
                    &raw mut count,
                    std::ptr::null_mut(),
                ),
                "present modes",
            )?;
            let capacity = usize::try_from(count).map_err(|e| e.to_string())?;
            if capacity == 0 {
                return Ok(FIFO);
            }
            let mut modes = vec![FIFO; capacity];
            check(
                (target.surface_modes)(
                    self.physical,
                    target.surface,
                    &raw mut count,
                    modes.as_mut_ptr().cast(),
                ),
                "present mode list",
            )?;
            Ok(choose(self.vsync, &modes))
        }
    }
}

impl Renderer {
    /// Select synchronized presentation, the least blocking mode available,
    /// or the normal mailbox-first policy. Returns the actual Vulkan mode.
    ///
    /// # Errors
    /// The surface cannot be queried or its swapchain cannot be recreated.
    pub fn set_vsync(&mut self, sync: Option<bool>) -> Result<&'static str, String> {
        let Some(target) = self.gpu.presentation else {
            return Ok("offscreen");
        };
        if self.gpu.vsync != sync {
            self.gpu.vsync = sync;
            if self.gpu.choose_present(target)? != self.gpu.present_mode {
                self.gpu.recreate(self.width, self.height)?;
                self.width = self.gpu.extent_w;
                self.height = self.gpu.extent_h;
            }
        }
        Ok(present_name(self.gpu.present_mode))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_requested_mode_and_falls_back_to_guaranteed_fifo() {
        let all = [FIFO, IMMEDIATE, MAILBOX];
        assert_eq!(choose(Some(true), &all), FIFO);
        assert_eq!(choose(Some(false), &all), IMMEDIATE);
        assert_eq!(choose(None, &all), MAILBOX);
        assert_eq!(choose(Some(false), &[FIFO, MAILBOX]), MAILBOX);
        assert_eq!(choose(None, &[FIFO, IMMEDIATE]), IMMEDIATE);
        assert_eq!(choose(Some(false), &[FIFO]), FIFO);
        assert_eq!(choose(Some(false), &[]), FIFO);
    }
}
