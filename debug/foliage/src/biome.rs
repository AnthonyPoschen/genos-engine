use genos_debug::foliage::count;
use genos_foliage::{
    biome::{BiomeFlora, Planting},
    procedural::Detail,
};
use genos_json::{array, object, string, Value};
use genos_math::Vec3;
use genos_render::{foliage::Plant, World};
use genos_scene::{Floor, Scene};

pub(super) fn measure(id: &str, sites: u16) -> Result<Value, String> {
    let biome =
        BiomeFlora::find(id).ok_or_else(|| format!("unknown biome {id}, see --catalogue"))?;
    let mut planting = Planting::default();
    for i in 0..sites {
        let key = u32::from(i);
        let species = biome.choose(key);
        let site = Plant {
            root: Vec3::new(f32::from(i % 100), 0., f32::from(i / 100)),
            height: species.height_m,
            yaw: f32::from(i) * 2.4,
        };
        planting.place(species, key, site);
    }
    let mut world = World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 100.,
        half_z: 100.,
        color: [0.; 3],
    }));
    let start = world.objects.len();
    let mut vertex_bytes = 0;
    let mut instances = 0;
    let mut batches = Vec::new();
    for (recipe, plant, placements) in planting.into_batches() {
        let mesh = plant.mesh(Detail::Source);
        vertex_bytes +=
            (mesh.vertices.len() + mesh.normals.len() + mesh.colors.len()) * size_of::<[f32; 3]>();
        world.add_plants(mesh.vertices, mesh.normals, mesh.colors, &placements)?;
        instances += placements.len();
        batches.push(object([
            ("recipe", count(recipe)),
            ("instances", count(placements.len())),
        ]));
    }
    Ok(object([
        ("biome", string(id)),
        ("instances", count(instances)),
        ("meshes", count(world.objects.len() - start)),
        ("vertex_bytes", count(vertex_bytes)),
        ("batches", array(batches)),
    ]))
}

#[test]
fn denser_sites_only_add_instances() -> Result<(), String> {
    use genos_json::int;
    for (biome, meshes) in [
        ("nz-short-tussock", 6),
        ("mojave-scrub", 10),
        ("southern-rockies-ponderosa", 20),
    ] {
        let sparse = measure(biome, 1_000)?;
        let dense = measure(biome, 10_000)?;
        assert_eq!(sparse.get("instances"), Some(&int(1_000)));
        assert_eq!(dense.get("instances"), Some(&int(10_000)));
        assert_eq!(dense.get("meshes"), Some(&int(meshes)));
        let bytes = dense
            .get("vertex_bytes")
            .and_then(Value::as_u64)
            .ok_or("missing vertex size")?;
        assert!(bytes > 0);
        assert_eq!(sparse.get("vertex_bytes"), dense.get("vertex_bytes"));
    }
    Ok(())
}
