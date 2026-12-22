#![cfg_attr(
    test,
    expect(
        clippy::expect_fun_call,
        reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
    )
)]
#![cfg_attr(
    test,
    expect(clippy::expect_used, reason = "a test aborts when a fixture fails")
)]
#![cfg_attr(
    test,
    expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")
)]

//! Lighting settings: presets, cone cascades isolation switches and views,
//! the text form, and a scene file that overrides them.

use genos_scene::{
    load_str, AmbientMode, ConeView, EngineSettings, LightingPreset, LightingSettings, ParticleQuality,
};

fn room() -> &'static str {
    "floor(0.0, 0.0, 16.0, 16.0);\n\
     wall(2.0, 5.0, 8.0, 0.4, 2.6);\n\
     wall(6.0, 1.5, 0.4, 7.0, 2.6);\n\
     solid(\"square\", 0.0, 0.0, 1.5, 1.0, 0.0, 0.0);\n\
     solid(\"circle\", -3.0, 2.0, 1.4, 0.0, 0.0, 1.0);\n\
     solid(\"square\", 2.5, -2.0, 1.4, 0.0, 1.0, 0.0);\n\
     light(0.0, 4.0, 2.0, 1.0, 1.0, 1.0);\n"
}

#[test]
fn the_engine_settings_trait_reads_and_writes_lighting() {
    let settings = LightingSettings::preset(LightingPreset::Low);
    let text = EngineSettings::to_text(&settings);
    let parsed = <LightingSettings as EngineSettings>::parse(&text).expect("parse");
    assert_eq!(parsed, settings);
    let mut edited = parsed;
    EngineSettings::set_key(&mut edited, "cone_cascades.probe_px", "14").unwrap();
    assert_eq!(edited.cone.probe_px, 14);
    assert!(edited.cone.enabled);
    assert_eq!(edited.preset_label(), "custom");
    assert!(EngineSettings::to_text(&edited).starts_with("preset=custom\n"));
    let round =
        <LightingSettings as EngineSettings>::parse(&EngineSettings::to_text(&edited)).unwrap();
    assert_eq!(round.cone.probe_px, 14);
    assert_eq!(round.preset_label(), "custom");
}

#[test]
fn particle_lighting_defaults_to_low_and_saves_each_grade() {
    let mut settings = LightingSettings::parse("preset=high").unwrap();
    assert_eq!(settings.particle_quality, ParticleQuality::Low);
    for (name, grade) in [
        ("low", ParticleQuality::Low),
        ("medium", ParticleQuality::Medium),
        ("high", ParticleQuality::High),
        ("ultra", ParticleQuality::Ultra),
    ] {
        settings.set_key("particle_quality", name).unwrap();
        let text = settings.to_text();
        assert!(text.contains(&format!("particle_quality={name}\n")));
        assert_eq!(LightingSettings::parse(&text).unwrap().particle_quality, grade);
    }
    assert!(settings.set_key("particle_quality", "unknown").is_err());
    assert_eq!(settings.particle_quality, ParticleQuality::Ultra);
}

#[test]
fn the_text_form_round_trips_every_preset() {
    for preset in LightingPreset::all() {
        let settings = LightingSettings::preset(*preset);
        let text = settings.to_text();
        assert!(
            !text.contains("mover_texels") // retired
                && !text.contains("sh_texel_detail") // retired
                && !text.contains("denoise_launch")
                && !text.contains("lamp_pick"),
            "culled keys stay out of to_text for {}",
            preset.name()
        );
        let parsed = LightingSettings::parse(&text).expect(preset.name());
        assert_eq!(parsed, settings, "{}", preset.name());
    }
}

#[test]
fn distant_landscape_cache_budget_round_trips_and_caps_direct_writes() {
    let mut settings = LightingSettings::default();
    let key = "cone_cascades.landscape_cache_mib";
    assert_eq!(settings.cone.landscape_cache_mib, 128);
    for (value, expected) in [("-1", 0), ("0", 0), ("257", 257), ("2048", 1024)] {
        settings.set_key(key, value).unwrap();
        assert_eq!(settings.cone.landscape_cache_mib, expected);
        assert_eq!(LightingSettings::parse(&settings.to_text()).unwrap(), settings);
    }
    assert!(settings.set_key(key, "many").is_err());
    settings.cone.landscape_cache_mib = u32::MAX;
    settings.sanitize();
    assert_eq!(settings.cone.landscape_cache_mib, 1024);
}

