//! Live audio controls are editor frame commands. No JSON or command locks
//! cross the audio device boundary.
use crate::{
    command::{self, CommandSpec},
    json::{self, Value},
};
use std::cell::Cell;

pub const NAMES: [&str; 2] = ["audio.get_settings", "audio.set_settings"];
pub type Handler = fn(Option<&str>) -> Result<String, String>;
thread_local! {static HANDLER:Cell<Option<Handler>>=const{Cell::new(None)};}

/// Register on the editor thread. The handler receives None for a read or
/// the proposed settings object as JSON. Return the current settings as JSON.
pub fn register(handler: Handler) {
    HANDLER.set(Some(handler));
}

pub fn install() {
    let mut specs = command::specs();
    specs.retain(|s| !NAMES.contains(&s.name.as_str()));
    for (index, name) in NAMES.iter().enumerate() {
        let mut fields = vec![
            ("type", json::string("object")),
            ("additionalProperties", json::bool(false)),
        ];
        let description = if index == 0 {
            fields.push(("properties", json::object([])));
            "Read live project audio settings. Use the returned fields for audio.set_settings."
        } else {
            fields.push((
                "properties",
                json::object([("settings", json::object([("type", json::string("object"))]))]),
            ));
            fields.push(("required", json::array(vec![json::string("settings")])));
            "Apply validated live project audio settings and return the resulting state."
        };
        specs.push(CommandSpec {
            name: (*name).into(),
            description: description.into(),
            schema: Value::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()),
        });
    }
    command::register(specs);
}

fn execute(name: &str, args: &Value) -> Result<Value, String> {
    let Value::Object(entries) = args else {
        return Err("audio arguments must be an object".into());
    };
    let patch = match entries.as_slice() {
        [] if name == NAMES[0] => None,
        [(key, v @ Value::Object(_))] if key == "settings" && name == NAMES[1] => {
            Some(json::encode(v))
        }
        _ => return Err("get takes no fields and set needs one settings object".into()),
    };
    let handler = HANDLER
        .get()
        .ok_or("no project audio controls registered")?;
    json::parse(&handler(patch.as_deref())?)
}

pub fn serve() {
    for req in command::take_named(&NAMES) {
        command::reply(req.id, execute(&req.name, &req.args));
    }
}
