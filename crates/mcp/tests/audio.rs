use genos_mcp::{audio, command, json};
use std::cell::Cell;
use std::time::Duration;

thread_local! {static VOLUME:Cell<i64>=const{Cell::new(1)};}
fn gain(patch: Option<&str>) -> Result<String, String> {
    if let Some(text) = patch {
        let v = json::parse(text)?
            .get("volume")
            .and_then(json::Value::as_i64)
            .filter(|v| (0..=10).contains(v))
            .ok_or("invalid volume")?;
        VOLUME.set(v);
    }
    Ok(format!(r#"{{"volume":{}}}"#, VOLUME.get()))
}

#[test]
fn hosted_settings_survive_a_rejected_edit() -> Result<(), String> {
    audio::install();
    command::reserve(&audio::NAMES);
    audio::register(gain);
    let client = std::thread::spawn(|| -> Result<(), String> {
        let call = |name: &str, args: &str| {
            command::call(
                &command::resolve(name).ok_or("unknown audio tool")?,
                json::parse(args)?,
                Duration::from_secs(3),
            )
        };
        assert_eq!(
            call("audio.get_settings", "{}")?,
            json::parse(r#"{"volume":1}"#)?
        );
        let saved = call("audio.set_settings", r#"{"settings":{"volume":6}}"#)?;
        assert_eq!(saved, json::parse(r#"{"volume":6}"#)?);
        assert!(call("audio.set_settings", r#"{"settings":{"volume":-2}}"#).is_err());
        assert_eq!(call("audio.get_settings", "{}")?, saved);
        Ok(())
    });
    while !client.is_finished() {
        assert!(command::take().map_err(String::from)?.is_empty());
        audio::serve();
        std::thread::yield_now();
    }
    client.join().map_err(|_| "client failed")?
}
