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