#[test]
fn cone_isolation_switches_and_views_round_trip() {
    let mut settings = LightingSettings::preset(LightingPreset::High);
    assert!(settings.cone.enabled);
    assert!(settings.cone.direct_lamps);
    assert!(settings.cone.sun);
    assert!(settings.cone.bounce);
    assert!(settings.cone.world_layer);
    assert!(settings.cone.sight_test);
    assert_eq!(settings.cone.view, ConeView::Light);

    for (key, value) in [
        ("cone_cascades.direct_lamps", "off"),
        ("cone_cascades.sun", "0"),
        ("cone_cascades.bounce", "off"),
        ("cone_cascades.world_layer", "false"),
        ("cone_cascades.sight_test", "no"),
    ] {
        settings.set_key(key, value).expect(key);
    }
    assert!(!settings.cone.direct_lamps);
    assert!(!settings.cone.sun);
    assert!(!settings.cone.bounce);
    assert!(!settings.cone.world_layer);
    assert!(!settings.cone.sight_test);

    for view in ConeView::all() {
        settings
            .set_key("cone_cascades.view", view.name())
            .expect(view.name());
        assert_eq!(settings.cone.view, *view);
        let parsed = LightingSettings::parse(&settings.to_text()).expect(view.name());
        assert_eq!(parsed.cone.view, *view);
        assert_eq!(parsed.cone, settings.cone);
    }
    assert!(settings.set_key("cone_cascades.view", "texels").is_err());
    assert!(settings.set_key("cone_cascades.bounce", "maybe").is_err());
}

#[test]
fn quality_presets_use_cone_cascades_and_fallback_stays_direct() {
    let names: Vec<_> = LightingPreset::all()
        .iter()
        .map(|preset| preset.name())
        .collect();
    assert_eq!(
        names,
        ["fallback", "day-cycle", "gi-1bounce", "low", "medium", "high"]
    );

    let fallback = LightingSettings::preset(LightingPreset::Fallback);
    assert!(!fallback.cone.enabled);
    assert!(fallback.direct.enabled);
    assert!(fallback.shadows.enabled);
    assert!(!fallback.gi.enabled);
    assert!(!fallback.allocates_cache());
    assert_eq!(fallback.ambient.mode, AmbientMode::Constant);

    let day = LightingSettings::preset(LightingPreset::DayCycle);
    assert!(!day.cone.enabled);
    assert!(!day.gi.enabled);
    assert!(day.shadows.enabled);
    assert!(day.sky);
    assert_eq!(day.ambient.mode, AmbientMode::Curve);
    assert!(!day.allocates_cache());

    let one = LightingSettings::preset(LightingPreset::Gi1Bounce);
    assert!(one.cone.enabled);
    assert!(!one.cone.world_layer);
    assert!(!one.gi.enabled);

    let low = LightingSettings::preset(LightingPreset::Low);
    assert!(low.cone.enabled);
    assert_eq!(low.cone.probe_px, 24);
    assert_eq!(low.cone.count, 3);
    assert_eq!(low.cone.shade_scale, 4);
    assert!(low.cone.bounce && low.cone.world_layer);
    assert!(!low.cone.specular);

    let medium = LightingSettings::preset(LightingPreset::Medium);
    assert!(medium.cone.enabled);
    assert_eq!(medium.cone.probe_px, 16);
    assert_eq!(medium.cone.count, 4);
    assert_eq!(medium.cone.shade_scale, 2);
    assert!(medium.cone.specular);

    let high = LightingSettings::default();
    assert_eq!(high.preset, LightingPreset::High);
    assert!(high.cone.enabled);
    assert_eq!(high.cone.probe_px, 12);
    assert_eq!(high.cone.theta, 2);
    assert_eq!(high.cone.count, 5);
    assert_eq!(high.cone.shade_scale, 2);
    assert!(high.cone.specular);
    assert!(high.cone.world_layer);
    assert!(!high.gi.enabled);
    assert!(!high.allocates_cache());
}

#[test]
fn full_effort_switches_cone_cascades_to_full_resolution() {
    let mut settings = LightingSettings::preset(LightingPreset::Low);
    settings.set_key("full_effort", "on").unwrap();
    assert!(settings.is_full_effort());
    assert!(settings.cone.enabled);
    assert_eq!(settings.cone.probe_px, 8);
    assert_eq!(settings.cone.shade_scale, 1);
    assert_eq!(settings.cone.count, 5);
    assert_eq!(settings.preset_label(), "custom");
    let parsed = LightingSettings::parse(&settings.to_text()).unwrap();
    assert!(parsed.is_full_effort());
    settings.set_key("full_effort", "off").unwrap();
    assert_eq!(settings, LightingSettings::preset(LightingPreset::High));
}

#[test]
fn a_scene_file_overrides_the_lighting_defaults() {
    let source = format!(
        "{}\nlighting_preset(\"fallback\");\nlighting(\"direct_lights=3; ambient_intensity=0.4\");\n",
        room()
    );
    let scene = load_str(&source).expect("scene");
    assert_eq!(scene.lighting.preset, LightingPreset::Fallback);
    assert!(!scene.lighting.cone.enabled);
    assert!(!scene.lighting.gi.enabled);
    assert!(!scene.lighting.allocates_cache());
    assert_eq!(scene.lighting.direct.max_lights, 3);
    assert!((scene.lighting.ambient.intensity - 0.4).abs() < 1.0e-6);
    let err = load_str(&format!("{}\nlighting(\"nope=1\");\n", room())).unwrap_err();
    assert!(err.contains("unknown lighting setting"), "{err}");
    let err = load_str(&format!("{}\nlighting_preset(\"ultra\");\n", room())).unwrap_err();
    assert!(err.contains("unknown lighting preset"), "{err}");
}

