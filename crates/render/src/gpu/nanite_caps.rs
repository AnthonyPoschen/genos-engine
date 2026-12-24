//! Vulkan physical-device probing and `vkCreateDevice` feature enabling for
//! Nanite ADR 0050 rasterization tiers (`DeviceRasterCaps`).

use std::ffi::{c_char, c_void, CStr};
use std::ptr::{from_mut, from_ref, null, null_mut};

use genos_scene::RasterPath;

use super::{extension_listed, GetProc, Gpu, Handle, Renderer};
use crate::nanite_raster::{select_raster_tier, ActiveRasterTier, DeviceRasterCaps};

const VK_API_VERSION_1_1: u32 = (1 << 22) | (1 << 12);
const VK_API_VERSION_1_2: u32 = (1 << 22) | (2 << 12);
const VK_API_VERSION_1_3: u32 = (1 << 22) | (3 << 12);

const VK_STYPE_PHYSICAL_DEVICE_FEATURES_2: i32 = 1_000_059_000;
const VK_STYPE_PHYSICAL_DEVICE_PROPERTIES_2: i32 = 1_000_059_001;
const VK_STYPE_PHYSICAL_DEVICE_SUBGROUP_PROPERTIES: i32 = 1_000_094_000;
const VK_STYPE_PHYSICAL_DEVICE_SHADER_ATOMIC_INT64_FEATURES: i32 = 1_000_180_000;
const VK_STYPE_PHYSICAL_DEVICE_SHADER_IMAGE_ATOMIC_INT64_FEATURES_EXT: i32 = 1_000_234_000;
const VK_STYPE_PHYSICAL_DEVICE_MESH_SHADER_FEATURES_EXT: i32 = 1_000_328_000;

const DEFAULT_SUBGROUP_SIZE: u32 = 32;

#[repr(C)]
struct PhysicalDeviceFeatures2 {
    s_type: i32,
    p_next: *mut c_void,
    features: [u32; 55],
}

#[repr(C)]
struct PhysicalDeviceProperties2 {
    s_type: i32,
    p_next: *mut c_void,
    properties: [u8; 1024],
}

#[repr(C)]
struct SubgroupProperties {
    s_type: i32,
    p_next: *mut c_void,
    subgroup_size: u32,
    supported_stages: u32,
    supported_operations: u32,
    quad_operations_in_all_stages: u32,
}

#[repr(C)]
struct AtomicInt64Features {
    s_type: i32,
    p_next: *const c_void,
    shader_buffer_int64_atomics: u32,
    shader_shared_int64_atomics: u32,
}

#[repr(C)]
struct ImageAtomicInt64Features {
    s_type: i32,
    p_next: *const c_void,
    shader_image_int64_atomics: u32,
    sparse_image_int64_atomics: u32,
}

#[repr(C)]
struct MeshShaderFeatures {
    s_type: i32,
    p_next: *const c_void,
    task_shader: u32,
    mesh_shader: u32,
    multiview_mesh_shader: u32,
    primitive_fragment_shading_rate_mesh_shader: u32,
    mesh_shader_queries: u32,
}

/// Select the highest Vulkan instance API version supported by the loader up to
/// Vulkan 1.3 (never below `floor`), so 1.1+/1.2+ device extensions such as
/// `VK_EXT_mesh_shader` satisfy Vulkan validation without breaking 1.0 loaders.
#[must_use]
pub(super) fn instance_api_version(get_instance: GetProc, floor: u32) -> u32 {
    type FnEnumVer = unsafe extern "system" fn(*mut u32) -> i32;
    // SAFETY: `vkEnumerateInstanceVersion` is a global command queried with a null instance.
    let proc = unsafe { get_instance(null_mut(), c"vkEnumerateInstanceVersion".as_ptr()) };
    if proc.is_null() {
        return floor;
    }
    let mut loader_version = 0_u32;
    // SAFETY: `proc` is `vkEnumerateInstanceVersion` and `loader_version` is a valid out pointer.
    let rc = unsafe {
        let enum_ver: FnEnumVer = std::mem::transmute(proc);
        enum_ver(from_mut(&mut loader_version))
    };
    if rc != 0 || loader_version < floor {
        return floor;
    }
    let capped = if loader_version >= VK_API_VERSION_1_3 {
        VK_API_VERSION_1_3
    } else if loader_version >= VK_API_VERSION_1_2 {
        VK_API_VERSION_1_2
    } else if loader_version >= VK_API_VERSION_1_1 {
        VK_API_VERSION_1_1
    } else {
        floor
    };
    capped.max(floor)
}

