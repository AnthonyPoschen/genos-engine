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

#[test]
fn flight_adds_detail_before_starting_the_guides() -> Result<(), String> {
    let report = run(&["--flight", "--steps", "2"])?;
    assert_eq!(report.get("width_m").and_then(Value::as_u64), Some(16000));
    assert_eq!(report.get("frames").and_then(Value::as_u64), Some(17));
    let samples = report
        .get("samples")
        .and_then(Value::as_array)
        .ok_or("no flight samples")?;
    let count = |i: usize, key| {
        samples[i]
            .get("state")
            .and_then(|s| s.get(key))
            .and_then(Value::as_u64)
            .ok_or("no counter")
    };
    assert_eq!(samples.len(), 9);
    assert_eq!(count(0, "roots")?, 0);
    assert!(count(1, "roots")? > 0);
    assert_eq!(count(4, "guides")?, 0);
    for (i, sample) in samples.iter().enumerate() {
        let tiers = sample
            .get("state")
            .and_then(|s| s.get("tiers"))
            .and_then(Value::as_array)
            .ok_or("missing grass tiers")?;
        let roots = tiers
            .iter()
            .filter_map(|tier| tier.get("roots").and_then(Value::as_u64))
            .sum::<u64>();
        assert_eq!(roots, count(i, "roots")?, "missing roots at sample {i}");
    }
    for i in 5..9 {
        assert!(count(i, "guides")? > count(i - 1, "guides")?);
        assert!(count(i, "roots")? < 100_000);
    }
    Ok(())
}

#[test]
fn meadow_dump_accounts_for_each_root_by_species() -> Result<(), String> {
    let report = run(&["--dump"])?;
    let batches = report
        .get("batches")
        .and_then(Value::as_array)
        .ok_or("no patch details")?;
    let mut totals = [0_u64; 3];
    for batch in batches {
        let species = batch.get("species").ok_or("no species counts")?;
        let mut roots = 0;
        for (name, total) in ["fescue", "ryegrass", "wild_oat"]
            .into_iter()
            .zip(&mut totals)
        {
            let count = species.get(name).and_then(Value::as_u64).ok_or(name)?;
            *total += count;
            roots += count;
        }
        assert_eq!(batch.get("roots").and_then(Value::as_u64), Some(roots));
    }
    assert!(totals.iter().all(|&count| count > 0));
    Ok(())
}
