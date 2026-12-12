//! Compile independent compute pipelines before installing any of them.
//! Workers never record commands or touch the renderer, seat or queues.
use super::{check, Fn2, FnPipelines, FnShader, Gpu, Handle};
use std::ffi::c_void;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Include the calling thread. Driver compilers can use extra threads and
/// substantial scratch space of their own.
const MAX_COMPILERS: usize = 4;

#[derive(Clone, Copy)]
pub(super) struct Compiler {
    device: Handle,
    pipeline_cache: Handle,
    create_shader: FnShader,
    destroy_shader: Fn2,
    create_compute: FnPipelines,
    destroy_pipeline: Fn2,
}

impl Compiler {
    pub(super) fn new(gpu: &Gpu) -> Self {
        Self {
            device: gpu.device,
            pipeline_cache: gpu.pipeline_cache,
            create_shader: gpu.fns.create_shader,
            destroy_shader: gpu.fns.destroy_shader,
            create_compute: gpu.fns.create_compute,
            destroy_pipeline: gpu.fns.destroy_pipeline,
        }
    }

    pub(super) fn shader(&self, code: &[u8]) -> Result<Handle, String> {
        #[repr(C)]
        struct Info {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            size: usize,
            code: *const u32,
        }
        let info = Info {
            s_type: 16,
            next: std::ptr::null(),
            flags: 0,
            size: code.len(),
            code: code.as_ptr().cast(),
        };
        let mut module = std::ptr::null_mut();
        unsafe {
            check(
                (self.create_shader)(
                    self.device,
                    std::ptr::from_ref(&info).cast(),
                    std::ptr::null(),
                    &mut module,
                ),
                "shader",
            )?;
        }
        Ok(module)
    }

    pub(super) fn make(
        &self,
        code: &[u8],
        layout: Handle,
        what: &str,
        ids: &[(u32, u32)],
    ) -> Result<Handle, String> {
        let module = self.shader(code)?;
        #[repr(C)]
        #[derive(Copy, Clone)]
        struct MapEntry {
            id: u32,
            offset: u32,
            size: usize,
        }
        #[repr(C)]
        struct SpecInfo {
            count: u32,
            entries: *const MapEntry,
            size: usize,
            data: *const c_void,
        }
        let mut entries = [MapEntry {
            id: 0,
            offset: 0,
            size: 4,
        }; 2];
        let mut data = [0u32; 2];
        let count = ids.len().min(2);
        for i in 0..count {
            entries[i] = MapEntry {
                id: ids[i].0,
                offset: u32::try_from(i.saturating_mul(4)).unwrap_or(0),
                size: 4,
            };
            data[i] = ids[i].1;
        }
        let spec_info = SpecInfo {
            count: u32::try_from(count).unwrap_or(0),
            entries: entries.as_ptr(),
            size: count.saturating_mul(4),
            data: data.as_ptr().cast::<c_void>(),
        };
        let spec_ptr = if count == 0 {
            std::ptr::null()
        } else {
            std::ptr::from_ref(&spec_info).cast()
        };
        #[repr(C)]
        struct Stage {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            stage: u32,
            module: Handle,
            name: *const i8,
            spec: *const c_void,
        }
        #[repr(C)]
        struct Pipe {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            stage: Stage,
            layout: Handle,
            base: Handle,
            base_index: i32,
        }
        let pipe = Pipe {
            s_type: 29,
            next: std::ptr::null(),
            flags: 0,
            stage: Stage {
                s_type: 18,
                next: std::ptr::null(),
                flags: 0,
                stage: 0x20,
                module,
                name: c"main".as_ptr(),
                spec: spec_ptr,
            },
            layout,
            base: std::ptr::null_mut(),
            base_index: -1,
        };
        let mut pipeline = std::ptr::null_mut();
        unsafe {
            let result = (self.create_compute)(
                self.device,
                self.pipeline_cache,
                1,
                std::ptr::from_ref(&pipe).cast(),
                std::ptr::null(),
                &mut pipeline,
            );
            (self.destroy_shader)(self.device, module, std::ptr::null());
            if let Err(error) = check(result, what) {
                if !pipeline.is_null() {
                    (self.destroy_pipeline)(self.device, pipeline, std::ptr::null());
                }
                return Err(error);
            }
        }
        Ok(pipeline)
    }
}