/// Owned `vkCreateDevice` `pNext` feature structs for Nanite raster tiers.
///
/// Keep this value alive on the stack until `vkCreateDevice` returns so that
/// every pointer in the chained `pNext` list remains valid.
pub(super) struct NaniteDeviceEnable {
    atomic_int64: Option<AtomicInt64Features>,
    image_atomic_int64: Option<ImageAtomicInt64Features>,
    mesh_shader: Option<MeshShaderFeatures>,
    caps: DeviceRasterCaps,
    draw_indirect_count: bool,
}

impl NaniteDeviceEnable {
    /// Probe the physical device and append any supported Nanite device
    /// extensions to `dev_exts`.
    pub(super) fn prepare(
        vk: (GetProc, Handle, Handle),
        has_props2: bool,
        prop_bytes: &[u8],
        shader_int64: bool,
        dev_exts: &mut Vec<*const c_char>,
        dev_listed: &[u8],
        dev_ext_count: u32,
    ) -> Self {
        let (get_instance, instance, physical) = vk;
        let api_version = read_u32_ne(prop_bytes, 0);
        let major = (api_version >> 22) & 0x7F;
        let minor = (api_version >> 12) & 0x3FF;
        let is_vk_1_2 = (major, minor) >= (1, 2);
        let is_vk_1_3 = (major, minor) >= (1, 3);

        let has_atomic_int64_ext =
            extension_listed(dev_listed, dev_ext_count, b"VK_KHR_shader_atomic_int64");
        let has_image_atomic_int64_ext =
            extension_listed(dev_listed, dev_ext_count, b"VK_EXT_shader_image_atomic_int64");
        let has_mesh_shader_ext =
            extension_listed(dev_listed, dev_ext_count, b"VK_EXT_mesh_shader");
        let has_draw_indirect_count_ext =
            extension_listed(dev_listed, dev_ext_count, b"VK_KHR_draw_indirect_count");
        let has_spirv_1_4_ext =
            extension_listed(dev_listed, dev_ext_count, b"VK_KHR_spirv_1_4");
        let has_float_controls_ext =
            extension_listed(dev_listed, dev_ext_count, b"VK_KHR_shader_float_controls");

        let query_atomic = has_atomic_int64_ext || is_vk_1_2;
        let queried = query_nanite_features(
            get_instance,
            instance,
            physical,
            has_props2,
            query_atomic,
            has_image_atomic_int64_ext,
            has_mesh_shader_ext,
        );

        let subgroup_size =
            query_subgroup_size(get_instance, instance, physical, has_props2, (major, minor) >= (1, 1));

        let atomic_int64_buffer = shader_int64 && queried.buffer_int64_atomics;
        let atomic_int64 = if atomic_int64_buffer && (has_atomic_int64_ext || is_vk_1_2) {
            if has_atomic_int64_ext {
                push_unique_ext(dev_exts, c"VK_KHR_shader_atomic_int64");
            }
            Some(AtomicInt64Features {
                s_type: VK_STYPE_PHYSICAL_DEVICE_SHADER_ATOMIC_INT64_FEATURES,
                p_next: null(),
                shader_buffer_int64_atomics: 1,
                shader_shared_int64_atomics: u32::from(queried.shared_int64_atomics),
            })
        } else {
            None
        };

        let atomic_int64_image =
            shader_int64 && has_image_atomic_int64_ext && queried.image_int64_atomics;
        let image_atomic_int64 = if atomic_int64_image {
            push_unique_ext(dev_exts, c"VK_EXT_shader_image_atomic_int64");
            Some(ImageAtomicInt64Features {
                s_type: VK_STYPE_PHYSICAL_DEVICE_SHADER_IMAGE_ATOMIC_INT64_FEATURES_EXT,
                p_next: null(),
                shader_image_int64_atomics: 1,
                sparse_image_int64_atomics: 0,
            })
        } else {
            None
        };

        let mesh_deps_ok =
            (has_spirv_1_4_ext && has_float_controls_ext) || is_vk_1_2;
        let mesh_enabled =
            has_mesh_shader_ext && mesh_deps_ok && queried.task_shader && queried.mesh_shader;
        let mesh_shader = if mesh_enabled {
            if !is_vk_1_2 {
                if has_float_controls_ext {
                    push_unique_ext(dev_exts, c"VK_KHR_shader_float_controls");
                }
                if has_spirv_1_4_ext {
                    push_unique_ext(dev_exts, c"VK_KHR_spirv_1_4");
                }
            }
            push_unique_ext(dev_exts, c"VK_EXT_mesh_shader");
            Some(MeshShaderFeatures {
                s_type: VK_STYPE_PHYSICAL_DEVICE_MESH_SHADER_FEATURES_EXT,
                p_next: null(),
                task_shader: 1,
                mesh_shader: 1,
                multiview_mesh_shader: 0,
                primitive_fragment_shading_rate_mesh_shader: 0,
                mesh_shader_queries: 0,
            })
        } else {
            None
        };

        let draw_indirect_count = if has_draw_indirect_count_ext {
            push_unique_ext(dev_exts, c"VK_KHR_draw_indirect_count");
            true
        } else {
            false
        };

        let caps = DeviceRasterCaps {
            vulkan_1_3: is_vk_1_3,
            mesh_shader: mesh_shader.is_some(),
            shader_int64,
            atomic_int64_buffer: atomic_int64.is_some(),
            atomic_int64_image: image_atomic_int64.is_some(),
            subgroup_size,
        };

        Self {
            atomic_int64,
            image_atomic_int64,
            mesh_shader,
            caps,
            draw_indirect_count,
        }
    }

