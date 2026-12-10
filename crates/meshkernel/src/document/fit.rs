//! Document commands: character fit (`docs/systems/character-fit.md`):
//! `sockets`, `fit_to_layer` and `contact_check`.

#[allow(clippy::wildcard_imports, reason = "handlers share the parent's helpers")]
use super::*;
use super::select::{wear_choices, worn_json};

pub(super) fn run_fit(mesh: &mut Mesh, name: &str, command: &Value) -> Result<Option<Value>, String> {
    Ok(Some(match name {
        "sockets" => {
            only(command, &["command", "wear", "clip", "time"])?;
            let worn = wear_choices(command)?;
            let placed = match command.get("clip") {
                None | Some(Value::Null) => crate::layers::resolved_sockets(mesh, &worn),
                Some(_) => {
                    let pose = mesh.sample_clip_worn(text(command, "clip")?, number(command, "time", 0.0)?, false, &worn)?;
                    let resolved = crate::layers::resolved_sockets(mesh, &worn);
                    resolved.iter().map(|s| crate::surface_socket::place(mesh, s, &pose.vertices).unwrap_or_else(|| s.clone())).collect()
                }
            };
            object([("sockets", array(placed.iter().map(crate::links::Socket::to_json).collect())), ("worn", worn_json(mesh, &worn))])
        }
        "fit_to_layer" => {
            only(command, &["command", "parts", "under", "option", "wear", "name", "thickness", "gap", "reach", "smooth", "rigid", "attach"])?;
            let option = command.get("option").ok_or("fit_to_layer needs option: {slot, option} (option none for nothing on)")?;
            let params = crate::fit::FitParams {
                parts: names_of(command, "parts")?,
                under: names_of(command, "under")?,
                slot: text(option, "slot")?.to_owned(),
                option: text(option, "option")?.to_owned(),
                wear: wear_choices(command)?,
                name: command.get("name").and_then(Value::as_str).map(str::to_owned),
                thickness: command.get("thickness").filter(|v| !v.is_null()).map(|v| v.as_f64().ok_or("thickness is metres")).transpose()?,
                gap: number(command, "gap", 0.003)?,
                reach: number(command, "reach", 0.1)?,
                smooth: smooth_passes(command)?,
                rigid: if command.get("rigid").is_some() { names_of(command, "rigid")? } else { Vec::new() },
                attach: number(command, "attach", 0.03)?,
            };
            let r = mesh.fit_to_layer(&params)?;
            object([
                ("name", string(r.name)),
                ("inner", size(r.inner)),
                ("outer", size(r.outer)),
                ("moved", size(r.moved)),
                ("max_offset", float(r.max_offset)),
                ("max_gap", float(r.max_gap)),
                ("min_height", float(r.min_height)),
                ("rigid", Value::Object(r.rigid.into_iter().map(|(p, n)| (p, size(n))).collect())),
            ])
        }
        "contact_check" => {
            only(command, &["command", "parts", "except", "under", "wear", "reach"])?;
            let except = if command.get("except").is_some() { names_of(command, "except")? } else { Vec::new() };
            let found = mesh.contact(&names_of(command, "parts")?, &except, &names_of(command, "under")?, &wear_choices(command)?, number(command, "reach", 0.05)?)?;
            object([(
                "parts",
                array(
                    found
                        .into_iter()
                        .map(|c| {
                            object([
                                ("part", string(c.part)),
                                ("judged", size(c.judged)),
                                ("inside", size(c.inside)),
                                ("max_depth", float(c.max_depth)),
                                ("max_gap", float(c.max_gap)),
                                ("mean_gap", float(c.mean_gap)),
                                ("p95_gap", float(c.p95_gap)),
                            ])
                        })
                        .collect(),
                ),
            )])
        }
        _ => return Ok(None),
    }))
}

/// A list of part names in `field`.
fn names_of(command: &Value, field: &str) -> Result<Vec<String>, String> {
    command
        .get(field)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{field} is a list of part names"))?
        .iter()
        .map(|v| v.as_str().map(str::to_owned).ok_or_else(|| format!("{field} is a list of part names")))
        .collect()
}

/// `smooth`: smoothing passes, 0 to 100 (default 4).
fn smooth_passes(command: &Value) -> Result<usize, String> {
    match command.get("smooth") {
        None | Some(Value::Null) => Ok(4),
        Some(v) => v.as_u64().filter(|n| *n <= 100).and_then(|n| usize::try_from(n).ok()).ok_or_else(|| "smooth is a count of passes, 0 to 100".to_owned()),
    }
}

