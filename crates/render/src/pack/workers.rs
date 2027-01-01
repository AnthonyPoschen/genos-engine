//! Persistent helpers for borrowed scene packing jobs. The caller always participates.
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::{mpsc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

type Job = Box<dyn FnOnce() + Send>;

// Never unwind past borrowed data if the transport itself fails. Ordinary
// job panics are delivered to the caller after both jobs finish.
struct InFlight;

impl Drop for InFlight {
    fn drop(&mut self) {
        std::process::abort();
    }
}

struct Worker {
    jobs: Option<mpsc::SyncSender<Job>>,
    finished: Mutex<mpsc::Receiver<thread::Result<()>>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Worker {
    fn start() -> Option<Self> {
        let (jobs, queue) = mpsc::sync_channel::<Job>(1);
        let (done, finished) = mpsc::sync_channel(1);
        let handle = thread::Builder::new()
            .name("scene-pack".into())
            .spawn(move || {
                while let Ok(job) = queue.recv() {
                    let result = catch_unwind(AssertUnwindSafe(job));
                    if done.send(result).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            jobs: Some(jobs),
            finished: Mutex::new(finished),
            handle: Some(handle),
        })
    }

    fn join(&mut self, remote: impl FnOnce() + Send, local: impl FnOnce()) {
        let Some(tx) = &self.jobs else {
            remote();
            return local();
        };
        let finished = self
            .finished
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let job: Box<dyn FnOnce() + Send + '_> = Box::new(remote);
        // SAFETY: exclusive access permits one outstanding job. The receiver
        // consumes and drops the closure before acknowledging, even on panic.
        // Neither branch can unwind past this call before that acknowledgement.
        // A rejected job is still owned here and runs synchronously.
        let job = unsafe { std::mem::transmute::<Box<dyn FnOnce() + Send + '_>, Job>(job) };
        let guard = InFlight;
        if let Err(rejected) = tx.send(job) {
            std::mem::forget(guard);
            (rejected.0)();
            return local();
        }
        let here = catch_unwind(AssertUnwindSafe(local));
        let Ok(there) = finished.recv() else {
            std::process::abort()
        };
        std::mem::forget(guard);
        if let Err(error) = here.and(there) {
            resume_unwind(error);
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.jobs.take();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[derive(Default)]
pub(crate) struct Team {
    workers: Vec<Worker>,
    limit: Option<usize>,
    cooldown: u8,
}

impl Team {
    pub(super) fn width(&mut self, visible: usize) -> usize {
        if self.cooldown > 0 {
            self.cooldown -= 1;
            return 1;
        }
        if visible < 2048 {
            return 1;
        }
        let limit = *self.limit.get_or_insert_with(|| {
            thread::available_parallelism().map_or(1, std::num::NonZero::get)
        });
        if limit >= 8 && visible >= 4096 {
            4
        } else if limit >= 4 {
            2
        } else {
            1
        }
    }

    pub(crate) fn run<T: Send>(&mut self, batches: &mut [T], run: impl Fn(&mut T) + Sync) {
        while self.workers.len() + 1 < batches.len() {
            let Some(worker) = Worker::start() else { break };
            self.workers.push(worker);
        }
        let wait = run_lanes(&mut self.workers, batches, &run);
        self.observe_wait(wait);
    }

    fn observe_wait(&mut self, wait: Duration) {
        // A late helper can hold up the entire frame. Give the caller the
        // next few batches alone before probing parallelism again.
        if wait > Duration::from_millis(2) {
            self.cooldown = 30;
        }
    }
}

fn run_lanes<T: Send>(
    workers: &mut [Worker],
    batches: &mut [T],
    run: &(impl Fn(&mut T) + Sync),
) -> Duration {
    if let (Some((worker, rest)), Some((last, local))) =
        (workers.split_first_mut(), batches.split_last_mut())
    {
        if !local.is_empty() {
            let mut wait = Duration::ZERO;
            let mut end = Instant::now();
            worker.join(
                || run(last),
                || {
                    wait = run_lanes(rest, local, run);
                    end = Instant::now();
                },
            );
            return wait + end.elapsed();
        }
    }
    batches.iter_mut().for_each(run);
    Duration::ZERO
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_waits_for_borrowed_work_and_the_next_frame_can_use_the_team() {
        let mut team = Team::default();
        for fail in [0, 3] {
            let mut jobs = [0, 1, 2, 3];
            let result = catch_unwind(AssertUnwindSafe(|| {
                team.run(&mut jobs, |i| {
                    assert_ne!(*i, fail);
                    *i += 10;
                });
            }));
            assert!(result.is_err());
            assert_eq!(jobs[1..3], [11, 12]);
            team.run(&mut jobs, |i| *i = 7);
            assert_eq!(jobs, [7; 4]);
        }
    }

    #[test]
    fn a_late_helper_returns_work_to_the_caller_temporarily() {
        let mut team = Team {
            limit: Some(8),
            ..Team::default()
        };
        assert_eq!(team.width(500), 1);
        assert_eq!(team.width(3000), 2);
        assert_eq!(team.width(5000), 4);
        team.observe_wait(Duration::from_millis(10));
        assert_eq!(team.width(5000), 1);
        for _ in 1..30 {
            team.width(5000);
        }
        assert_eq!(team.width(5000), 4);
    }
}