    /// Link all enabled feature structs ahead of `tail` and return the new
    /// `pNext` head pointer for `VkDeviceCreateInfo`.
    pub(super) fn chain_onto(&mut self, tail: *const c_void) -> *const c_void {
        let mut head = tail;
        if let Some(ref mut atomic) = self.atomic_int64 {
            atomic.p_next = head;
            head = from_ref(atomic).cast();
        }
        if let Some(ref mut image_atomic) = self.image_atomic_int64 {
            image_atomic.p_next = head;
            head = from_ref(image_atomic).cast();
        }
        if let Some(ref mut mesh) = self.mesh_shader {
            mesh.p_next = head;
            head = from_ref(mesh).cast();
        }
        head
    }

    #[must_use]
    pub(super) const fn caps(&self) -> DeviceRasterCaps {
        self.caps
    }

    #[must_use]
    pub(super) const fn draw_indirect_count(&self) -> bool {
        self.draw_indirect_count
    }
}

#[derive(Default)]
struct QueriedFeatures {
    buffer_int64_atomics: bool,
    shared_int64_atomics: bool,
    image_int64_atomics: bool,
    task_shader: bool,
    mesh_shader: bool,
}

fn query_nanite_features(
    get_instance: GetProc,
    instance: Handle,
    physical: Handle,
    has_props2: bool,
    query_atomic: bool,
    query_image_atomic: bool,
    query_mesh: bool,
) -> QueriedFeatures {
    if !query_atomic && !query_image_atomic && !query_mesh {
        return QueriedFeatures::default();
    }
    let proc = load_instance_fn(
        get_instance,
        instance,
        has_props2,
        c"vkGetPhysicalDeviceFeatures2KHR",
        c"vkGetPhysicalDeviceFeatures2",
    );
    if proc.is_null() {
        return QueriedFeatures::default();
    }

    let mut atomic = AtomicInt64Features {
        s_type: VK_STYPE_PHYSICAL_DEVICE_SHADER_ATOMIC_INT64_FEATURES,
        p_next: null(),
        shader_buffer_int64_atomics: 0,
        shader_shared_int64_atomics: 0,
    };
    let mut image_atomic = ImageAtomicInt64Features {
        s_type: VK_STYPE_PHYSICAL_DEVICE_SHADER_IMAGE_ATOMIC_INT64_FEATURES_EXT,
        p_next: null(),
        shader_image_int64_atomics: 0,
        sparse_image_int64_atomics: 0,
    };
    let mut mesh = MeshShaderFeatures {
        s_type: VK_STYPE_PHYSICAL_DEVICE_MESH_SHADER_FEATURES_EXT,
        p_next: null(),
        task_shader: 0,
        mesh_shader: 0,
        multiview_mesh_shader: 0,
        primitive_fragment_shading_rate_mesh_shader: 0,
        mesh_shader_queries: 0,
    };

    let mut head: *mut c_void = null_mut();
    if query_atomic {
        atomic.p_next = head.cast_const();
        head = from_mut(&mut atomic).cast();
    }
    if query_image_atomic {
        image_atomic.p_next = head.cast_const();
        head = from_mut(&mut image_atomic).cast();
    }
    if query_mesh {
        mesh.p_next = head.cast_const();
        head = from_mut(&mut mesh).cast();
    }

    let mut features2 = PhysicalDeviceFeatures2 {
        s_type: VK_STYPE_PHYSICAL_DEVICE_FEATURES_2,
        p_next: head,
        features: [0_u32; 55],
    };

    type FnGetFeatures2 = unsafe extern "system" fn(Handle, *mut PhysicalDeviceFeatures2);
    // SAFETY: `proc` is a non-null `vkGetPhysicalDeviceFeatures2[KHR]` loaded from
    // `instance`, and every struct chained in `features2.p_next` lives on this stack
    // frame for the duration of the call.
    unsafe {
        let get_features2: FnGetFeatures2 = std::mem::transmute(proc);
        get_features2(physical, from_mut(&mut features2));
    }

    QueriedFeatures {
        buffer_int64_atomics: query_atomic && atomic.shader_buffer_int64_atomics != 0,
        shared_int64_atomics: query_atomic && atomic.shader_shared_int64_atomics != 0,
        image_int64_atomics: query_image_atomic && image_atomic.shader_image_int64_atomics != 0,
        task_shader: query_mesh && mesh.task_shader != 0,
        mesh_shader: query_mesh && mesh.mesh_shader != 0,
    }
}

