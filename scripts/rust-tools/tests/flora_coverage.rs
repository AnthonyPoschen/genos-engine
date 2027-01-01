use genos_tools::{root, Result};
use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
use tempfile::{tempdir, TempDir};

fn load(work: &Path, script: &str) -> Result<Output> {
    let db = if script == "flora-inventory.sql" {
        ""
    } else {
        "flora.sqlite"
    };
    Ok(Command::new("sqlite3")
        .current_dir(work)
        .arg(db)
        .stdin(fs::File::open(root().join("docs/systems").join(script))?)
        .output()?)
}

fn fixture() -> Result<TempDir> {
    let tmp = tempdir()?;
    let dir = tmp.path();
    fs::copy(
        root().join("docs/systems/flora-coverage.sql"),
        dir.join("flora-coverage.sql"),
    )?;
    fs::write(dir.join("wcvp_names.csv"),"plant_name_id|taxon_name|family|taxon_status|taxon_rank|powo_id|taxon_authors|lifeform_description|climate_description|geographic_area|genus_hybrid|species_hybrid
1|Plant 1|Poaceae|Accepted|Species|||perennial|temperate|Test||
2|Plant 2|Poaceae|Accepted|Species|||perennial|temperate|Test||
3|Plant 3|Poaceae|Accepted|Species|||perennial|temperate|Test||
4|Plant 4|Poaceae|Accepted|Species|||perennial|temperate|Test||
5|Plant 5|Rosaceae|Accepted|Species|||perennial|temperate|Test||
")?;
    fs::write(dir.join("wcvp_distribution.csv"),"plant_name_id|area_code_l3|region_code_l2|continent_code_l1|area|region|continent|introduced|extinct|location_doubtful
1|AAA|10|1|North|Islands|Test|0|0|0
2|AAA|10|1|North|Islands|Test|0|0|0
3|AAA|10|1|North|Islands|Test|0|0|0
5|AAA|10|1|North|Islands|Test|0|0|0
2|BBB|10|1|South|Islands|Test|0|0|0
4|BBB|10|1|South|Islands|Test|1|0|0
")?;
    fs::write(
        dir.join("flora-survey.tsv"),
        "biome\tid\tname\tsource\tnote
meadow\t1\tPlant 1\tSurvey\tLocal
meadow\t3\tPlant 3\tSurvey\tLocal
meadow\t5\tPlant 5\tSurvey\tLocal
",
    )?;
    let bases:Vec<_>=(0..9).map(|id|json!({"id":id,"generator":"grass","seed":100+id,"branches":36,"spread":1.25,"lift":0.1,"bend":[0.1,-0.2]})).collect();
    let manifest = json!({"recipes":9,"bases":bases,"generator_revision":2,
        "biomes":[{"id":"meadow","candidates":[{"wcvp_id":2,"name":"Plant 2","kind":"grass","recipe_ids":[0,1,2],"proxy_ids":[0,1,2],"weight":100,"height_m":0.7}]}],
        "dedicated":[{"wcvp_id":3,"name":"Plant 3","recipe_revision":7,"recipe_ids":[3,4,5],"evidence":null},
            {"wcvp_id":4,"name":"Plant 4","recipe_revision":3,"recipe_ids":[6,7,8],"evidence":"review.md"}]});
    fs::write(dir.join("catalogue.json"), manifest.to_string())?;
    let out = load(dir, "flora-inventory.sql")?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(tmp)
}

fn query(dir: &TempDir, args: &[&str]) -> Result<Value> {
    let result = Command::new(env!("CARGO_BIN_EXE_flora-coverage"))
        .arg(dir.path().join("flora.sqlite"))
        .args(args)
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(serde_json::from_slice(&result.stdout)?)
}

#[test]
fn membership_and_generation_are_independent() -> Result<()> {
    let tmp = fixture()?;
    assert_eq!(
        query(&tmp, &["--family", "Poaceae", "--limit", "0"])?,
        json!({"counts":{"missing":1,"generic":1,"procedural":1,"verified":1}})
    );
    let result = query(
        &tmp,
        &[
            "--region",
            "Islands",
            "--family",
            "poaceae",
            "--biome",
            "meadow",
            "--recipes",
        ],
    )?;
    assert_eq!(
        result["counts"],
        json!({"missing":1,"generic":1,"procedural":1,"verified":0})
    );
    let rows = &result["species"];
    assert_eq!(rows[0]["recipes"], json!([]));
    assert_eq!(rows[1]["enabled"], 1);
    assert_eq!(rows[2]["enabled"], 0);
    let bases = rows[2]["recipes"].as_array().ok_or("no recipes")?;
    assert_eq!(
        bases.iter().map(|v| v["seed"].clone()).collect::<Vec<_>>(),
        [103, 104, 105]
    );
    assert_eq!(bases[0]["bend_z"], -0.2);
    assert_eq!(
        query(
            &tmp,
            &["--region", "BBB", "--model", "verified", "--recipes"]
        )?["species"],
        json!([])
    );
    assert_eq!(
        query(
            &tmp,
            &["--region", "BBB", "--model", "verified", "--all-ranges"]
        )?["species"][0]["evidence"],
        "review.md"
    );
    assert_eq!(
        query(&tmp, &["--name", "' OR 1=1 --"])?["species"],
        json!([])
    );
    Ok(())
}

#[test]
fn failed_refresh_preserves_prior_coverage() -> Result<()> {
    let tmp = fixture()?;
    let path = tmp.path().join("catalogue.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path)?)?;
    manifest["dedicated"][0]["recipe_ids"] = json!([3, 4, 999]);
    fs::write(path, manifest.to_string())?;
    assert!(!load(tmp.path(), "flora-coverage.sql")?.status.success());
    assert_eq!(
        query(&tmp, &["--name", "Plant 3"])?["counts"]["procedural"],
        1
    );
    Ok(())
}
