use super::{attribute, fs, geometry, Frame, Path, Result};
fn sources() -> Result<u32> {
    let read =
        |p: &str| fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(p));
    let script = read("examples/stress/scripts/lighting_oracle.rhai")?;
    let building = read("examples/stress/src/building.rs")?;
    let gpu = read("crates/render/src/lighting_gpu.rs")?;
    let shader = read("crates/render/shaders/lighting_cache.glsl")?;
    for (source, token) in [
        (&script, "p[0] + 1.4, p[1] + 1.3, p[2] + 2.0"),
        (&script, "look_at: [p[0], p[1] + 0.35, p[2]]"),
        (&script, "for k in [30, 120, 300]"),
        (&building, "solid(Shape::Square, 10.5, 19.5, 1.0, 1.0,"),
        (
            &shader,
            "if (slanted && hsize < LIGHTING_SH_HIT_SPAN * LIGHTING_SH_CELL)",
        ),
        (&shader, "lighting_sh_on() && lighting_obj_salt < 0.5"),
        (&shader, "return lighting_sh_read(pos, n, false);"),
    ] {
        if !source.contains(token) {
            return Err(format!("slant assumptions changed at {token}").into());
        }
    }
    let keep = gpu
        .split_once("const LIGHTING_MOVER_KEEP: u32 = ")
        .and_then(|(_, s)| s.split(';').next())
        .ok_or("missing mover lifetime")?
        .parse()?;
    if !(121..300).contains(&keep) || shader.contains("lighting_sc_display || slanted") {
        return Err("mover lifetime or lattice gate changed".into());
    }
    let (pre, read) = shader
        .split_once("vec4 lighting_sh_read(vec3 p, vec3 n, bool claim)")
        .ok_or("missing read")?;
    let wrapper = read
        .split_once("bool lighting_sh_detail_owner_lit")
        .ok_or("missing detail owner")?
        .0;
    let mut body = pre
        .split_once("LightingShField lighting_sh_gather(vec3 p, vec3 n, bool claim)")
        .ok_or("missing gather")?
        .1;
    if !wrapper.contains("return lighting_sh_gather(p, n, claim).value;")
        || wrapper.contains("lighting_cache_find_sized")
        || body.contains("if (abs(n[ax]) < 1.0)")
        || body.contains("lighting_cache_find_sized(p, n, true, cs, p)")
    {
        return Err("slanted gather changed".into());
    }
    for token in [
        "lighting_cache_find_sized(centre, an, false, cs, p)",
        "if (facing <= 0.0)",
        "if (plane > LIGHTING_CELL_HALF * cs)",
        "if (v.w < LIGHTING_CACHE_HAS_W)",
        "if (lighting_sc_stale(s))",
        "if (claim && LIGHTING_SC_WRITES)",
    ] {
        body = body
            .split_once(token)
            .ok_or("neighbour claim precedes acceptance")?
            .1;
    }
    Ok(keep)
}
pub fn run() -> Result {
    let keep = sources()?;
    let classes = geometry::classes(240, 135, None);
    let mut n = [0; 6];
    for y in 33..102 {
        for x in 60..180 {
            n[classes[y * 240 + x]] += 1;
        }
    }
    assert!(n[0] > n[1] && n[0] >= 4554 && n[2] <= 828 && n[5] == 0);
    for (p, k) in [
        ([13.5, 0., 22.5], 0),
        ([13.5, 1.5, 22.5], 4),
        (
            [10.5 + 0.6f64.cos() * 0.5, 0.5, 19.5 - 0.6f64.sin() * 0.5],
            1,
        ),
        ([10.5, 1., 19.5], 2),
        ([10.5, 0., 19.5], 3),
    ] {
        assert_eq!(geometry::classify(p), k);
    }
    let reference = Frame::make(32, 32, |_, _| 0.144);
    let live = Frame::make(32, 32, |x, _| if x < 15 { 0.164 } else { 0.224 });
    let classes: Vec<_> = (0..1024).map(|i| usize::from(i % 32 >= 15)).collect();
    let got = attribute(&live, &reference, &classes)?;
    assert!(got.mixed > 0. && got.contrib[0] > 0. && got.contrib[1] > 0.);
    assert!((got.metric - got.absolute.iter().sum::<f64>() / 256.).abs() > 0.05);
    let owned = attribute(&live, &reference, &[0; 1024])?;
    assert!(owned.contrib[1] < 1e-6 && owned.contrib[0] > 0.1);
    println!("slant pose 240x135 mid 8280 pixels: floor {}, box_slant {}, box_top {}, mover keep {keep}\nslant_mid_split: self-test ok",n[0],n[1],n[2]);
    Ok(())
}
