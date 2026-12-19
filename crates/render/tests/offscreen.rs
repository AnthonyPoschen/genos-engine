use genos_math::optics::ReflectionPreset;
use genos_render::{grade_camera, grade_world, Renderer};
use std::process::Command;

#[test]
fn capture_without_a_display() -> Result<(), String> {
    let display = [
        "WAYLAND_DISPLAY",
        "WAYLAND_SOCKET",
        "DISPLAY",
        "XDG_RUNTIME_DIR",
    ];
    if std::env::vars_os().any(|(key, _)| display.iter().any(|name| key == *name)) {
        let mut child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
        for key in display {
            child.env_remove(key);
        }
        let status = child.status().map_err(|e| e.to_string())?;
        assert!(
            status.success(),
            "display-free capture failed with {status}"
        );
        return Ok(());
    }
    let mut renderer = Renderer::open_offscreen(160, 120)?;
    let world = grade_world(ReflectionPreset::Fallback);
    let camera = grade_camera();
    let frame = renderer
        .draw(&world, &camera, true)?
        .ok_or("missing capture")?;
    assert_eq!(frame.len(), 160 * 120 * 4);
    assert!(renderer.present_pixels(160, 120, &frame).is_err());
    assert!(
        frame == renderer.read_picture()?,
        "deferred readback changed the frame"
    );
    assert!(renderer.device_bytes() > 0);
    let green = (30 * 160 + 40) * 4;
    let pink = (30 * 160 + 120) * 4;
    assert!(frame[green + 1] > frame[green + 2]);
    assert!(frame[pink + 2] > frame[pink] && frame[pink] > frame[pink + 1]);
    renderer.resize(240, 180)?;
    renderer.draw(&world, &camera, false)?;
    let resized = renderer.read_picture()?;
    assert_eq!(resized.len(), 240 * 180 * 4);
    renderer.draw(&world, &camera, false)?;
    Ok(())
}
