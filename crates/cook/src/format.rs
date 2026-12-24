//! The `.gcook` record, version 3. Little-endian.
//!
//! `GCK1`, version, asset id, settings hash, inputs (uri, SHA-256), then the
//! meshes, the instances, the unsupported notes, and the Nanite cluster DAGs,
//! then a SHA-256 of every byte before it. A record of another version, or one
//! whose trailer does not match, is not returned.
//!
//! Each mesh stores its LOD chain after the name: level count, then each
//! level's object-space error in metres and that level's primitives. Level 0
//! is the imported mesh and its error is 0. Version 3 appends one [`ClusterDag`]
//! per mesh after the notes.

use genos_load::{
    sha256, AssemblyPartRef, BackfaceCone, BoundingSphere, ClusterDag, ClusterGroup, ClusterHeader,
    ClusterLimits, ClusterPage, CookedWindBone, GltfMesh, MeshInstance, Primitive,
};

use crate::{CookError, Cooked, CookedMesh};

pub const MAGIC: &[u8; 4] = b"GCK1";
/// The one `.gcook` version. Defined on the loader; the cook writes the same word.
pub use genos_load::GCOOK_VERSION as FORMAT_VERSION;
const NONE: u32 = u32::MAX;

/// One file the cook read. The source itself has an empty `uri`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    pub uri: String,
    pub hash: [u8; 32],
}

pub(crate) struct Header {
    pub settings: [u8; 32],
    pub inputs: Vec<Input>,
}

#[must_use]
pub fn encode(c: &Cooked) -> Vec<u8> {
    let mut w = W(Vec::new());
    w.0.extend_from_slice(MAGIC);
    w.u32(FORMAT_VERSION);
    w.0.extend_from_slice(&c.asset_id);
    w.0.extend_from_slice(&c.settings);
    w.len(c.inputs.len());
    for input in &c.inputs {
        w.str(&input.uri);
        w.0.extend_from_slice(&input.hash);
    }
    w.len(c.meshes.len());
    for m in &c.meshes {
        w.0.extend_from_slice(&m.bake_key.to_le_bytes());
        w.opt_str(m.mesh.name.as_deref());
        let lods = crate::lod::levels_of(m);
        w.len(lods.len());
        for lod in &lods {
            w.u32(lod.error_m.to_bits());
            w.len(lod.primitives.len());
            for p in &lod.primitives {
                w.primitive(p);
            }
        }
    }
    w.len(c.instances.len());
    for i in &c.instances {
        w.len(i.mesh);
        w.opt_str(i.node_name.as_deref());
        i.transform.iter().for_each(|&v| w.u32(v.to_bits()));
    }
    w.len(c.unsupported.len());
    c.unsupported.iter().for_each(|s| w.str(s));
    w.len(c.cluster_dags.len());
    for dag in &c.cluster_dags {
        w.cluster_dag(dag);
    }
    let trailer = sha256(&w.0);
    w.0.extend_from_slice(&trailer);
    w.0
}

