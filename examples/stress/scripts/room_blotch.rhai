// ADR 0039 stage 2 cache-only blotch. Two poses, no path trace.
// The grade reads this capture. It does not call compare, so a missing
// reference cannot start a CPU trace or add settling frames.
// Sun freeze is the process flag --freeze-sun, not a line in this file.
//
// The settle job draws the settle present, then exactly two more presents,
// and saves the last of those. settled_frame is the settle present. frame
// is the saved present, and those pixels are that present. A status read
// and a later wait are not that pair: status returns while the next present
// is already open, so the next command is taken one present later.

time(#{ fixed_dt: 1.0 / 60.0 });
let eye = [0.664, 1.699, 9.629];
let pitch = -0.12;
view("full");

fn flatten(text) {
    let flat = text;
    flat.replace("\n", " || ");
    flat
}

fn shoot(name, yaw, eye, pitch) {
    let cam = camera(#{ position: eye, yaw: yaw, pitch: pitch });
    log(`pose ${name} x=${cam.position[0]} y=${cam.position[1]} z=${cam.position[2]} yaw=${cam.yaw} pitch=${cam.pitch}`);
    let settled = wait_settled(#{
        timeout_frames: 900,
        then_frames: 2,
        path: `${name}-live.png`,
        width: 320,
        height: 180
    });
    log(`settle pose=${name} settled=${settled.settled} frames=${settled.frames} still_frames=${settled.still_frames} wall_ms=${settled.wall_ms}`);
    require(settled.settled == true, `unsettled ${name}`);
    log(`schedule pose=${name} settled_frame=${settled.settled_frame} frame=${settled.frame}`);
    require(settled.frame == settled.settled_frame + 2, `capture-schedule ${name}`);
    log(`present pose=${name} frame=${settled.frame} captured=${settled.captured}`);
    require(settled.captured == true, `missing-capture ${name}`);
    let settings = get_lighting_settings();
    log(`resolved pose=${name} ${flatten(settings.text)}`);
    save_text(`resolved-${name}.txt`, settings.text);
    require(settings.text.contains("preset=high"), `wrong-flags preset ${name}`);
    require(settings.text.contains("cone_cascades=1"), `wrong-flags cone_cascades ${name}`);
    require(settings.text.contains("cone_cascades.direct_lamps=1"), `wrong-flags direct_lamps ${name}`);
    require(settings.text.contains("cone_cascades.sun=1"), `wrong-flags sun ${name}`);
    require(settings.text.contains("cone_cascades.bounce=1"), `wrong-flags bounce ${name}`);
    require(settings.text.contains("cone_cascades.world_layer=1"), `wrong-flags world_layer ${name}`);
    require(settings.text.contains("cone_cascades.sight_test=1"), `wrong-flags sight_test ${name}`);
}

shoot("room-a", -0.679, eye, pitch);
shoot("room-b", -36.0 * 0.0174533, eye, pitch);
