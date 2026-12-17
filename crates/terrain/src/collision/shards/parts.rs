//! Authored timber members come apart at their joints. Preserve each
//! member and its UVs, including the single slab of a detached door.
use genos_load::{transform_point, GltfMesh, Primitive};
use genos_math::{Mat4, Vec3};
pub(super) fn boxes<'a>(
    mesh: &'a GltfMesh,
    transform: &'a [f32; 16],
) -> impl Iterator<Item = Primitive> + 'a {
    mesh.primitives
        .iter()
        .flat_map(move |part| {
            part.indices.as_chunks::<36>().0.iter().map(move |corners| {
                let mut primitive = Primitive {
                    material: part.material,
                    ..Primitive::default()
                };
                for &i in corners {
                    let index = usize::try_from(i).unwrap_or_default();
                    if let Some(&p) = part.positions.get(index) {
                        primitive.positions.push(transform_point(transform, p));
                        if let Some(&[x, y, z]) = part.normals.get(index) {
                            let n = Mat4::from_cols(*transform)
                                .transform_vector(Vec3::new(x, y, z))
                                .normalize();
                            primitive.normals.push([n.x, n.y, n.z]);
                        }
                        if let Some(uv) = part.texcoords.get(index) {
                            primitive.texcoords.push(*uv);
                        }
                    }
                }
                primitive.indices = (0..36).collect();
                primitive
            })
        })
        .filter(|p| p.positions.len() == 36)
}