/// Decode and check a record.
///
/// # Errors
///
/// A bad magic, version, length or trailer is `CookError::Corrupt`.
pub fn decode(bytes: &[u8]) -> Result<Cooked, CookError> {
    let body = checked_body(bytes)?;
    let mut r = R { b: body, at: 0 };
    let (asset_id, header) = header(&mut r)?;
    let mut meshes = Vec::new();
    for _ in 0..r.len()? {
        let bake_key = u64::from_le_bytes(r.array()?);
        let name = r.opt_str()?;
        let mut lods = Vec::new();
        for _ in 0..r.len()? {
            let error_m = f32::from_bits(r.u32()?);
            let mut primitives = Vec::new();
            for _ in 0..r.len()? {
                primitives.push(r.primitive()?);
            }
            lods.push(genos_load::MeshLod {
                error_m,
                primitives,
            });
        }
        let primitives = lods
            .first()
            .map(|level| level.primitives.clone())
            .ok_or(CookError::Corrupt("lod"))?;
        meshes.push(CookedMesh {
            mesh: GltfMesh { name, primitives },
            bake_key,
            lods,
        });
    }
    let mut instances = Vec::new();
    for _ in 0..r.len()? {
        let mesh = r.len()?;
        let node_name = r.opt_str()?;
        let mut transform = [0.0; 16];
        for v in &mut transform {
            *v = f32::from_bits(r.u32()?);
        }
        instances.push(MeshInstance {
            mesh,
            node_name,
            transform,
            skin: None,
        });
    }
    let mut unsupported = Vec::new();
    for _ in 0..r.len()? {
        unsupported.push(r.str()?);
    }
    let mut cluster_dags = Vec::new();
    for _ in 0..r.len()? {
        cluster_dags.push(r.cluster_dag()?);
    }
    if r.at != body.len() {
        return Err(CookError::Corrupt("trailing bytes"));
    }
    Ok(Cooked {
        asset_id,
        settings: header.settings,
        inputs: header.inputs,
        meshes,
        instances,
        unsupported,
        cluster_dags,
    })
}

/// The header alone, for the up-to-date check. The trailer is checked too.
pub(crate) fn decode_header(bytes: &[u8]) -> Result<Header, CookError> {
    let body = checked_body(bytes)?;
    header(&mut R { b: body, at: 0 }).map(|(_, h)| h)
}

pub(crate) fn checked_body(bytes: &[u8]) -> Result<&[u8], CookError> {
    let split = bytes
        .len()
        .checked_sub(32)
        .ok_or(CookError::Corrupt("short"))?;
    let (body, trailer) = bytes.split_at(split);
    if sha256(body) != trailer {
        return Err(CookError::Corrupt("content hash mismatch"));
    }
    Ok(body)
}

fn header(r: &mut R) -> Result<([u8; 32], Header), CookError> {
    if r.take(4)? != MAGIC {
        return Err(CookError::Corrupt("magic"));
    }
    if r.u32()? != FORMAT_VERSION {
        return Err(CookError::Corrupt("version"));
    }
    let asset_id = r.array()?;
    let settings = r.array()?;
    let mut inputs = Vec::new();
    for _ in 0..r.len()? {
        let uri = r.str()?;
        inputs.push(Input {
            uri,
            hash: r.array()?,
        });
    }
    Ok((asset_id, Header { settings, inputs }))
}

pub(crate) struct W(pub(crate) Vec<u8>);

