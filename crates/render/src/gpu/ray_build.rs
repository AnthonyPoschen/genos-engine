//! Vulkan device builds for the landscape's shared triangle meshes and instances.

use crate::landscape::RayScene;
use std::ffi::{c_void, CStr};
use std::mem::transmute;
use std::ptr::{from_mut, from_ref, null, null_mut};
use std::{collections::HashMap, sync::Arc};

use super::super::{check, pod_slice, ray_caps::RayBuffer, Buffer, Fn2, Gpu, Handle, Memory, Pfn};

const TOP_LEVEL: u32 = 0;
const BOTTOM_LEVEL: u32 = 1;
const BUILD_INPUT: u32 = 0x0008_0000;
const AS_STORAGE: u32 = 0x0010_0000;
const AS_BUILD: u32 = 0x0200_0000;
const AS_READ: u32 = 0x0020_0000;
const AS_WRITE: u32 = 0x0040_0000;
const AS_ALIGNMENT: u64 = 256;
const VERTEX_BYTES: u64 = 12;
const TRIANGLES: u32 = 0;
const INSTANCES: u32 = 2;
const OPAQUE: u32 = 1;
const TRIM_MASK: u8 = 2;
const TRIM_BIT: u32 = 1 << 16;
const DISABLE_FACING_CULL: u32 = 1;
const PREFER_FAST_TRACE: u32 = 4;
const R32G32B32_SFLOAT: u32 = 106;
const NO_INDICES: u32 = 1_000_165_000;
const TRANSFER: u32 = 0x1000;
const TRANSFER_WRITE: u32 = 0x1000;
const SHADER_READ: u32 = 0x20;
const COMPUTE: u32 = 0x800;

