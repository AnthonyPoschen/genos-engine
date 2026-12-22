//! One outstanding Wayland present, on a queue reserved for this worker.
//! The next frame can prepare its draws until it needs the swapchain again.
use super::{traffic, FnPresent, Handle, VkResult, OUT_OF_DATE, SUBOPTIMAL, VK_SUCCESS};
use std::{cell::Cell, ffi::c_void, sync::mpsc, thread};

#[cfg(target_os = "linux")]
extern "C" {
    fn genos_wayland_begin_present();
    fn genos_wayland_end_present();
}

struct Commit;

impl Commit {
    fn reserve() -> Self {
        // SAFETY: the shim counts reservations under its surface mutex.
        #[cfg(target_os = "linux")]
        unsafe {
            genos_wayland_begin_present();
        };
        Self
    }
}

impl Drop for Commit {
    fn drop(&mut self) {
        // SAFETY: each reservation moves into exactly one request, even on send failure.
        #[cfg(target_os = "linux")]
        unsafe {
            genos_wayland_end_present();
        };
    }
}

pub(super) struct Request {
    pub(super) call: FnPresent,
    pub(super) queue: Handle,
    pub(super) swap: Handle,
    pub(super) index: u32,
    pub(super) wait: Handle,
}

// SAFETY: only the dedicated queue crosses threads. The owner waits before
// acquiring again, idling the device, or freeing any of these handles.
unsafe impl Send for Request {}

impl Request {
    pub(super) fn run(&self) -> VkResult {
        #[repr(C)]
        struct Present {
            s_type: i32,
            next: *const c_void,
            wait_count: u32,
            waits: *const Handle,
            swap_count: u32,
            swaps: *const Handle,
            indices: *const u32,
            results: *mut i32,
        }
        let info = Present {
            s_type: 1000001001,
            next: std::ptr::null(),
            wait_count: 1,
            waits: &raw const self.wait,
            swap_count: 1,
            swaps: &raw const self.swap,
            indices: &raw const self.index,
            results: std::ptr::null_mut(),
        };
        // SAFETY: the request and all fields referenced by info live through the call.
        unsafe { traffic::counted_present(self.call, self.queue, std::ptr::from_ref(&info).cast()) }
    }
}

struct Worker {
    queue: Handle,
    send: mpsc::Sender<(Request, Commit)>,
    recv: mpsc::Receiver<VkResult>,
    thread: thread::JoinHandle<()>,
}

#[derive(Default)]
pub(super) struct Presenter {
    worker: Option<Worker>,
    pending: Cell<bool>,
    result: Cell<VkResult>,
    disconnected: Cell<bool>,
}

impl Presenter {
    pub(super) fn start(queue: Handle) -> Self {
        if queue.is_null() {
            return Self::default();
        }
        let (send, jobs) = mpsc::channel::<(Request, Commit)>();
        let (done, recv) = mpsc::channel();
        let task = thread::Builder::new()
            .name("genos-present".into())
            .spawn(move || {
                while let Ok((request, lock)) = jobs.recv() {
                    let result = request.run();
                    drop(lock);
                    if done.send(result).is_err() {
                        break;
                    }
                }
            });
        let Ok(thread) = task else {
            return Self::default();
        };
        eprintln!("genos-render: dedicated Wayland presentation queue");
        Self {
            worker: Some(Worker {
                queue,
                send,
                recv,
                thread,
            }),
            pending: Cell::new(false),
            result: Cell::new(VK_SUCCESS),
            disconnected: Cell::new(false),
        }
    }

    pub(super) fn queue(&self) -> Option<Handle> {
        self.worker.as_ref().map(|worker| worker.queue)
    }

    pub(super) fn submit(&self, mut request: Request, overlap: bool) -> Result<VkResult, String> {
        let Some(worker) = &self.worker else {
            return Ok(request.run());
        };
        request.queue = worker.queue;
        if !overlap {
            let _guard = Commit::reserve();
            return Ok(request.run());
        }
        worker
            .send
            .send((request, Commit::reserve()))
            .map_err(|_| "presentation worker stopped")?;
        self.pending.set(true);
        Ok(VK_SUCCESS)
    }

    pub(super) fn poll(&self) -> bool {
        if !self.pending.get() {
            return true;
        }
        let Some(worker) = &self.worker else {
            return true;
        };
        match worker.recv.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => self.disconnected(),
            Ok(result) => self.result.set(result),
        }
        self.pending.set(false);
        true
    }

    pub(super) fn wait(&self) {
        if let Some(worker) = &self.worker {
            if self.pending.replace(false) {
                // Failure to return a status makes the device unusable (VK_ERROR_DEVICE_LOST).
                match worker.recv.recv() {
                    Ok(result) => self.result.set(result),
                    Err(_) => self.disconnected(),
                }
            }
        }
    }

    fn disconnected(&self) {
        self.disconnected.set(true);
        self.result.set(-4);
        eprintln!("gpu_present_worker disconnected");
    }

    pub(super) fn driver_replied(&self) -> bool {
        !self.disconnected.get()
    }

    pub(super) fn before_acquire(&self) -> VkResult {
        self.wait();
        match self.result.get() {
            SUBOPTIMAL | OUT_OF_DATE => {
                self.result.set(VK_SUCCESS);
                OUT_OF_DATE
            }
            status => status,
        }
    }
}

impl Drop for Presenter {
    fn drop(&mut self) {
        self.wait();
        if let Some(worker) = self.worker.take() {
            drop(worker.send);
            let _ = worker.thread.join();
        }
    }
}