impl W {
    pub(crate) fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    pub(crate) fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub(crate) fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub(crate) fn i32(&mut self, v: i32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub(crate) fn f32(&mut self, v: f32) {
        self.u32(v.to_bits());
    }
    pub(crate) fn len(&mut self, n: usize) {
        self.0
            .extend_from_slice(&u64::try_from(n).unwrap_or(u64::MAX).to_le_bytes());
    }
    pub(crate) fn str(&mut self, s: &str) {
        self.len(s.len());
        self.0.extend_from_slice(s.as_bytes());
    }
    fn opt_str(&mut self, s: Option<&str>) {
        self.0.push(u8::from(s.is_some()));
        self.str(s.unwrap_or(""));
    }
    fn primitive(&mut self, p: &Primitive) {
        self.u32(
            p.material
                .and_then(|i| u32::try_from(i).ok())
                .unwrap_or(NONE),
        );
        self.floats(&p.positions);
        self.floats(&p.normals);
        self.floats(&p.texcoords);
        self.len(p.texcoord_sets.len());
        for set in &p.texcoord_sets {
            self.floats(set);
        }
        self.floats(&p.tangents);
        self.len(p.indices.len());
        p.indices.iter().for_each(|&i| self.u32(i));
    }
    fn floats<const N: usize>(&mut self, v: &[[f32; N]]) {
        self.len(v.len());
        for x in v.iter().flatten() {
            self.u32(x.to_bits());
        }
    }
    fn sphere(&mut self, s: BoundingSphere) {
        for v in s.center {
            self.f32(v);
        }
        self.f32(s.radius);
    }
    fn cone(&mut self, c: BackfaceCone) {
        for v in c.apex {
            self.f32(v);
        }
        for v in c.axis {
            self.f32(v);
        }
        self.f32(c.cutoff);
    }
    fn cluster_page(&mut self, page: &ClusterPage) {
        self.u32(page.page_id);
        self.u8(u8::from(page.is_root));
        self.0.extend_from_slice(&page.sha256);
        for v in page.quant_origin {
            self.f32(v);
        }
        self.f32(page.quant_step);
        self.len(page.encoded.len());
        self.0.extend_from_slice(&page.encoded);
    }
    fn cluster_dag(&mut self, dag: &ClusterDag) {
        self.u32(dag.limits.max_vertices);
        self.u32(dag.limits.max_triangles);
        self.f32(dag.quant_step);
        self.len(dag.clusters.len());
        for c in &dag.clusters {
            self.u32(c.id);
            self.u32(c.group_id);
            self.u32(c.page_id);
            self.u32(c.material_index);
            self.u16(c.mip_level);
            self.u16(c.vertex_count);
            self.u16(c.triangle_count);
            self.u8(u8::from(c.is_leaf));
            self.u32(c.vertex_offset);
            self.u32(c.triangle_offset);
            self.sphere(c.bounds);
            self.sphere(c.self_group_bounds);
            self.cone(c.cone);
            self.f32(c.self_error);
            self.f32(c.parent_error);
            self.sphere(c.parent_bounds);
            for coord in c.quant_base {
                self.i32(coord);
            }
        }
        self.len(dag.groups.len());
        for g in &dag.groups {
            self.u32(g.id);
            self.u32(g.page_id);
            self.u16(g.page_count);
            self.u16(g.mip_level);
            self.f32(g.parent_error);
            self.sphere(g.bounds);
            self.len(g.cluster_indices.len());
            for &ci in &g.cluster_indices {
                self.u32(ci);
            }
            self.len(g.child_group_ids.len());
            for &cg in &g.child_group_ids {
                self.u32(cg);
            }
        }
        self.len(dag.bvh_nodes.len());
        for node in &dag.bvh_nodes {
            self.sphere(node.bounds);
            self.f32(node.max_parent_error);
            self.u32(node.child_offset);
            self.u16(node.child_count);
            self.u8(u8::from(node.is_leaf_group));
        }
        self.cluster_page(&dag.root_page);
        self.len(dag.stream_pages.len());
        for page in &dag.stream_pages {
            self.cluster_page(page);
        }
        self.len(dag.assemblies.len());
        for a in &dag.assemblies {
            self.u32(a.part_mesh_index);
            self.u32(a.bone_index);
            self.u8(a.density_tag);
            for v in a.transform {
                self.f32(v);
            }
        }
        self.len(dag.wind_bones.len());
        for b in &dag.wind_bones {
            self.u32(b.bone_index);
            self.u32(b.parent_bone);
            self.f32(b.mass);
            for v in b.center_of_mass {
                self.f32(v);
            }
            for v in b.center_of_pressure {
                self.f32(v);
            }
            self.f32(b.wind_area);
        }
    }
}

pub(crate) struct R<'a> {
    pub(crate) b: &'a [u8],
    pub(crate) at: usize,
}