fn query_subgroup_size(
    get_instance: GetProc,
    instance: Handle,
    physical: Handle,
    has_props2: bool,
    device_is_vk_1_1: bool,
) -> u32 {
    if !device_is_vk_1_1 {
        return DEFAULT_SUBGROUP_SIZE;
    }
    let proc = load_instance_fn(
        get_instance,
        instance,
        has_props2,
        c"vkGetPhysicalDeviceProperties2KHR",
        c"vkGetPhysicalDeviceProperties2",
    );
    if proc.is_null() {
        return DEFAULT_SUBGROUP_SIZE;
    }

    let mut subgroup = SubgroupProperties {
        s_type: VK_STYPE_PHYSICAL_DEVICE_SUBGROUP_PROPERTIES,
        p_next: null_mut(),
        subgroup_size: 0,
        supported_stages: 0,
        supported_operations: 0,
        quad_operations_in_all_stages: 0,
    };
    let mut props2 = PhysicalDeviceProperties2 {
        s_type: VK_STYPE_PHYSICAL_DEVICE_PROPERTIES_2,
        p_next: from_mut(&mut subgroup).cast(),
        properties: [0_u8; 1024],
    };

    type FnGetProps2 = unsafe extern "system" fn(Handle, *mut PhysicalDeviceProperties2);
    // SAFETY: `proc` is a non-null `vkGetPhysicalDeviceProperties2[KHR]` loaded from
    // `instance`, `props2.properties` exceeds `sizeof(VkPhysicalDeviceProperties)`, and
    // `subgroup` lives on this stack frame for the duration of the call.
    unsafe {
        let get_props2: FnGetProps2 = std::mem::transmute(proc);
        get_props2(physical, from_mut(&mut props2));
    }

    if subgroup.subgroup_size >= 4 {
        subgroup.subgroup_size
    } else {
        DEFAULT_SUBGROUP_SIZE
    }
}

