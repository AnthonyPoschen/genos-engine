use genos_lighting_tools::{args, number, Result};
use std::{fs, path::Path};
fn main() -> Result {
    let names = [
        "keptWrite",
        "keptChanged",
        "kD<.2%",
        "kD<1%",
        "kD<5%",
        "kD>5%",
        "kSrcTDLreuse",
        "kSrcTDLcheck",
        "kSrcLamps",
        "recChanged",
        "keptHeldTol",
        "gRun",
        "gHeld",
        "gDirty",
        "gMoved",
        "gPicks",
        "texWrite",
        "tD<.2%",
        "tD<1%",
        "tD<5%",
        "tD>5%",
        "kbFine",
        "kbCoarse",
        "kbNone",
        "kbParent",
        "kbNbr",
        "kcFine",
        "kcCoarse",
        "kcNone",
        "kcParent",
        "kcNbr",
    ];
    for run in args("chg RUN_DIR...\nAverage lightingchg counters for frames 300 to 599 or the last half of a shorter run.").unwrap_or_default(){
 let dir=Path::new(&run);let log=fs::read_to_string(dir.join("run.log"))?;
 let lines:Vec<_>=log.lines().filter(|l|l.starts_with("lightingchg frame")).collect();
 if lines.is_empty(){println!("{run} no lightingchg");continue;}
 let rows=if lines.len()>=600{&lines[300..600]}else{&lines[lines.len()/2..]};
 let mut sums=[0.;31];
 for line in rows{
 let row=line.split_once("c [").and_then(|(_,s)|s.split(']').next()).ok_or("invalid change counters")?;
 let mut values=row.split(',');
 for sum in &mut sums{*sum+=values.next().ok_or("missing change counter")?.trim().parse::<f64>()?;}
 }
 print!("{}",dir.file_name().unwrap_or_default().to_string_lossy());for (key,v) in names.iter().zip(sums){print!(" {key} {:.0}",v/number(rows.len()));}println!();
 }
    Ok(())
}
