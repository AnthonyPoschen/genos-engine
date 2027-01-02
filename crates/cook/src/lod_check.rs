use genos_load::{runtime_model::Model, ClusterDag, ClusterLimits, GltfScene, ObjectLevels};
use std::collections::BTreeMap;
use std::path::Path;

/// Check the current runtime sidecar and any authored replacements for a model.
///
/// # Errors
/// Reports invalid sidecars and each placed mesh above the cluster triangle
/// budget that has no cheaper root cut or authored single-object level.
pub fn check_sidecar_lods(source: &Path) -> Result<(), String> {
    let check = || -> Result<_, String> {
        let bytes =
            std::fs::read(genos_load::sidecar_path_for(source)).map_err(|e| e.to_string())?;
        let model = Model::open(&bytes).map_err(|e| e.to_string())?;
        let geometry = model.geometry().map_err(|e| e.to_string())?;
        let record = crate::decode(&geometry).map_err(|e| e.to_string())?;
        let scene = model.scene().map_err(|e| e.to_string())?;
        let levels = genos_load::load_object_levels(source);
        let mut errors = Vec::new();
        let authored = match &levels {
            Ok(Some((levels, _))) => Some(levels),
            Ok(None) => None,
            Err(e) => {
                errors.push(format!("invalid authored levels: {e}"));
                None
            }
        };
        errors.extend(check_meshes(&scene, &record.cluster_dags, authored)?);
        Ok(errors)
    };
    let errors = check().unwrap_or_else(|e| vec![e]);
    if errors.is_empty() {
        return Ok(());
    }
    Err(errors
        .iter()
        .map(|e| format!("{}: {e}", source.display()))
        .collect::<Vec<_>>()
        .join("\n"))
}

fn cheaper(levels: &ObjectLevels, name: &str, leaf: usize) -> bool {
    let mut matching = levels
        .templates
        .iter()
        .filter(|t| matches!(&t.members[..], [(member, _)] if member == name));
    let Some(template) = matching.next() else {
        return false;
    };
    if matching.next().is_some()
        || template.levels.is_empty()
        || template
            .levels
            .windows(2)
            .any(|pair| pair[0].0 >= pair[1].0)
    {
        return false;
    }
    template.levels.iter().all(|&(threshold, id)| {
        let Some(instance) = levels.proxies.instances.get(id) else {
            return false;
        };
        let Some(mesh) = levels.proxies.meshes.get(instance.mesh) else {
            return false;
        };
        let count = mesh
            .primitives
            .iter()
            .filter(|p| !p.positions.is_empty())
            .map(|p| p.indices.len() / 3)
            .sum::<usize>();
        threshold.is_finite()
            && threshold > 0.
            && instance.skin.is_none()
            && (1..leaf).contains(&count)
    })
}

