// GI reach: the room's bounce from the user's view line at growing distance.
time(#{ pause: true });
let target = [0.0, 0.0, 1.4];
let dir = [0.0093, 0.8273, -0.5617];
for d in [16.0, 39.0, 70.0, 110.0] {
    let p = [target[0] + dir[0] * d, target[1] + dir[1] * d, target[2] + dir[2] * d];
    camera(#{ position: p, look_at: target });
    let s = wait_settled(#{ timeout_frames: 300 });
    let b = luminance(#{ mode: "bounce" });
    let f = luminance(#{ mode: "full" });
    log(`REACH d=${d} settled=${s.settled} frames=${s.frames} bounce=${b.luminance} full=${f.luminance}`);
    shot(`reach-${d}`, "full");
}
