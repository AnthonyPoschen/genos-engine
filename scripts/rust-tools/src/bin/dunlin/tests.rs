use super::{body::Body, math::sub, motion, Result};
use serde_json::json;

mod geometry;
mod native;
mod preview;

#[test]
fn skull_and_layers() -> Result<()> {
    let body = Body::build()?;
    assert_eq!(body.visible()?.len(), 115_749);
    assert_eq!(body.points.len(), body.rig.weights.len());
    for weights in &body.rig.weights {
        assert!((1..=4).contains(&weights.len()));
        assert!((weights.iter().map(|w| w.1).sum::<f64>() - 1.).abs() < 1e-6);
    }
    for name in ["ear_l", "ear_r", "eye_l", "eye_r", "cover", "shades"] {
        for &i in &body.parts[name] {
            assert_eq!(body.rig.weights[i], [("head".to_string(), 1.)]);
        }
    }
    let clips = motion::animate(&body.rig.bones);
    assert_eq!(clips.len(), 4);
    for clip in clips {
        for track in clip.tracks {
            let first = &track.keys[0];
            let last = track.keys.last().ok_or("missing keys")?;
            for delta in [
                sub(first.rotation, last.rotation),
                sub(
                    first.offset.unwrap_or_default(),
                    last.offset.unwrap_or_default(),
                ),
            ] {
                assert!(delta.iter().all(|v| v.abs() < 1e-5));
            }
        }
    }
    Ok(())
}

#[test]
fn outfit_visibility() -> Result<()> {
    let mut body = Body::build()?;
    // Enumerate options as a mixed-radix counter.
    let mut combinations = 1usize;
    let choices: Vec<_> = body
        .slots
        .iter()
        .map(|slot| {
            let mut names: Vec<_> = slot["options"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|o| o["name"].clone())
                .collect();
            if slot["optional"] == true {
                names.push(json!("none"));
            }
            combinations *= names.len();
            names
        })
        .collect();
    assert!(combinations > 1000);
    for mut n in 0..combinations {
        for (slot, names) in body.slots.iter_mut().zip(&choices) {
            slot["default"].clone_from(&names[n % names.len()]);
            n /= names.len();
        }
        let wear = |name: &str| {
            body.slots
                .iter()
                .find(|s| s["name"] == name)
                .and_then(|s| s["default"].as_str())
                .unwrap_or("none")
        };
        let on = |name: &str| wear(name) != "none";
        let (shown, hidden) = body.parts_worn()?;
        let see = |name: &str| shown.contains(name) && !hidden.contains(name);
        assert!(see("face"));
        for (name, visible) in [
            ("nape", wear("helmet") == "covered"),
            ("bill", wear("helmet") == "cap"),
            (
                "goggles",
                wear("helmet") == "covered" && wear("eyewear") == "raised",
            ),
            ("shades", wear("eyewear") == "shades"),
            ("hose", on("armour") && on("back")),
            ("snap_l", on("armour") && on("pouch_l")),
            ("snap_r", on("armour") && on("pouch_r")),
            ("belt_snap", on("belt") && on("belt_bag")),
            ("tee", !on("top")),
            ("short_sleeves", wear("top") == "rolled"),
            ("forearms", wear("top") != "blouse"),
            ("breast_pockets", on("top") && !on("armour")),
        ] {
            assert_eq!(see(name), visible, "{name}");
        }
        for (left, right) in [
            ("hand_l", "glove_l"),
            ("hand_r", "glove_r"),
            ("shorts", "trousers"),
            ("sock_l", "boot_l"),
            ("sock_r", "boot_r"),
            ("tee", "coat"),
        ] {
            assert_ne!(see(left), see(right), "{left}");
        }
    }
    Ok(())
}