#[repr(C)]
#[derive(Clone, Copy)]
struct Triangles {
    s_type: i32,
    next: *const c_void,
    format: u32,
    vertices: u64,
    stride: u64,
    max_vertex: u32,
    index_type: u32,
    indices: u64,
    transform: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Instances {
    s_type: i32,
    next: *const c_void,
    pointers: u32,
    data: u64,
}

#[repr(C)]
union GeometryData {
    triangles: Triangles,
    instances: Instances,
}

#[repr(C)]
struct Geometry {
    s_type: i32,
    next: *const c_void,
    kind: u32,
    data: GeometryData,
    flags: u32,
}

#[repr(C)]
struct BuildInfo {
    s_type: i32,
    next: *const c_void,
    kind: u32,
    flags: u32,
    mode: u32,
    source: Handle,
    destination: Handle,
    count: u32,
    geometry: *const Geometry,
    geometries: *const *const Geometry,
    scratch: u64,
}

#[repr(C)]
struct CreateInfo {
    s_type: i32,
    next: *const c_void,
    flags: u32,
    buffer: Handle,
    offset: u64,
    size: u64,
    kind: u32,
    address: u64,
}

#[repr(C)]
struct AddressInfo {
    s_type: i32,
    next: *const c_void,
    handle: Handle,
}

#[repr(C)]
struct Sizes {
    s_type: i32,
    next: *mut c_void,
    storage: u64,
    update: u64,
    scratch: u64,
}

#[repr(C)]
struct Instance {
    transform: [f32; 12],
    index_mask: u32,
    offset_flags: u32,
    reference: u64,
}

const _: () = assert!(size_of::<Instance>() == 64);

type GetSizes = unsafe extern "system" fn(Handle, u32, *const BuildInfo, *const u32, *mut Sizes);
type Create =
    unsafe extern "system" fn(Handle, *const CreateInfo, *const c_void, *mut Handle) -> i32;
type GetAddress = unsafe extern "system" fn(Handle, *const AddressInfo) -> u64;
type CmdBuild = unsafe extern "system" fn(Handle, u32, *const BuildInfo, *const *const [u32; 4]);

#[derive(Clone, Copy)]
struct Commands {
    sizes: GetSizes,
    create: Create,
    destroy: Fn2,
    address: GetAddress,
    build: CmdBuild,
}

impl Commands {
    fn load(gpu: &Gpu) -> Result<Self, String> {
        let proc = |name: &CStr| {
            // SAFETY: The device is live and the name is nul-terminated.
            let p = unsafe { (gpu.get_device)(gpu.device, name.as_ptr()) };
            if p.is_null() {
                Err(format!("missing {name:?}"))
            } else {
                Ok(p)
            }
        };
        // SAFETY: Each non-null entry point has the corresponding VK_KHR_acceleration_structure ABI.
        unsafe {
            Ok(Self {
                sizes: transmute::<Pfn, GetSizes>(proc(
                    c"vkGetAccelerationStructureBuildSizesKHR",
                )?),
                create: transmute::<Pfn, Create>(proc(c"vkCreateAccelerationStructureKHR")?),
                destroy: transmute::<Pfn, Fn2>(proc(c"vkDestroyAccelerationStructureKHR")?),
                address: transmute::<Pfn, GetAddress>(proc(
                    c"vkGetAccelerationStructureDeviceAddressKHR",
                )?),
                build: transmute::<Pfn, CmdBuild>(proc(c"vkCmdBuildAccelerationStructuresKHR")?),
            })
        }
    }
}

#[repr(C)]
struct Limits {
    s_type: i32,
    next: *mut c_void,
    geometries: u64,
    instances: u64,
    primitives: u64,
    descriptor_limits: [u32; 4],
    alignment: u32,
}

fn limits(gpu: &Gpu) -> Result<(Limits, u64), String> {
    const VULKAN_1_3: u32 = (1 << 22) | (3 << 12);
    #[repr(C)]
    struct AllocationLimits {
        s_type: i32,
        next: *mut c_void,
        per_set: u32,
        max_allocation: u64,
    }
    #[repr(C)]
    struct BufferLimits {
        s_type: i32,
        next: *mut c_void,
        max_buffer: u64,
    }
    #[repr(C)]
    struct Properties {
        s_type: i32,
        next: *mut c_void,
        device: [u32; 256],
    }
    type Query = unsafe extern "system" fn(Handle, *mut Properties);
    let mut allocations = AllocationLimits {
        s_type: 1_000_168_000,
        next: null_mut(),
        per_set: 0,
        max_allocation: 0,
    };
    let mut limits = Limits {
        s_type: 1_000_150_014,
        next: from_mut(&mut allocations).cast(),
        geometries: 0,
        instances: 0,
        primitives: 0,
        descriptor_limits: [0; 4],
        alignment: 0,
    };
    let mut props = Properties {
        s_type: 1_000_059_001,
        next: from_mut(&mut limits).cast(),
        device: [0; 256],
    };
    // SAFETY: Both entry points take VkPhysicalDeviceProperties2. The inline properties
    // storage exceeds sizeof(VkPhysicalDeviceProperties) and the chain outlives the call.
    unsafe {
        let mut proc = (gpu.get_instance)(gpu.instance, c"vkGetPhysicalDeviceProperties2".as_ptr());
        if proc.is_null() {
            proc = (gpu.get_instance)(gpu.instance, c"vkGetPhysicalDeviceProperties2KHR".as_ptr());
        }
        if proc.is_null() {
            return Err("missing vkGetPhysicalDeviceProperties2".into());
        }
        let query = transmute::<Pfn, Query>(proc);
        query(gpu.physical, from_mut(&mut props));
        if props.device[0] >= VULKAN_1_3 {
            let mut buffers = BufferLimits {
                s_type: 1_000_413_001,
                next: null_mut(),
                max_buffer: 0,
            };
            props.next = from_mut(&mut buffers).cast();
            query(gpu.physical, from_mut(&mut props));
            allocations.max_allocation = allocations.max_allocation.min(buffers.max_buffer);
        }
    }
    if limits.geometries == 0 || !limits.alignment.is_power_of_two() {
        return Err("invalid acceleration structure limits".into());
    }
    limits.next = null_mut();
    Ok((limits, allocations.max_allocation))
}

pub(super) struct Meshes {
    pub(super) geometry: u64,
    pub(super) indices: Arc<HashMap<usize, usize>>,
    pub(super) triangles: usize,
    addresses: Vec<u64>,
    handles: Vec<Handle>,
    commands: Commands,
    storage: RayBuffer,
}

impl Meshes {
    pub(super) fn destroy(mut self, gpu: &Gpu) {
        for handle in self.handles.drain(..) {
            // SAFETY: The retired TLAS no longer references these meshes.
            unsafe { (self.commands.destroy)(gpu.device, handle, null()) };
        }
        self.storage.release(gpu);
    }
}

pub(super) struct Built {
    pub(super) address: u64,
    pub(super) meshes: Meshes,
    top: Handle,
    storage: RayBuffer,
    staging: Buffer,
    inputs: RayBuffer,
    scratch: RayBuffer,
}

impl Built {
    pub(super) fn bytes(&self) -> (u64, u64) {
        let retained = self.storage.size() + self.meshes.storage.size();
        let total = retained + self.staging.size + self.inputs.size() + self.scratch.size();
        (retained, total)
    }

