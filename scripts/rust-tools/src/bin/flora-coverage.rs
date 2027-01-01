use genos_tools::Result;
use serde_json::{json, Value};
use std::fmt::Write;
use std::{env, fs, process::Command};

const HELP: &str = "flora-coverage [DATABASE] [OPTIONS]
Query a read-only SQLite inventory (default ./genos-debug/foliage/flora.sqlite).
  --biome ID          Regional profile including survey-only members
  --region NAME       WCVP area code, area, region or continent
  --all-ranges        Include introduced, extinct and doubtful records with --region
  --family NAME       Botanical family, e.g. Poaceae
  --climate NAME      WCVP climate, e.g. temperate
  --name NAME         Exact scientific name
  --model STATE       missing, generic, procedural or verified
  --limit N           Maximum species to show (default 25, 0 for counts only)
  --recipes           Include the generator inputs for each species
  -h, --help          Show this help";

const STATES: [&str; 4] = ["missing", "generic", "procedural", "verified"];

fn main() -> Result<()> {
    let mut database = None;
    let mut filters = Vec::new();
    let mut limit = 25_u32;
    let mut detailed = false;
    let mut biome = false;
    let mut region = None;
    let mut all = false;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        let (key, inline) = arg
            .split_once('=')
            .map_or((arg.as_str(), None), |(k, v)| (k, Some(v)));
        let mut value = || {
            inline
                .map(str::to_owned)
                .or_else(|| args.next())
                .ok_or_else(|| format!("{key} requires a value"))
        };
        match key {
            "--help" | "-h" => {
                println!("{HELP}");
                return Ok(());
            }
            "--recipes" if inline.is_none() => detailed = true,
            "--all-ranges" if inline.is_none() => all = true,
            "--limit" => limit = value()?.parse()?,
            "--region" => region = Some(value()?),
            "--biome" | "--family" | "--climate" | "--name" | "--model" => {
                let text = value()?;
                if key == "--model" && !STATES.contains(&text.as_str()) {
                    return Err(format!("unknown model {text}").into());
                }
                biome |= key == "--biome";
                filters.push(format!(
                    "c.{} = {} COLLATE NOCASE",
                    &key[2..],
                    literal(&text)
                ));
            }
            _ if !arg.starts_with('-') && database.is_none() => database = Some(arg),
            _ => return Err(format!("unexpected argument {arg}\n{HELP}").into()),
        }
    }
    if let Some(name) = region {
        let eligible = if all {
            ""
        } else {
            "AND introduced=0 AND extinct=0 AND doubtful=0"
        };
        filters.push(format!(
            "c.id IN (SELECT d.id FROM areas a JOIN distribution d USING(code)
          WHERE {} COLLATE NOCASE IN (a.code,a.area,a.region,a.continent) {eligible})",
            literal(&name)
        ));
    } else if all {
        return Err("--all-ranges requires --region".into());
    }
    query(database.as_deref(), filters, biome, limit, detailed)
}

fn query(
    database: Option<&str>,
    mut filters: Vec<String>,
    biome: bool,
    limit: u32,
    detailed: bool,
) -> Result<()> {
    let table = if biome { "biome_coverage" } else { "coverage" };
    filters.push("1".into());
    let selection = format!("FROM {table} c WHERE {}", filters.join(" AND "));
    let counts = STATES
        .map(|s| format!("count(*) FILTER(WHERE c.model='{s}') AS {s}"))
        .join(",");
    let mut sql = format!("BEGIN; SELECT {counts} {selection};");
    if limit > 0 {
        let extra = if biome {
            ",c.biome,c.enabled,c.weight,c.height_m,c.source"
        } else {
            ""
        };
        let recipes = if detailed {
            ", (SELECT recipe_ids FROM models m WHERE m.id=c.id) AS ids"
        } else {
            ""
        };
        write!(sql,"SELECT c.id,c.name,c.family,c.model,c.recipe_revision,c.evidence{extra}{recipes} {selection} ORDER BY c.name,c.id LIMIT {limit};")?;
        if detailed {
            sql.push_str("SELECT * FROM recipes;");
        }
    }
    sql.push_str("COMMIT;");
    let path = fs::canonicalize(database.unwrap_or("genos-debug/foliage/flora.sqlite"))?;
    let out = Command::new("sqlite3")
        .args(["-batch", "-bail", "-readonly", "-json"])
        .arg(path)
        .arg(sql)
        .output()?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned().into());
    }
    let mut sets = serde_json::Deserializer::from_slice(&out.stdout)
        .into_iter::<Vec<Value>>()
        .collect::<serde_json::Result<Vec<_>>>()?;
    let mut result =
        json!({"counts": sets.first().and_then(|rows| rows.first()).ok_or("missing counts")?});
    if limit > 0 {
        // sqlite3 omits the result set for a query with no matching rows.
        let mut recipes = std::collections::BTreeMap::new();
        if detailed {
            for base in sets.pop().ok_or("missing recipes")? {
                recipes.insert(base["recipe_id"].as_u64().ok_or("invalid recipe")?, base);
            }
        }
        let mut rows = sets.into_iter().nth(1).unwrap_or_default();
        if detailed {
            for row in &mut rows {
                let ids = row.as_object_mut().ok_or("invalid species")?.remove("ids");
                let pool: Vec<u64> =
                    serde_json::from_str(ids.as_ref().and_then(Value::as_str).unwrap_or("[]"))?;
                row["recipes"] = Value::Array(
                    pool.iter()
                        .map(|id| recipes.get(id).cloned().ok_or("missing base"))
                        .collect::<std::result::Result<_, _>>()?,
                );
            }
        }
        result["species"] = Value::Array(rows);
    }
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}

fn literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}