impl R<'_> {
    pub(crate) fn take(&mut self, n: usize) -> Result<&[u8], CookError> {
        let end = self.at.checked_add(n).ok_or(CookError::Corrupt("length"))?;
        let s = self
            .b
            .get(self.at..end)
            .ok_or(CookError::Corrupt("truncated"))?;
        self.at = end;
        Ok(s)
    }
    pub(crate) fn array<const N: usize>(&mut self) -> Result<[u8; N], CookError> {
        self.take(N)?
            .try_into()
            .map_err(|_| CookError::Corrupt("truncated"))
    }
    pub(crate) fn u8(&mut self) -> Result<u8, CookError> {
        Ok(self.array::<1>()?[0])
    }
    pub(crate) fn u16(&mut self) -> Result<u16, CookError> {
        Ok(u16::from_le_bytes(self.array()?))
    }
    pub(crate) fn u32(&mut self) -> Result<u32, CookError> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    pub(crate) fn i32(&mut self) -> Result<i32, CookError> {
        Ok(i32::from_le_bytes(self.array()?))
    }
    pub(crate) fn f32(&mut self) -> Result<f32, CookError> {
        Ok(f32::from_bits(self.u32()?))
    }
    pub(crate) fn len(&mut self) -> Result<usize, CookError> {
        let n = u64::from_le_bytes(self.array()?);
        let n = usize::try_from(n).map_err(|_| CookError::Corrupt("length"))?;
        if n > self.b.len() {
            return Err(CookError::Corrupt("length"));
        }
        Ok(n)
    }
    pub(crate) fn str(&mut self) -> Result<String, CookError> {
        let n = self.len()?;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| CookError::Corrupt("utf-8"))
    }
    fn opt_str(&mut self) -> Result<Option<String>, CookError> {
        let some = self.array::<1>()?[0] != 0;
        let s = self.str()?;
        Ok(some.then_some(s))
    }
    fn primitive(&mut self) -> Result<Primitive, CookError> {
        let material = self.u32()?;
        let positions = self.floats()?;
        let normals = self.floats()?;
        let texcoords = self.floats()?;
        let mut texcoord_sets = Vec::new();
        for _ in 0..self.len()? {
            texcoord_sets.push(self.floats()?);
        }
        let tangents = self.floats()?;
        let mut indices = Vec::new();
        for _ in 0..self.len()? {
            indices.push(self.u32()?);
        }
        Ok(Primitive {
            positions,
            normals,
            texcoords,
            texcoord_sets,
            colors: Vec::new(),
            tangents,
            indices,
            material: (material != NONE)
                .then(|| usize::try_from(material).ok())
                .flatten(),
            joints: Vec::new(),
            weights: Vec::new(),
        })
    }
    fn floats<const N: usize>(&mut self) -> Result<Vec<[f32; N]>, CookError> {
        let n = self.len()?;
        let mut out = Vec::with_capacity(n.min(self.b.len() / 4));
        for _ in 0..n {
            let mut v = [0.0; N];
            for x in &mut v {
                *x = f32::from_bits(self.u32()?);
            }
            out.push(v);
        }
        Ok(out)
    }
    fn sphere(&mut self) -> Result<BoundingSphere, CookError> {
        Ok(BoundingSphere {
            center: [self.f32()?, self.f32()?, self.f32()?],
            radius: self.f32()?,
        })
    }
    fn cone(&mut self) -> Result<BackfaceCone, CookError> {
        Ok(BackfaceCone {
            apex: [self.f32()?, self.f32()?, self.f32()?],
            axis: [self.f32()?, self.f32()?, self.f32()?],
            cutoff: self.f32()?,
        })
    }
    fn cluster_page(&mut self) -> Result<ClusterPage, CookError> {
        let page_id = self.u32()?;
        let is_root = self.u8()? != 0;
        let sha256 = self.array::<32>()?;
        let quant_origin = [self.f32()?, self.f32()?, self.f32()?];
        let quant_step = self.f32()?;
        let encoded_len = self.len()?;
        let encoded = self.take(encoded_len)?.to_vec();
        ClusterPage::decode_from_encoded(page_id, is_root, sha256, quant_origin, quant_step, encoded)
            .map_err(|_| CookError::Corrupt("cluster page"))
    }
    fn cluster_header(&mut self) -> Result<ClusterHeader, CookError> {
        let id = self.u32()?;
        let group_id = self.u32()?;
        let page_id = self.u32()?;
        let material_index = self.u32()?;
        let mip_level = self.u16()?;
        let vertex_count = self.u16()?;
        let triangle_count = self.u16()?;
        let is_leaf = self.u8()? != 0;
        let vertex_offset = self.u32()?;
        let triangle_offset = self.u32()?;
        let bounds = self.sphere()?;
        let self_group_bounds = self.sphere()?;
        let cone = self.cone()?;
        let self_error = self.f32()?;
        let parent_error = self.f32()?;
        let parent_bounds = self.sphere()?;
        let quant_base = [self.i32()?, self.i32()?, self.i32()?];
        Ok(ClusterHeader {
            id,
            group_id,
            mip_level,
            page_id,
            material_index,
            vertex_offset,
            vertex_count,
            triangle_offset,
            triangle_count,
            bounds,
            self_group_bounds,
            cone,
            self_error,
            parent_error,
            parent_bounds,
            quant_base,
            is_leaf,
        })
    }
    fn cluster_group(&mut self) -> Result<ClusterGroup, CookError> {
        let id = self.u32()?;
        let page_id = self.u32()?;
        let page_count = self.u16()?;
        let mip_level = self.u16()?;
        let parent_error = self.f32()?;
        let bounds = self.sphere()?;
        let mut cluster_indices = Vec::new();
        for _ in 0..self.len()? {
            cluster_indices.push(self.u32()?);
        }
        let mut child_group_ids = Vec::new();
        for _ in 0..self.len()? {
            child_group_ids.push(self.u32()?);
        }
        Ok(ClusterGroup {
            id,
            mip_level,
            parent_error,
            bounds,
            cluster_indices,
            child_group_ids,
            page_id,
            page_count,
        })
    }
    fn cluster_dag(&mut self) -> Result<ClusterDag, CookError> {
        let limits = ClusterLimits {
            max_vertices: self.u32()?,
            max_triangles: self.u32()?,
        };
        let quant_step = self.f32()?;
        let cluster_count = self.len()?;
        let mut clusters = Vec::with_capacity(cluster_count.min(self.b.len() / 4));
        for _ in 0..cluster_count {
            clusters.push(self.cluster_header()?);
        }
        let group_count = self.len()?;
        let mut groups = Vec::with_capacity(group_count.min(self.b.len() / 4));
        for _ in 0..group_count {
            groups.push(self.cluster_group()?);
        }
        let bvh_count = self.len()?;
        let mut bvh_nodes = Vec::with_capacity(bvh_count.min(self.b.len() / 4));
        for _ in 0..bvh_count {
            let bounds = self.sphere()?;
            let max_parent_error = self.f32()?;
            let child_offset = self.u32()?;
            let child_count = self.u16()?;
            let is_leaf_group = self.u8()? != 0;
            bvh_nodes.push(ClusterDag::make_bvh_node(
                bounds,
                max_parent_error,
                child_offset,
                child_count,
                is_leaf_group,
            ));
        }
        let root_page = self.cluster_page()?;
        let mut stream_pages = Vec::new();
        for _ in 0..self.len()? {
            stream_pages.push(self.cluster_page()?);
        }
        let mut assemblies = Vec::new();
        for _ in 0..self.len()? {
            let part_mesh_index = self.u32()?;
            let bone_index = self.u32()?;
            let density_tag = self.u8()?;
            let mut transform = [0.0; 16];
            for v in &mut transform {
                *v = self.f32()?;
            }
            assemblies.push(AssemblyPartRef {
                part_mesh_index,
                transform,
                bone_index,
                density_tag,
            });
        }
        let mut wind_bones = Vec::new();
        for _ in 0..self.len()? {
            wind_bones.push(CookedWindBone {
                bone_index: self.u32()?,
                parent_bone: self.u32()?,
                mass: self.f32()?,
                center_of_mass: [self.f32()?, self.f32()?, self.f32()?],
                center_of_pressure: [self.f32()?, self.f32()?, self.f32()?],
                wind_area: self.f32()?,
            });
        }
        Ok(ClusterDag {
            limits,
            quant_step,
            clusters,
            groups,
            bvh_nodes,
            root_page,
            stream_pages,
            assemblies,
            wind_bones,
        })
    }
}