fn check_meshes(
    scene: &GltfScene,
    dags: &[ClusterDag],
    levels: Option<&ObjectLevels>,
) -> Result<Vec<String>, String> {
    let mut dags = dags.iter();
    let mut totals = Vec::new();
    for mesh in &scene.meshes {
        let (mut leaf, mut root) = (0, 0);
        for primitive in &mesh.primitives {
            if primitive.positions.is_empty() || primitive.indices.len() < 3 {
                continue;
            }
            let dag = dags.next().ok_or("missing cluster DAG")?;
            let (mut fine, mut coarse) = (0, 0);
            for cluster in &dag.clusters {
                let tris = usize::from(cluster.triangle_count);
                if cluster.is_leaf {
                    fine += tris;
                }
                if cluster.page_id == dag.root_page.page_id {
                    coarse += tris;
                }
            }
            if fine != primitive.indices.len() / 3 || coarse == 0 {
                return Err(format!("invalid cluster DAG for mesh {}", totals.len()));
            }
            leaf += fine;
            root += coarse;
        }
        totals.push((leaf, root));
    }
    if dags.next().is_some() {
        return Err("unexpected extra cluster DAG".into());
    }
    let limit =
        usize::try_from(ClusterLimits::default().max_triangles).map_err(|e| e.to_string())?;
    let mut failures = BTreeMap::new();
    for node in &scene.instances {
        let &(leaf, root) = totals.get(node.mesh).ok_or("invalid mesh placement")?;
        if leaf <= limit || root < leaf {
            continue;
        }
        let name = node.node_name.as_deref();
        if node.skin.is_none() && name.zip(levels).is_some_and(|(n, l)| cheaper(l, n, leaf)) {
            continue;
        }
        *failures.entry((node.mesh, name)).or_insert(0_usize) += 1;
    }
    Ok(failures
        .into_iter()
        .map(|((mesh, name), placements)| {
            let (leaf, root) = totals[mesh];
            let node = name.unwrap_or("<unnamed>");
            format!(
                "no cheaper LOD: node={node:?} mesh={mesh} leaf_tris={leaf} \
                 root_tris={root} placements={placements}"
            )
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::{check_meshes, ClusterDag, ClusterLimits, GltfScene, ObjectLevels};
    use genos_load::{GltfMesh, MeshInstance, ObjectTemplate, Primitive};

    const IDENTITY: [f32; 16] = [
        1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
    ];

    fn panels(count: usize, names: &[&str]) -> (GltfScene, Vec<ClusterDag>) {
        let panel = Primitive {
            positions: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            indices: vec![0, 1, 2],
            ..Primitive::default()
        };
        let dag = crate::build_primitive_cluster_dag(&panel, ClusterLimits::default());
        let scene = GltfScene {
            meshes: vec![GltfMesh {
                name: None,
                primitives: vec![panel; count],
            }],
            instances: names
                .iter()
                .map(|&name| MeshInstance {
                    mesh: 0,
                    node_name: Some(name.into()),
                    transform: IDENTITY,
                    skin: None,
                })
                .collect(),
            ..GltfScene::default()
        };
        (scene, vec![dag; count])
    }

    #[test]
    fn combined_materials_over_the_limit_report_every_placed_name() -> Result<(), String> {
        let (mut scene, mut dags) = panels(129, &["rail", "rail", "gate"]);
        let errors = check_meshes(&scene, &dags, None)?;
        assert_eq!(errors.len(), 2);
        assert!(errors
            .iter()
            .any(|s| s.contains("node=\"rail\" mesh=0 leaf_tris=129 root_tris=129 placements=2")));
        assert!(errors.iter().any(|s| s.contains("node=\"gate\"")));
        scene.meshes.push(scene.meshes[0].clone());
        scene.meshes[0].primitives.pop();
        dags.extend_from_within(1..);
        assert_eq!(check_meshes(&scene, &dags, None)?, Vec::<String>::new());
        Ok(())
    }

    #[test]
    fn only_a_cheaper_single_level_for_the_placed_name_covers_a_mesh() -> Result<(), String> {
        let (scene, dags) = panels(129, &["rail", "gate"]);
        let mut authored = ObjectLevels {
            proxies: panels(1, &["proxy"]).0,
            templates: vec![ObjectTemplate {
                members: vec![("rail".into(), IDENTITY)],
                levels: vec![(24., 0)],
            }],
        };
        let check = |levels: &ObjectLevels| check_meshes(&scene, &dags, Some(levels));
        let errors = check(&authored)?;
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("gate"));
        authored.templates[0]
            .members
            .push(("gate".into(), IDENTITY));
        assert_eq!(check(&authored)?.len(), 2);
        authored.templates[0].members.pop();
        authored.proxies = scene.clone();
        assert_eq!(check(&authored)?.len(), 2);
        authored.proxies.meshes[0].primitives.clear();
        assert_eq!(check(&authored)?.len(), 2);
        authored.proxies = panels(1, &["proxy"]).0;
        authored.templates[0].levels = vec![(24., 7)];
        assert_eq!(check(&authored)?.len(), 2);
        Ok(())
    }
}
