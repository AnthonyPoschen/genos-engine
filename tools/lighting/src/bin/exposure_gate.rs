use genos_lighting_tools::{
    driver::{finish, num, pose, Config, Driver},
    image, number, Result,
};
use serde_json::json;
fn measure(d: &Driver, cfg: &Config, name: &str) -> Result<(f64, f64)> {
    d.call("camera", pose(&cfg[name])?)?;
    d.call("wait_settled", json!({"timeout_frames":600}))?;
    d.settle(6.)?;
    d.wait(30)?;
    let shot = d.call("capture", json!({"path":format!("{name}.png")}))?;
    let mut hdr = d.get("get_hdr")?;
    hdr.as_object_mut()
        .ok_or("missing HDR")?
        .remove("histogram");
    d.save(&format!("{name}-hdr.json"), &hdr)?;
    let img = image(
        &d.out
            .join(shot["path"].as_str().ok_or("missing capture path")?),
    )?;
    let pixels = img.pixels.as_chunks::<4>().0;
    let hot = pixels
        .iter()
        .filter(|p| p[..3].iter().any(|&c| c >= 250))
        .count();
    Ok((
        num(&hdr, "ev100")?,
        number(hot) / number(pixels.len().max(1)),
    ))
}
fn run() -> Result<bool> {
    let cfg = Config::parse(
        include_str!("../../help/exposure_gate.txt"),
        18796,
        "genos-debug/exposure-gate",
        &[
            ("max-clipped", "0.01"),
            ("max-gap", "2.0"),
            ("min-opens", "2.0"),
            ("shadow", "-13.39,2.13,-4.41,-4.621,-0.102"),
            ("lit", "-13,2.1,0,-4.621,-0.102"),
            ("dark", "8,1.5,3.5,2.356194,-0.1"),
        ],
    )?;
    let d = Driver::start(&cfg, &cfg.out, "sponza", &["--preset", "high"], true, 300)?;
    for (k, v) in cfg.settings.as_object().ok_or("missing settings")? {
        d.call("set_hdr_settings", json!({(k):v}))?;
    }
    let (shadow, clipped) = measure(&d, &cfg, "shadow")?;
    let (lit, _) = measure(&d, &cfg, "lit")?;
    let (dark, _) = measure(&d, &cfg, "dark")?;
    let gap = (lit - shadow).abs();
    let opens = lit - dark;
    let line=format!("clipped {clipped:.4} (limit {}), gap {gap:.2} stops (limit {}), opens {opens:.2} stops (least {}), ev100 shadow {shadow:.2} lit {lit:.2} dark {dark:.2}",&cfg["max-clipped"],&cfg["max-gap"],&cfg["min-opens"]);
    std::fs::write(d.out.join("summary.txt"), format!("{line}\n"))?;
    if cfg.values.contains_key("measure-only") {
        println!("{line}");
        return Ok(true);
    }
    let ok = clipped <= cfg.num("max-clipped")?
        && gap <= cfg.num("max-gap")?
        && opens >= cfg.num("min-opens")?;
    println!("{} {line}", if ok { "PASS" } else { "FAIL" });
    Ok(ok)
}
fn main() -> std::process::ExitCode {
    finish(include_str!("../../help/exposure_gate.txt"), run, 2)
}
