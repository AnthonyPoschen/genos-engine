use genos_audio::voice::VoiceMix;

#[test]
fn simultaneous_talkers_share_time_and_stop_independently() {
    let mut mix = VoiceMix::default();
    mix.push(12, [0.25; 320]);
    mix.push(12, [-0.25; 320]);
    mix.push(8, [0.25; 320]);
    assert_eq!(mix.render(), [0; 1920]);
    let overlap = mix.render();
    assert!(overlap[4..].iter().all(|s| *s == 16384));
    let solo = mix.render();
    assert!(solo[4..].iter().all(|s| *s == -8192));
    assert!(mix.render()[4..].iter().all(|s| *s == 0));
}

#[test]
fn opposite_ears_keep_independent_levels_and_timing() {
    let mut mix = VoiceMix::default();
    mix.push_stereo(1, [0.5; 320], [1., 0.]);
    mix.push_stereo(2, [-0.5; 320], [0., 0.5]);
    let mut right = [0.25; 320];
    right[0] = 0.;
    mix.push_stereo(1, right, [0., 1.]);
    assert_eq!(mix.render(), [0; 1920]);
    let both = mix.render();
    assert!(both[4..]
        .as_chunks::<2>()
        .0
        .iter()
        .all(|pair| *pair == [16384, -8192]));
    let switched = mix.render();
    assert_eq!(&switched[..6], &[0; 6]);
    assert!(switched.iter().step_by(2).all(|s| *s == 0));
    assert!(switched[11..].iter().step_by(2).all(|s| *s == 8192));
    assert_eq!(mix.render(), [0; 1920]);
}

#[test]
fn muted_packets_do_not_delay_the_first_audible_frame() {
    let mut mix = VoiceMix::default();
    for _ in 0..4 {
        mix.push_stereo(7, [1.; 320], [0.; 2]);
    }
    mix.push_stereo(7, [0.25; 320], [1., 0.]);
    assert_eq!(mix.render(), [0; 1920]);
    let solo = mix.render();
    assert_eq!(solo[4], 8192);
    assert!(solo[1..].iter().step_by(2).all(|s| *s == 0));
}
