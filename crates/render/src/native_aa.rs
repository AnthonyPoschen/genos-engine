// Optional SDK bridges live beside the executable. Never resolve a relative
// path from a game or scene directory.
pub(crate) fn native_library(mode: Antialias) -> Option<std::path::PathBuf> {
    let file = match (std::env::consts::ARCH, std::env::consts::OS, mode) {
        ("x86_64", "linux", Antialias::Dlaa) => "libgenos_dlaa.so",
        ("x86_64", "linux", Antialias::Fsr) => "libgenos_fsr.so",
        ("x86_64", "windows", Antialias::Dlaa) => "genos_dlaa.dll",
        _ => return None,
    };
    let path = std::env::current_exe().ok()?.with_file_name(file);
    path.is_file().then_some(path)
}

type NativeCreate = unsafe extern "C" fn(*mut Handle, Handle, Handle, Handle, u32, u32) -> i32;
type NativeEval = unsafe extern "C" fn(
    Handle,
    Handle,
    Handle,
    Handle,
    Handle,
    Handle,
    f32,
    f32,
    f32,
    f32,
    f32,
    f32,
    u32,
) -> i32;
type NativeDestroy = unsafe extern "C" fn(Handle);

struct NativeAa {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    library: Handle,
    context: Handle,
    create: NativeCreate,
    eval: NativeEval,
    destroy: NativeDestroy,
    images: [Image; 4],
    pipe: Handle,
    mode: Antialias,
}

#[cfg(target_os = "linux")]
extern "C" {
    fn dlclose(handle: Handle) -> i32;
}

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(name: *const u16) -> Handle;
    fn FreeLibrary(module: Handle) -> i32;
}

impl Drop for NativeAa {
    fn drop(&mut self) {
        // SAFETY: each context was created by this library and all work
        // using it retired before the renderer releases its targets.
        unsafe {
            if !self.context.is_null() {
                (self.destroy)(self.context);
            }
            #[cfg(target_os = "linux")]
            dlclose(self.library);
            #[cfg(target_os = "windows")]
            FreeLibrary(self.library);
        }
    }
}

impl NativeAa {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    fn open(mode: Antialias) -> Result<Self, String> {
        #[cfg(target_os = "linux")]
        use std::os::unix::ffi::OsStrExt;
        #[cfg(target_os = "windows")]
        use std::os::windows::ffi::OsStrExt;
        let path = native_library(mode)
            .ok_or_else(|| format!("missing {} adapter beside executable", mode.name()))?;
        #[cfg(target_os = "windows")]
        let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        #[cfg(target_os = "linux")]
        let name =
            std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        // SAFETY: only the engine's installed bridge is loaded. Its ABI is
        // defined by tools/native-aa. Keep the handle until context teardown.
        unsafe {
            #[cfg(target_os = "windows")]
            let library = LoadLibraryW(name.as_ptr());
            #[cfg(target_os = "linux")]
            let library = dlopen(name.as_ptr(), 2);
            if library.is_null() {
                return Err(format!("cannot load {}", path.display()));
            }
            let symbol = |suffix| {
                let key = format!("genos_{}_{suffix}\0", mode.name());
                #[cfg(target_os = "windows")]
                return GetProcAddress(library, key.as_ptr());
                #[cfg(target_os = "linux")]
                dlsym(library, key.as_ptr().cast())
            };
            let (create, eval, destroy) = (symbol("create"), symbol("eval"), symbol("destroy"));
            if create.is_null() || eval.is_null() || destroy.is_null() {
                #[cfg(target_os = "windows")]
                FreeLibrary(library);
                #[cfg(target_os = "linux")]
                dlclose(library);
                return Err(format!(
                    "missing native AA entry point in {}",
                    path.display()
                ));
            }
            Ok(Self {
                library,
                context: std::ptr::null_mut(),
                create: transmute::<NativeCreate>(create),
                eval: transmute::<NativeEval>(eval),
                destroy: transmute::<NativeDestroy>(destroy),
                images: std::array::from_fn(|_| Image::empty()),
                pipe: std::ptr::null_mut(),
                mode,
            })
        }
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    fn open(_: Antialias) -> Result<Self, String> {
        Err("native AA bridges require Linux or Windows x86_64".into())
    }
}

impl Renderer {
    /// Check NGX once per Vulkan device and require a compatible display format.
    pub fn supports_dlaa(&self) -> bool {
        let gpu = &self.gpu;
        Antialias::Dlaa.fxaa_layout(gpu.format).is_some()
            && *gpu.dlaa_supported.get_or_init(|| {
                if gpu.temporal.native.as_ref().is_some_and(|sdk| sdk.mode == Antialias::Dlaa) {
                    return true;
                }
                match gpu.create_native_context(Antialias::Dlaa) {
                    Ok(_) => true,
                    Err(error) => {
                        eprintln!("DLAA unavailable: {error}");
                        false
                    }
                }
            })
    }
}

impl Gpu {
    fn release_native_aa(&mut self) {
        if let Some(mut sdk) = self.temporal.native.take() {
            let mut images =
                std::mem::replace(&mut sdk.images, std::array::from_fn(|_| Image::empty()));
            let pipe = sdk.pipe;
            drop(sdk);
            for image in &mut images {
                self.destroy_image(image);
            }
            if !pipe.is_null() {
                unsafe {
                    (self.fns.destroy_pipeline)(self.device, pipe, std::ptr::null());
                }
            }
        }
    }

