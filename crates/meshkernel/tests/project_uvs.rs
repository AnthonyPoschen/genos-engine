use genos_json::parse;
use genos_meshkernel::{document::Documents, primitives};

#[test]
fn flip_v_reflects_only_projected_corners_and_undo_restores_the_map() -> Result<(), String> {
    let mut docs = Documents::new();
    docs.open("dial", primitives::grid(4.0, 4.0, 2, 1)?)?;
    let default = parse(r#"{"command":"project_uvs","projection":"planar","axis":"y","size":2}"#)?;
    docs.execute("dial", "agent", &default, None)?;
    let before = docs.value("dial")?.clone();
    let mut expected = before.clone();
    let face = expected.model.uvs.get_mut(&1).ok_or("missing dial UVs")?;
    *face = [
        (1, [-1.0, 2.0]),
        (2, [-1.0, 0.0]),
        (3, [0.0, 2.0]),
        (4, [0.0, 0.0]),
    ]
    .into();
    let flip = parse(
        r#"{"command":"project_uvs","projection":"planar","axis":"y","size":2,"faces":[1],"flip_v":true}"#,
    )?;
    docs.execute("dial", "agent", &flip, None)?;
    assert_eq!(docs.value("dial")?, &expected);
    docs.undo("dial", "agent")?;
    assert_eq!(docs.value("dial")?, &before);
    Ok(())
}