#[test]
fn the_ambient_curve_interpolates_and_scales_the_sky_from_noon() {
    let mut settings = LightingSettings::preset(LightingPreset::High);
    settings.ambient.mode = AmbientMode::Curve;
    settings.ambient.night_color = [0.0, 0.0, 1.0];
    settings.ambient.night_intensity = 0.0;
    settings.ambient.dawn_color = [1.0, 0.0, 0.0];
    settings.ambient.dawn_intensity = 1.0;
    settings.ambient.noon_color = [1.0, 1.0, 1.0];
    settings.ambient.noon_intensity = 1.0;
    settings.ambient.dusk_color = [0.0, 1.0, 0.0];
    settings.ambient.dusk_intensity = 1.0;

    let at = |hours: f32| {
        let mut sample = settings.clone();
        sample.time_of_day = hours;
        sample.sanitize();
        let (color, _, intensity, _) = sample.ambient_at(0.2);
        (color, intensity, sample.sky_ambient_scale())
    };

    let (night, night_i, _) = at(0.0);
    assert_eq!(night, [0.0, 0.0, 1.0]);
    assert_eq!(night_i, 0.0);
    let (wrap, wrap_i, _) = at(24.0);
    assert_eq!(wrap, night);
    assert_eq!(wrap_i, night_i);

    let (dawn, dawn_i, _) = at(6.0);
    assert_eq!(dawn, [1.0, 0.0, 0.0]);
    assert_eq!(dawn_i, 1.0);
    let (noon, noon_i, noon_sky) = at(12.0);
    assert_eq!(noon, [1.0, 1.0, 1.0]);
    assert_eq!(noon_i, 1.0);
    assert_eq!(noon_sky, [1.0, 1.0, 1.0]);
    let (dusk, dusk_i, _) = at(18.0);
    assert_eq!(dusk, [0.0, 1.0, 0.0]);
    assert_eq!(dusk_i, 1.0);

    let (mid, mid_i, _) = at(3.0);
    assert!((mid[0] - 0.5).abs() < 1.0e-5, "{mid:?}");
    assert!((mid[2] - 0.5).abs() < 1.0e-5, "{mid:?}");
    assert!((mid_i - 0.5).abs() < 1.0e-5, "{mid_i}");
    let (morning, _, _) = at(9.0);
    assert!(
        (morning[0] - 1.0).abs() < 1.0e-5 && (morning[1] - 0.5).abs() < 1.0e-5,
        "{morning:?}"
    );
    let (afternoon, _, _) = at(15.0);
    assert!(
        (afternoon[0] - 0.5).abs() < 1.0e-5 && (afternoon[1] - 1.0).abs() < 1.0e-5,
        "{afternoon:?}"
    );
    let (evening, evening_i, evening_sky) = at(21.0);
    assert!(
        (evening[1] - 0.5).abs() < 1.0e-5 && (evening[2] - 0.5).abs() < 1.0e-5,
        "{evening:?}"
    );
    assert!((evening_i - 0.5).abs() < 1.0e-5);
    assert!(
        evening_sky[1] < 0.6 && evening_sky[2] < 0.6,
        "{evening_sky:?}"
    );

    settings.ambient.mode = AmbientMode::Day;
    settings.time_of_day = 21.0;
    assert_eq!(settings.sky_ambient_scale(), [1.0, 1.0, 1.0]);

    let mut clock = LightingSettings::preset(LightingPreset::High);
    clock.time_of_day = 18.0;
    assert_eq!(clock.preset_label(), "high");

    settings.set_key("ambient", "curve").unwrap();
    settings.set_key("time_of_day", "18").unwrap();
    assert_eq!(settings.ambient.mode, AmbientMode::Curve);
    assert_eq!(settings.time_of_day, 18.0);
    assert_eq!(settings.preset_label(), "custom");
    let text = settings.to_text();
    let parsed = LightingSettings::parse(&text).unwrap();
    assert_eq!(parsed.time_of_day, 18.0);
    assert_eq!(parsed.ambient.mode, AmbientMode::Curve);
    assert_eq!(parsed.curve_sample(18.0).0, [0.0, 1.0, 0.0]);

    let scene = load_str(&format!(
        "{}\nlighting(\"ambient=curve; time_of_day=6\");\ntime_of_day(9);\n",
        room()
    ))
    .expect("scene");
    assert_eq!(scene.lighting.ambient.mode, AmbientMode::Curve);
    assert!((scene.lighting.time_of_day - 9.0).abs() < 1.0e-5);
}
