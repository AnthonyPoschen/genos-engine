use genos_json::{parse, Value};
use std::process::Command;

fn run(args: &[&str]) -> Result<Value, String> {
    let output = Command::new(env!("CARGO_BIN_EXE_genos-foliage-view"))
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    parse(&String::from_utf8_lossy(&output.stdout))
}

#[test]
fn replay_separates_a_body_from_wind_and_counts_only_broken_links() -> Result<(), String> {
    let calm = run(&["--wind", "0", "--replay"])?;
    let swept = run(&["--wind", "0", "--sweep", "--replay"])?;
    let felled = run(&[
        "--wind", "0", "--hit", "0", "160", "--steps", "162", "--replay",
    ])?;
    let bend = |v: &Value| {
        v.get("max_bend")
            .and_then(Value::as_f64)
            .ok_or("missing bend")
    };
    assert!(bend(&calm)?.abs() < 0.001);
    assert!(bend(&swept)? > 1.0);
    assert!(bend(&felled)? > 0.01);
    assert_eq!(felled.get("breaks").and_then(Value::as_u64), Some(1));
    assert_eq!(felled.get("detached").and_then(Value::as_u64), Some(31));
    assert_eq!(felled.get("segments").and_then(Value::as_u64), Some(32));
    assert_eq!(swept.get("roots"), calm.get("roots"));
    Ok(())
}
