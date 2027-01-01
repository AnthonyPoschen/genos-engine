use genos_json::Value;
use std::io;

const HELP: &str = "mesh_pointer_field FIELD [PID]
Read one JSON reply from stdin for mesh_pointer_check.sh.
Use client PID for window geometry and address, or address for the active window.
Editor fields are faces, yaw, position, pose (position and yaw), projection, menu and visible.";

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let field = args.next().ok_or(HELP)?;
    if matches!(field.as_str(), "--help" | "-h") {
        println!("{HELP}");
        return Ok(());
    }
    let pid = if field == "client" {
        Some(args.next().ok_or(HELP)?.parse().map_err(|_| HELP)?)
    } else {
        None
    };
    if args.next().is_some() {
        return Err(HELP.into());
    }
    let input = io::read_to_string(io::stdin()).map_err(|e| e.to_string())?;
    let reply = genos_json::parse(&input)?;
    let output = extract(&reply, &field, pid)
        .ok_or_else(|| format!("missing or invalid {field} in pointer check reply"))?;
    println!("{output}");
    Ok(())
}

fn extract(reply: &Value, field: &str, pid: Option<u64>) -> Option<String> {
    match field {
        "client" => {
            let pid = pid?;
            let client = reply
                .as_array()?
                .iter()
                .find(|c| c.get("pid").and_then(Value::as_u64) == Some(pid))?;
            let [x, y] = client.get("at")?.as_array()? else {
                return None;
            };
            let [w, h] = client.get("size")?.as_array()? else {
                return None;
            };
            let address = client.get("address")?.as_str()?;
            Some(format!(
                "{} {} {} {} {address}",
                x.as_i64()?,
                y.as_i64()?,
                w.as_u64()?,
                h.as_u64()?
            ))
        }
        "address" => Some(
            reply
                .get("address")
                .and_then(Value::as_str)
                .unwrap_or("")
                .into(),
        ),
        "faces" => {
            let faces = reply
                .get("faces")?
                .as_array()?
                .iter()
                .map(Value::as_u64)
                .collect::<Option<Vec<_>>>()?;
            Some(format!("{faces:?}"))
        }
        "yaw" => Some(format!("{:.3}", reply.get("yaw")?.as_f64()?)),
        "position" | "pose" => {
            let mut values = reply
                .get("position")?
                .as_array()?
                .iter()
                .map(Value::as_f64)
                .collect::<Option<Vec<_>>>()?;
            if field == "pose" {
                values.push(reply.get("yaw")?.as_f64()?);
            }
            Some(format!("{values:.3?}"))
        }
        "projection" => Some(reply.get(field)?.as_str()?.into()),
        "menu" => Some(format!(
            "{} {}",
            reply.get("visible")?.as_bool()?,
            reply.get("tab")?.as_str()?
        )),
        "visible" => Some(reply.get(field)?.as_bool()?.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_editor_by_pid_on_a_second_monitor() {
        let clients = genos_json::parse(
            r#"[{"pid":5},{"pid":7,"at":[-900,4],"size":[800,600],"address":"0xabc"}]"#,
        )
        .unwrap();
        assert_eq!(
            extract(&clients, "client", Some(7)).as_deref(),
            Some("-900 4 800 600 0xabc")
        );
        assert_eq!(extract(&clients, "client", Some(6)), None);
    }

    #[test]
    fn pose_includes_yaw_and_ignores_sub_millimetre_noise() {
        let camera = genos_json::parse(r#"{"position":[1.0001,2,-3.5439],"yaw":0.4567}"#).unwrap();
        assert_eq!(
            extract(&camera, "pose", None).as_deref(),
            Some("[1.000, 2.000, -3.544, 0.457]")
        );
    }
}
