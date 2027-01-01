use super::{enable_ngx_extensions, extension_listed, Buffer, GetProc, Gpu, Handle, Memory};
use std::ffi::{c_char, c_void, CStr};
use std::ptr::{from_mut, from_ref, null, null_mut};

const VULKAN_1_2: u32 = (1 << 22) | (2 << 12);
const SHADER_DEVICE_ADDRESS: u32 = 0x0002_0000;
const RAY_EXTENSIONS: [&CStr; 3] = [
    c"VK_KHR_deferred_host_operations",
    c"VK_KHR_acceleration_structure",
    c"VK_KHR_ray_query",
];

// Vulkan feature records have a common header followed by VkBool32 fields.
#[repr(C)]
struct Features<const N: usize> {
    s_type: u32,
    next: *mut c_void,
    bits: [u32; N],
}

impl<const N: usize> Features<N> {
    fn new(s_type: u32) -> Self {
        Self {
            s_type,
            next: null_mut(),
            bits: [0; N],
        }
    }

    fn chain(&mut self, next: *mut c_void) -> *mut c_void {
        self.next = next;
        from_mut(self).cast()
    }
}

pub(super) struct DeviceFeatures {
    pub(super) ngx: bool,
    pub(super) ray: bool,
    address: Features<3>,
    acceleration: Features<5>,
    query: Features<1>,
}

impl DeviceFeatures {
    pub(super) fn prepare(
        vk: (GetProc, Handle, Handle),
        api: u32,
        properties: &[u8],
        extensions: &mut Vec<*const c_char>,
        listed: &[u8],
        count: u32,
    ) -> Self {
        let ngx = enable_ngx_extensions(extensions, listed, count);
        let device_api = properties
            .first_chunk()
            .copied()
            .map_or(0, u32::from_ne_bytes);
        let ray = api.min(device_api) >= VULKAN_1_2
            && RAY_EXTENSIONS
                .iter()
                .all(|name| extension_listed(listed, count, name.to_bytes()))
            && Self::supported(vk);
        if ray {
            extensions.extend(RAY_EXTENSIONS.map(CStr::as_ptr));
        }
        Self::new(ngx, ray)
    }

    fn new(ngx: bool, ray: bool) -> Self {
        Self {
            ngx,
            ray,
            address: Features::new(1_000_257_000),
            acceleration: Features::new(1_000_150_013),
            query: Features::new(1_000_348_013),
        }
    }

    fn supported((get_instance, instance, physical): (GetProc, Handle, Handle)) -> bool {
        type Query = unsafe extern "system" fn(Handle, *mut Features<55>);
        // SAFETY: the selected instance supports Vulkan 1.2 or later.
        let raw = unsafe { get_instance(instance, c"vkGetPhysicalDeviceFeatures2".as_ptr()) };
        if raw.is_null() {
            return false;
        }
        let mut caps = Self::new(false, true);
        let mut features = Features::new(1_000_059_000);
        features.next = caps.link();
        // SAFETY: vkGetPhysicalDeviceFeatures2 writes the requested feature
        // records in place. All four records stay live through the call.
        unsafe {
            let query: Query = std::mem::transmute(raw);
            query(physical, from_mut(&mut features));
        }
        caps.address.bits[0] != 0 && caps.acceleration.bits[0] != 0 && caps.query.bits[0] != 0
    }

    fn link(&mut self) -> *mut c_void {
        let address = self.address.chain(null_mut());
        let acceleration = self.acceleration.chain(address);
        self.query.chain(acceleration)
    }

    pub(super) fn chain(&mut self) -> *const c_void {
        self.address.bits[0] = 1;
        if self.ray {
            self.acceleration.bits[0] = 1;
            self.query.bits[0] = 1;
            self.link()
        } else if self.ngx {
            from_ref(&self.address).cast()
        } else {
            null()
        }
    }
}

#[repr(C)]
pub(super) struct AllocationFlags {
    s_type: u32,
    next: *const c_void,
    flags: u32,
    device_mask: u32,
}

impl AllocationFlags {
    pub(super) fn for_usage(usage: u32) -> Option<Self> {
        const DEVICE_ADDRESS: u32 = 2;
        (usage & SHADER_DEVICE_ADDRESS != 0).then_some(Self {
            s_type: 1_000_060_000,
            next: null(),
            flags: DEVICE_ADDRESS,
            device_mask: 0,
        })
    }
}

pub(super) struct RayBuffer {
    allocation: Buffer,
    charged: u64,
}

impl RayBuffer {
    pub(super) fn empty() -> Self {
        Self {
            allocation: Buffer::empty(),
            charged: 0,
        }
    }

    pub(super) fn handle(&self) -> Handle {
        self.allocation.buffer
    }

    pub(super) fn size(&self) -> u64 {
        self.allocation.size
    }

    pub(super) fn release(&mut self, gpu: &Gpu) {
        let memory = std::mem::replace(&mut self.allocation.memory, null_mut());
        gpu.destroy_buffer(&mut self.allocation);
        gpu.release_device(memory, std::mem::take(&mut self.charged));
    }
}

impl Gpu {
    #[track_caller]
    pub(super) fn ray_buffer(&self, size: u64, usage: u32) -> Result<(RayBuffer, u64), String> {
        #[repr(C)]
        struct AddressInfo {
            s_type: u32,
            next: *const c_void,
            buffer: Handle,
        }
        type Address = unsafe extern "system" fn(Handle, *const AddressInfo) -> u64;
        // SAFETY: the device is live and the command name is nul-terminated.
        let raw = unsafe { (self.get_device)(self.device, c"vkGetBufferDeviceAddress".as_ptr()) };
        if raw.is_null() {
            return Err("vkGetBufferDeviceAddress unavailable".into());
        }
        let allocation = self.make_buffer_queues(
            size, usage | SHADER_DEVICE_ADDRESS, Memory::Device, &self.light_families(),
        )?;
        // Match alloc_with_usage. A retry may evict unrelated texture pages,
        // so a before/after delta of the whole ledger can lose this charge.
        let charged = if self.last_memory_flags.get() & 1 != 0 {
            allocation.size
        } else {
            0
        };
        let mut buffer = RayBuffer {
            allocation,
            charged,
        };
        let info = AddressInfo {
            s_type: 1_000_244_001,
            next: null(),
            buffer: buffer.handle(),
        };
        // SAFETY: vkGetBufferDeviceAddress receives a bound buffer and
        // both the buffer and its memory request device addressing.
        let address = unsafe {
            let get: Address = std::mem::transmute(raw);
            get(self.device, from_ref(&info))
        };
        if address == 0 {
            buffer.release(self);
            return Err("zero Vulkan buffer device address".into());
        }
        Ok((buffer, address))
    }
}
