use genos_json::parse;
use genos_meshcheck::topology::check;
use genos_meshkernel::document::starting_mesh;

#[test]
fn a_hex_body_can_have_a_round_bore_and_shoulder() -> Result<(), String> {
    let spec = r#"{"primitive":{"kind":"lathe","segments":48,"flats":6,"flat_radius":10,
        "closed":true,"profile":[[11.3,0],[11.3,7],[9,9],[6,9],[6,0]]}}"#;
    let mesh = starting_mesh(&parse(spec)?)?;
    assert_eq!(check(&mesh.model).failures(), Vec::<String>::new());
    let mut faces = [0; 6];
    for &[x, y, z] in mesh.model.vertices.values() {
        let r = x.hypot(z);
        if r < 9.5 {
            assert!((r - 6.).abs() < 1e-9 || ((r - 9.).abs() < 1e-9 && (y - 9.).abs() < 1e-9));
        } else {
            for (i, n) in (0..6).zip(&mut faces) {
                let (s, c) = (std::f64::consts::PI * (f64::from(i) + 0.5) / 3.).sin_cos();
                let d = x * c + z * s;
                assert!(d <= 10. + 1e-9);
                *n += usize::from(d > 10. - 1e-9);
            }
        }
    }
    assert_eq!(faces, [14; 6]);
    for invalid in [
        spec.replace("48", "47"),
        spec.replace("10,", "5,"),
        spec.replace("11.3,7", "11.1,0"),
    ] {
        assert!(starting_mesh(&parse(&invalid)?).is_err());
    }
    Ok(())
}

#[test]
fn repeated_profile_rows_fail_before_they_create_slivers() -> Result<(), String> {
    for spec in [
        r#"{"primitive":{"kind":"lathe","profile":[[7,0],[7,14],[7,14],[5,16]],"segments":96,"caps":"grid"}}"#,
        r#"{"primitive":{"kind":"lathe","profile":[[7,0],[7,14],[5,16],[7,0]],"closed":true}}"#,
    ] {
        assert!(starting_mesh(&parse(spec)?).is_err_and(|e| e.contains("repeated lathe point")));
    }
    Ok(())
}