    fn create_native_context(&self, mode: Antialias) -> Result<NativeAa, String> {
        let mut sdk = NativeAa::open(mode)?;
        let (w, h) = (self.extent_w, self.extent_h);
        let status = unsafe {
            (sdk.create)(
                &mut sdk.context,
                self.instance,
                self.physical,
                self.device,
                w,
                h,
            )
        };
        if status != 0 {
            return Err(format!("{mode:?} initialization failed ({status})"));
        }
        Ok(sdk)
    }

    fn init_native_aa(&mut self) -> Result<(), String> {
        let mut sdk = self.create_native_context(self.antialias)?;
        let (w, h) = (self.extent_w, self.extent_h);
        sdk.pipe = self.make_aa_pipe(NATIVE_AA_SPV)?;
        // RGBA16F, R32F, RG16F, RGBA16F. All inputs are sampled, output is storage.
        for (i, format) in [97, 100, 83, 97].into_iter().enumerate() {
            match self.make_image(format, if i == 3 { 0x8 | 0x1 } else { 0x4 | 0x2 }, 1, w, h) {
                Ok(image) => sdk.images[i] = image,
                Err(error) => {
                    self.temporal.native = Some(sdk);
                    self.release_native_aa();
                    return Err(error);
                }
            }
        }
        self.temporal.native = Some(sdk);
        Ok(())
    }

    fn dispatch_native_aa(&mut self, slot: usize, layout: [u32; 2]) -> Result<(), String> {
        if self
            .temporal
            .native
            .as_ref()
            .is_some_and(|sdk| sdk.mode != self.antialias)
        {
            self.idle_device();
            self.release_native_aa();
        }
        if self.temporal.native.is_none() {
            self.init_native_aa()?;
        }
        let sdk = self
            .temporal
            .native
            .as_ref()
            .ok_or("missing native AA context")?;
        let mut pc = self.temporal.push;
        let (w, h) = (self.extent_w, self.extent_h);
        pc[..4].copy_from_slice(&[w, h, layout[0], layout[1]]);
        let color = self.temporal.history[1 - slot].buffer;
        let geo = self.temporal.history[slot].buffer;
        let [rgb, depth, motion, output] = sdk.images.each_ref().map(|image| image.image);
        // Flights share the SDK context and scratch space on the graphics queue.
        self.memory_barrier(0x1800, 0x1800, 0x1040, 0x1860);
        self.run_aa_pipe(slot, sdk.pipe, &pc);
        self.memory_barrier(0x800, 0x1000, 0x40, 0x800);
        for (image, buffer, offset) in [
            (rgb, color, 0),
            (depth, geo, 0),
            (motion, geo, u64::from(w) * u64::from(h) * 4),
        ] {
            self.image_barrier(image, 0, 7, 0x800, 0x1000, 0, 0x1000);
            self.copy_image_buffer(image, 7, buffer, w, h, false, offset);
            self.image_barrier(image, 7, 5, 0x1000, 0x800, 0x1000, 0x20);
        }
        self.image_barrier(output, 0, 1, 0x1000, 0x800, 0, 0x40);
        let f = |index: usize| f32::from_bits(pc[index]);
        let reset = u32::from(f(31) == 0.);
        let status = unsafe {
            (sdk.eval)(
                sdk.context,
                self.cmd,
                rgb,
                depth,
                motion,
                output,
                -f(11),
                -f(15),
                self.frame_dt * 1000.,
                f(23),
                f(27),
                2. * f(7).atan(),
                reset,
            )
        };
        if status != 0 {
            return Err(format!("{:?} evaluation failed ({status})", self.antialias));
        }
        self.image_barrier(output, 1, 6, 0x800, 0x1000, 0x40, 0x800);
        self.copy_image_buffer(output, 6, color, w, h, true, 0);
        self.buffer_barrier(color, 0x1000, 0x800, 0x1000, 0x20);
        pc[23] = (-f32::from_bits(pc[23])).to_bits();
        self.run_aa_pipe(slot, sdk.pipe, &pc);
        Ok(())
    }
}

// VkPhysicalDeviceBufferDeviceAddressFeatures. NGX also requires both NVX
// extensions and push descriptors. Leave non-NVIDIA device creation alone.
#[repr(C)]
struct NativeAddress {
    s_type: u32,
    next: *const c_void,
    address: u32,
    capture: u32,
    multi_device: u32,
}

impl NativeAddress {
    fn enable(extensions: &mut Vec<*const c_char>, listed: &[u8], count: u32) -> Option<Self> {
        let names = [
            c"VK_NVX_binary_import",
            c"VK_NVX_image_view_handle",
            c"VK_KHR_buffer_device_address",
            c"VK_KHR_push_descriptor",
        ];
        if native_library(Antialias::Dlaa).is_none()
            || !names.iter().all(|name| extension_listed(listed, count, name.to_bytes()))
        {
            return None;
        }
        extensions.extend(names.map(std::ffi::CStr::as_ptr));
        Some(Self {
            s_type: 1_000_257_000,
            next: std::ptr::null(),
            address: 1,
            capture: 0,
            multi_device: 0,
        })
    }
}