fn load_instance_fn(
    get_instance: GetProc,
    instance: Handle,
    prefer_khr: bool,
    khr_name: &CStr,
    core_name: &CStr,
) -> *const c_void {
    let (first, second) = if prefer_khr {
        (khr_name, core_name)
    } else {
        (core_name, khr_name)
    };
    // SAFETY: `instance` is a live `VkInstance` and `first`/`second` are static NUL-terminated names.
    let p = unsafe { get_instance(instance, first.as_ptr()) };
    if !p.is_null() {
        return p;
    }
    // SAFETY: `instance` is a live `VkInstance` and `second` is a static NUL-terminated name.
    unsafe { get_instance(instance, second.as_ptr()) }
}

fn push_unique_ext(dev_exts: &mut Vec<*const c_char>, ext: &'static CStr) {
    let target = ext.to_bytes();
    let already = dev_exts.iter().any(|&ptr| {
        if ptr.is_null() {
            return false;
        }
        // SAFETY: every pointer in `dev_exts` comes from a static NUL-terminated extension name.
        unsafe { CStr::from_ptr(ptr).to_bytes() == target }
    });
    if !already {
        dev_exts.push(ext.as_ptr());
    }
}

fn read_u32_ne(bytes: &[u8], offset: usize) -> u32 {
    let Some(slice) = bytes.get(offset..offset + 4) else {
        return 0;
    };
    let Ok(arr) = <[u8; 4]>::try_from(slice) else {
        return 0;
    };
    u32::from_ne_bytes(arr)
}

impl Gpu {
    fn query_device_name(&self) -> String {
        type FnGetProps = unsafe extern "system" fn(Handle, *mut u8);
        // SAFETY: `vkGetPhysicalDeviceProperties` is a Vulkan 1.0 instance command.
        let proc =
            unsafe { (self.get_instance)(self.instance, c"vkGetPhysicalDeviceProperties".as_ptr()) };
        if proc.is_null() {
            return format!("{:?}", self.gpu_kind);
        }
        let mut props = [0_u8; 1024];
        // SAFETY: `proc` is `vkGetPhysicalDeviceProperties` and `props` exceeds `sizeof(VkPhysicalDeviceProperties)`.
        unsafe {
            let get_props: FnGetProps = std::mem::transmute(proc);
            get_props(self.physical, props.as_mut_ptr());
        }
        let raw_name = props
            .get(20..276)
            .and_then(|s| s.split(|&b| b == 0).next())
            .unwrap_or_default();
        let name = String::from_utf8_lossy(raw_name).trim().to_string();
        if name.is_empty() {
            format!("{:?}", self.gpu_kind)
        } else {
            name
        }
    }
}

impl Renderer {
    /// Probed and enabled Vulkan device capabilities for Nanite rasterization tiers.
    #[must_use]
    pub const fn nanite_raster_caps(&self) -> DeviceRasterCaps {
        self.gpu.nanite_caps
    }

    /// Active ADR 0050 rasterization tier for `requested` on this device.
    #[must_use]
    pub const fn nanite_active_tier(&self, requested: RasterPath) -> ActiveRasterTier {
        select_raster_tier(requested, self.gpu.nanite_caps, [true; 4])
    }

    /// Returns `true` when `VK_KHR_draw_indirect_count` was enabled on the device.
    #[must_use]
    pub const fn draw_indirect_count_supported(&self) -> bool {
        self.gpu.draw_indirect_count
    }

    /// Physical device name reported by `VkPhysicalDeviceProperties::deviceName`.
    #[must_use]
    pub fn device_name(&self) -> String {
        self.gpu.query_device_name()
    }
}