    pub(super) fn release_inputs(&mut self, gpu: &Gpu) {
        gpu.destroy_buffer(&mut self.staging);
        self.inputs.release(gpu);
        self.scratch.release(gpu);
    }

    pub(super) fn retire(mut self, gpu: &Gpu) -> Meshes {
        if !self.top.is_null() {
            // SAFETY: The flight fence has signaled or this build was never submitted.
            unsafe { (self.meshes.commands.destroy)(gpu.device, self.top, null()) };
        }
        self.storage.release(gpu);
        self.release_inputs(gpu);
        self.meshes
    }

    pub(super) fn destroy(self, gpu: &Gpu) {
        self.retire(gpu).destroy(gpu);
    }
}

fn add(x: u64, y: u64) -> Result<u64, String> {
    x.checked_add(y)
        .ok_or_else(|| "acceleration structure address overflow".into())
}

fn align(value: u64, alignment: u64) -> Result<u64, String> {
    Ok(add(value, alignment - 1)? & !(alignment - 1))
}

pub(super) fn build(
    gpu: &Gpu,
    scene: &RayScene,
    resident: Option<Meshes>,
) -> Result<Built, String> {
    let meshes = match resident {
        Some(meshes) if Arc::ptr_eq(&meshes.indices, &scene.indices) => meshes,
        other => {
            if let Some(unused) = other {
                unused.destroy(gpu);
            }
            if scene.meshes.is_empty() {
                return Err("ray mesh references expired".into());
            }
            Meshes {
                geometry: scene.geometry,
                indices: scene.indices.clone(),
                triangles: scene.vertices.len() / 3,
                addresses: Vec::with_capacity(scene.meshes.len()),
                handles: Vec::with_capacity(scene.meshes.len()),
                commands: Commands::load(gpu)?,
                storage: RayBuffer::empty(),
            }
        }
    };
    let mut built = Built {
        address: 0,
        meshes,
        top: null_mut(),
        storage: RayBuffer::empty(),
        staging: Buffer::empty(),
        inputs: RayBuffer::empty(),
        scratch: RayBuffer::empty(),
    };
    if let Err(err) = prepare(gpu, &mut built, scene) {
        built.destroy(gpu);
        return Err(err);
    }
    Ok(built)
}

fn prepare(gpu: &Gpu, built: &mut Built, scene: &RayScene) -> Result<(), String> {
    let commands = built.meshes.commands;
    let vertices = &scene.vertices;
    let meshes = &scene.meshes;
    let placements = &scene.placements;
    let (limits, max_allocation) = limits(gpu)?;
    let count = u32::try_from(placements.len()).map_err(|_| "too many ray instances")?;
    let vertices_len = u32::try_from(vertices.len()).map_err(|_| "too many ray vertices")?;
    let mesh_count = u32::try_from(meshes.len()).map_err(|_| "too many ray meshes")?;
    if count == 0 || u64::from(count) > limits.instances {
        return Err("empty ray scene or instance limit exceeded".into());
    }
    let vertex_offset = u64::from(count) * 64;
    let bytes = add(vertex_offset, u64::from(vertices_len) * VERTEX_BYTES)?;
    if bytes > max_allocation {
        return Err(format!(
            "ray input exceeds device allocation limit: {bytes} bytes"
        ));
    }
    let (input, base) = gpu.ray_buffer(bytes, BUILD_INPUT | 2)?;
    built.inputs = input;
    if base == 0 || base % 16 != 0 {
        return Err("misaligned ray instance address".into());
    }
    add(base, bytes)?;
    let mut geometries = Vec::with_capacity(meshes.len() + 1);
    let mut ranges = Vec::with_capacity(meshes.len() + 1);
    for mesh in meshes {
        let len = mesh.end.saturating_sub(mesh.start);
        if len == 0
            || len % 3 != 0
            || mesh.end > vertices_len
            || u64::from(len / 3) > limits.primitives
        {
            return Err("invalid ray mesh or triangle limit exceeded".into());
        }
        let triangles = Triangles {
            s_type: 1_000_150_005,
            next: null(),
            format: R32G32B32_SFLOAT,
            vertices: base + vertex_offset + u64::from(mesh.start) * VERTEX_BYTES,
            stride: VERTEX_BYTES,
            max_vertex: len - 1,
            index_type: NO_INDICES,
            indices: 0,
            transform: 0,
        };
        geometries.push(Geometry {
            s_type: 1_000_150_006,
            next: null(),
            kind: TRIANGLES,
            data: GeometryData { triangles },
            flags: OPAQUE,
        });
        ranges.push([len / 3, 0, 0, 0]);
    }
    let instances = Instances {
        s_type: 1_000_150_004,
        next: null(),
        pointers: 0,
        data: base,
    };
    geometries.push(Geometry {
        s_type: 1_000_150_006,
        next: null(),
        kind: INSTANCES,
        data: GeometryData { instances },
        flags: 0,
    });
    ranges.push([count, 0, 0, 0]);
    let alignment = u64::from(limits.alignment);
    let mut builds = Vec::with_capacity(geometries.len());
    let mut layout = Vec::with_capacity(geometries.len());
    let mut storage_bytes = 0;
    let mut top_bytes = 0;
    let mut scratch_bytes = 0;
    for (geometry, range) in geometries.iter().zip(&ranges) {
        let top = geometry.kind == INSTANCES;
        let mut info = BuildInfo {
            s_type: 1_000_150_000,
            next: null(),
            kind: if top { TOP_LEVEL } else { BOTTOM_LEVEL },
            flags: PREFER_FAST_TRACE,
            mode: 0,
            source: null_mut(),
            destination: null_mut(),
            count: 1,
            geometry: from_ref(geometry),
            geometries: null(),
            scratch: if top { 0 } else { scratch_bytes },
        };
        let mut sizes = Sizes {
            s_type: 1_000_150_020,
            next: null_mut(),
            storage: 0,
            update: 0,
            scratch: 0,
        };
        // SAFETY: Each device build describes one stable geometry and one primitive count.
        unsafe {
            (commands.sizes)(
                gpu.device,
                1,
                from_ref(&info),
                range.as_ptr(),
                from_mut(&mut sizes),
            );
        }
        if sizes.storage == 0 {
            return Err("invalid acceleration structure size".into());
        }
        if top {
            top_bytes = sizes.storage;
            layout.push((0, top_bytes));
        } else {
            layout.push((storage_bytes, sizes.storage));
            storage_bytes = align(add(storage_bytes, sizes.storage)?, AS_ALIGNMENT)?;
        }
        if sizes.scratch == 0 {
            info.scratch = 0;
        }
        scratch_bytes = scratch_bytes.max(align(add(info.scratch, sizes.scratch)?, alignment)?);
        builds.push(info);
    }
    let padded = add(scratch_bytes.max(1), alignment - 1)?;
    if storage_bytes.max(top_bytes).max(padded) > max_allocation {
        return Err(format!("acceleration structure exceeds device allocation limit: meshes={storage_bytes} instances={top_bytes} scratch={padded}"));
    }
    if mesh_count != 0 {
        built.meshes.storage = gpu.ray_buffer(storage_bytes, AS_STORAGE)?.0;
    }
    built.storage = gpu.ray_buffer(top_bytes, AS_STORAGE)?.0;
    let (scratch, address) = gpu.ray_buffer(padded, 0x20)?;
    built.scratch = scratch;
    let start = align(address, alignment)?;
    add(start, scratch_bytes)?;
    for (info, (offset, size)) in builds.iter_mut().zip(layout) {
        let create = CreateInfo {
            s_type: 1_000_150_017,
            next: null(),
            flags: 0,
            buffer: if info.kind == TOP_LEVEL {
                built.storage.handle()
            } else {
                built.meshes.storage.handle()
            },
            offset,
            size,
            kind: info.kind,
            address: 0,
        };
        let mut handle = null_mut();
        // SAFETY: The storage range fits the buffer and is disjoint from all previous builds.
        unsafe {
            check(
                (commands.create)(gpu.device, from_ref(&create), null(), from_mut(&mut handle)),
                "create acceleration structure",
            )?;
        }
        if info.kind == TOP_LEVEL {
            built.top = handle;
        } else {
            built.meshes.handles.push(handle);
        }
        info.destination = handle;
        info.scratch += start;
        let query = AddressInfo {
            s_type: 1_000_150_002,
            next: null(),
            handle,
        };
        // SAFETY: The new handle refers to device-addressable bound storage.
        let address = unsafe { (commands.address)(gpu.device, from_ref(&query)) };
        if address == 0 {
            return Err("null acceleration structure address".into());
        }
        if info.kind == TOP_LEVEL {
            built.address = address;
        } else {
            built.meshes.addresses.push(address);
        }
    }
    let mut packed = Vec::with_capacity(placements.len());
    for &(transform, index, mask, owner) in placements {
        let reference = *built
            .meshes
            .addresses
            .get(index)
            .ok_or("missing ray mesh")?;
        let custom_index = u32::from(owner) | if mask == TRIM_MASK { TRIM_BIT } else { 0 };
        packed.push(Instance {
            transform,
            index_mask: (u32::from(mask) << 24) | custom_index,
            offset_flags: DISABLE_FACING_CULL << 24,
            reference,
        });
    }
    built.staging = gpu.make_buffer(bytes, 1, Memory::Staging)?;
    gpu.write_buffer(&built.staging, pod_slice(&packed))?;
    if !vertices.is_empty() {
        gpu.write_buffer_at(&built.staging, vertex_offset, pod_slice(vertices))?;
    }
    let pointers: Vec<_> = ranges.iter().map(from_ref).collect();
    let top = meshes.len();
    let copy = [0, 0, bytes];
    // SAFETY: No fallible operations follow the first recorded command. All input and
    // scratch allocations live through submission. Each BLAS has a disjoint scratch
    // range. The TLAS reuses scratch only after the BLAS dependency.
    unsafe {
        (gpu.fns.cmd_copy_buffer)(
            gpu.cmd,
            built.staging.buffer,
            built.inputs.handle(),
            1,
            copy.as_ptr().cast(),
        );
        gpu.oracle_barrier(gpu.cmd, TRANSFER, AS_BUILD, TRANSFER_WRITE, SHADER_READ);
        if mesh_count != 0 {
            (commands.build)(gpu.cmd, mesh_count, builds.as_ptr(), pointers.as_ptr());
        }
        gpu.oracle_barrier(gpu.cmd, AS_BUILD, AS_BUILD, AS_WRITE, AS_READ | AS_WRITE);
        (commands.build)(gpu.cmd, 1, builds[top..].as_ptr(), pointers[top..].as_ptr());
        gpu.oracle_barrier(gpu.cmd, AS_BUILD, COMPUTE, AS_WRITE, AS_READ);
    }
    Ok(())
}
