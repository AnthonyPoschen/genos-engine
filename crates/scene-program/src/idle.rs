//! A headless frame loop that rests while nobody asks for anything.
//!
//! The proof server draws the lit scene every frame; on a software Vulkan
//! driver that holds several cores even with no client. Headless, there is
//! no person watching: a frame matters only after an MCP request (an edit,
//! a picture, a setting). So the loop draws for a while after each request
//! (long enough for the lighting to settle) and otherwise rests, waking as
//! soon as the next request arrives. Keep drawing while a job still needs
//! frames, even if the original request came in more than five seconds ago.

use std::time::{Duration, Instant};

/// How long the loop keeps drawing after the last request.
pub(crate) const STAY: Duration = Duration::from_secs(5);

/// How long one rest lasts before the loop looks for requests again.
pub(crate) const NAP: Duration = Duration::from_millis(25);

pub(crate) struct Idle {
    seen: u64,
    awake_until: Instant,
}

impl Idle {
    /// Awake for [`STAY`] from `now`.
    pub(crate) fn new(activity: u64, now: Instant) -> Self {
        Self { seen: activity, awake_until: now + STAY }
    }

    /// Whether to draw this frame: a change in the request count keeps the
    /// loop awake for [`STAY`] more.
    pub(crate) fn awake(&mut self, activity: u64, pending: bool, now: Instant) -> bool {
        if activity != self.seen {
            self.seen = activity;
            self.awake_until = now + STAY;
        }
        pending || now < self.awake_until
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_capture_keeps_drawing_until_the_last_frame() {
        let start = Instant::now();
        let mut idle = Idle::new(1, start);
        let later = start + STAY + Duration::from_secs(1);
        assert!(idle.awake(1, true, later));
        assert!(!idle.awake(1, false, later));
    }

    #[test]
    fn rests_after_the_stay_and_wakes_on_a_request() {
        let start = Instant::now();
        let mut idle = Idle::new(3, start);
        assert!(idle.awake(3, false, start + Duration::from_secs(1)));
        assert!(!idle.awake(3, false, start + STAY + Duration::from_millis(1)));
        let asked = start + Duration::from_secs(60);
        assert!(idle.awake(4, false, asked), "a request wakes it");
        assert!(idle.awake(4, false, asked + Duration::from_millis(4999)));
        assert!(!idle.awake(4, false, asked + STAY));
    }
}