struct Job {
    compiler: Compiler,
    layout: Handle,
    name: &'static str,
    code: &'static [u8],
    spec: Option<(u32, u32)>,
    pipeline: Handle,
    error: Option<String>,
    elapsed: Duration,
}

// SAFETY: The scoped workers finish before the owner can drop the device,
// layout or cache. Vulkan permits concurrent pipeline creation on this device
// and layout. The cache uses flags=0 so the driver synchronizes access. Each
// worker owns the only mutable reference to its job and its new pipeline.
unsafe impl Send for Job {}

impl Job {
    fn build(&mut self) {
        let start = Instant::now();
        match self
            .compiler
            .make(self.code, self.layout, self.name, self.spec.as_slice())
        {
            Ok(handle) => self.pipeline = handle,
            Err(error) => self.error = Some(error),
        }
        self.elapsed = start.elapsed();
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // Failed group or unwind. No work using these handles was submitted.
        if !self.pipeline.is_null() {
            // SAFETY: This job owns the unpublished pipeline on this device.
            unsafe {
                (self.compiler.destroy_pipeline)(
                    self.compiler.device,
                    self.pipeline,
                    std::ptr::null(),
                );
            }
        }
    }
}

pub(super) struct Batch<'a> {
    compiler: Compiler,
    layout: Handle,
    entries: Vec<(Job, &'a mut Handle)>,
}

impl<'a> Batch<'a> {
    pub(super) fn new(gpu: &Gpu) -> Self {
        Self {
            compiler: Compiler::new(gpu),
            layout: gpu.lighting.layout,
            entries: Vec::new(),
        }
    }

    pub(super) fn add(
        &mut self,
        target: &'a mut Handle,
        name: &'static str,
        code: &'static [u8],
        spec: Option<(u32, u32)>,
    ) {
        debug_assert!(target.is_null());
        self.entries.push((
            Job {
                compiler: self.compiler,
                layout: self.layout,
                name,
                code,
                spec,
                pipeline: std::ptr::null_mut(),
                error: None,
                elapsed: Duration::ZERO,
            },
            target,
        ));
    }

    pub(super) fn compile(mut self, timings: &mut Vec<(String, Duration)>) -> Result<(), String> {
        // Larger shaders first, so one slow compile does not monopolize the tail.
        let mut jobs: Vec<_> = self.entries.iter_mut().map(|(job, _)| job).collect();
        jobs.sort_unstable_by_key(|job| std::cmp::Reverse(job.code.len()));
        run(jobs, Job::build);
        // Report timings and the first error in declaration order. A failed
        // group publishes nothing, so an on-demand group remains retryable.
        for (job, _) in &mut self.entries {
            timings.push((job.name.to_owned(), job.elapsed));
            if let Some(error) = job.error.take() {
                return Err(error);
            }
        }
        for (mut job, target) in self.entries {
            *target = std::mem::replace(&mut job.pipeline, std::ptr::null_mut());
        }
        Ok(())
    }
}

fn run<T: Send>(jobs: Vec<T>, build: impl Fn(T) + Sync) {
    let count = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(MAX_COMPILERS)
        .min(jobs.len());
    let queue = Mutex::new(jobs.into_iter());
    let worker = || loop {
        let next = queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .next();
        let Some(job) = next else { break };
        build(job);
    };
    std::thread::scope(|scope| {
        for _ in 1..count {
            // When the OS refuses a thread, the caller can drain the same queue.
            if std::thread::Builder::new()
                .name("genos-pipeline".into())
                .spawn_scoped(scope, worker)
                .is_err()
            {
                break;
            }
        }
        worker();
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn each_pipeline_keeps_its_slot_and_builds_once() {
        let mut slots = [0_usize; 19];
        super::run(
            slots.iter_mut().enumerate().rev().collect(),
            |(index, slot)| *slot += index + 1,
        );
        assert_eq!(slots, std::array::from_fn(|i| i + 1));
    }
}
