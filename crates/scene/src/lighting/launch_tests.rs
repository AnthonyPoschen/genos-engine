use super::*;

fn empty() -> LightingMirrors<'static> {
    LightingMirrors::default()
}

#[test]
fn apply_env_reports_a_bad_argument_or_key() {
    let none = |_: &str| None;
    let mut settings = LightingSettings::default();
    let bad_arg = settings.apply_env_from(&["--bounces", "nope"], &none);
    assert!(bad_arg.is_err_and(|err| err.contains("--bounces")));

    let gi = |name: &str| (name == "GENOS_LIGHTING_GI").then(|| "nope".to_owned());
    let bad_key = settings.apply_env_from(&[], &gi);
    assert!(bad_key.is_err_and(|err| err.contains("GENOS_LIGHTING_GI=nope")));

    let good = |name: &str| (name == "GENOS_LIGHTING_GI").then(|| "off".to_owned());
    assert!(settings.apply_env_from(&["--bounces", "2"], &good).is_ok());
    assert_eq!(settings.bounce.count, 2);
    assert!(!settings.gi.enabled);
}

#[test]
fn a_preset_sets_cone_cascades_for_quality_tiers() {
    let none = |_: &str| None;
    let mut settings = LightingSettings::preset(LightingPreset::Fallback);
    assert!(!settings.cone.enabled);
    settings.apply_env_from(&["--preset", "high"], &none).unwrap();
    assert!(settings.cone.enabled);
    assert_eq!(settings.cone.probe_px, 12);
    assert!(!settings.gi.enabled);
    settings
        .apply_env_from(&["--preset", "medium"], &none)
        .unwrap();
    assert!(settings.cone.enabled);
    assert_eq!(settings.cone.probe_px, 16);
    settings
        .apply_env_from(&["--preset", "fallback"], &none)
        .unwrap();
    assert!(!settings.cone.enabled);
}

fn hours_near(value: f32, hours: f32) {
    assert!((value - hours).abs() < 1.0e-4, "{value} is not {hours}");
}

#[test]
fn arguments_win_and_env_is_the_mirror() {
    let launch = resolve_lighting_launch(&[], &empty()).unwrap();
    assert!(launch.preset.is_none());
    assert!(launch.bounces.is_none());
    assert!(launch.ambient.is_none());
    assert!(launch.time_mirror.is_none());
    let mut settings = LightingSettings::default();
    settings.time_of_day = 9.5;
    settings.apply_launch(&launch);
    assert_eq!(settings.preset_label(), "high");
    hours_near(settings.time_of_day, 9.5);

    let mut env = empty();
    env.preset = Some("fallback");
    env.bounces = Some("0");
    env.ambient = Some("curve");
    env.time_of_day = Some("18:24");
    let from_env = resolve_lighting_launch(&[], &env).unwrap();
    let mut settings = LightingSettings::default();
    settings.time_of_day = 9.5;
    settings.apply_launch(&from_env);
    assert!(!settings.gi.enabled);
    assert_eq!(settings.bounce.count, 0);
    assert_eq!(settings.ambient.mode, AmbientMode::Curve);
    hours_near(settings.time_of_day, 18.4);

    let forced = resolve_lighting_launch(
        &[
            "--preset",
            "day-cycle",
            "--bounces=1",
            "--ambient",
            "hemisphere",
            "--time-of-day=06:00",
        ],
        &env,
    )
    .unwrap();
    assert_eq!(forced.preset, Some(LightingPreset::DayCycle));
    assert_eq!(forced.bounces, Some(1));
    assert_eq!(forced.ambient, Some(AmbientMode::Hemisphere));
    assert!(forced.time_mirror.is_none());
    let mut settings = LightingSettings::default();
    settings.time_of_day = 9.5;
    settings.apply_launch(&forced);
    assert!(!settings.gi.enabled);
    assert_eq!(settings.bounce.count, 1);
    assert_eq!(settings.ambient.mode, AmbientMode::Hemisphere);
    hours_near(settings.time_of_day, 9.5);
    assert_eq!(settings.preset_label(), "custom");

    let held = resolve_lighting_launch(&["--preset=day-cycle"], &empty()).unwrap();
    let mut settings = LightingSettings::default();
    settings.time_of_day = 9.5;
    settings.apply_launch(&held);
    assert_eq!(settings.preset_label(), "day-cycle");
    hours_near(settings.time_of_day, 9.5);

    let unlimited = resolve_lighting_launch(&["--bounces", "unlimited"], &env).unwrap();
    assert_eq!(unlimited.bounces, Some(LIGHTING_BOUNCES_UNLIMITED));
    assert_eq!(unlimited.preset, Some(LightingPreset::Fallback));

    let mut ignored = empty();
    ignored.bounces = Some("4");
    ignored.ambient = Some("nope");
    ignored.time_of_day = Some("nope");
    ignored.preset = Some("nope");
    let soft = resolve_lighting_launch(&[], &ignored).unwrap();
    assert!(soft.preset.is_none() && soft.bounces.is_none() && soft.ambient.is_none());
    assert!(soft.time_mirror.is_none());

    assert!(lighting_flag_needs_value("--bounces").unwrap());
    assert!(lighting_flag_needs_value("--bounces=0").is_some_and(|needs| !needs));
    assert!(lighting_flag_needs_value("--scale").is_none());
    assert_eq!(
        check_lighting_arg("--bounces", None).unwrap_err(),
        "--bounces needs a value"
    );
    assert_eq!(
        check_lighting_arg("--bounces", Some("4")).unwrap_err(),
        "--bounces 4 is not 0, 1, 2, or unlimited"
    );
    assert_eq!(
        check_lighting_arg("--ambient", Some("nope")).unwrap_err(),
        "--ambient nope is not off, constant, hemisphere, day, or curve"
    );
    assert_eq!(
        check_lighting_arg("--preset=", None).unwrap_err(),
        "--preset needs a value"
    );
    assert_eq!(
        check_lighting_arg("--preset", Some("nope")).unwrap_err(),
        "--preset nope is not a preset"
    );
    assert_eq!(
        check_lighting_arg("--time-of-day", Some("nope")).unwrap_err(),
        "--time-of-day nope is not a time of day"
    );
    assert_eq!(
        check_lighting_arg("--time-of-day", Some("18:60")).unwrap_err(),
        "--time-of-day 18:60 is not a time of day"
    );
    assert_eq!(
        lighting_arg_time_of_day("--time-of-day", Some("22:00")).unwrap(),
        Some(22.0)
    );
    assert_eq!(
        lighting_arg_time_of_day("--ambient=off", None).unwrap(),
        None
    );
    assert!(check_lighting_arg("--ambient=off", None).is_ok());
    assert!(check_lighting_arg("--time-of-day=18:24", None).is_ok());
}

#[test]
fn attach_movers_argument_wins_over_both_mirrors() {
    let mut settings = LightingSettings::default();
    assert!(!settings.surface_cache.attach_movers);
    let on =
        resolve_lighting_launch(&["--surface-cache-attach-movers", "on"], &empty()).unwrap();
    settings.apply_launch(&on);
    assert!(settings.surface_cache.attach_movers);

    let mut env = empty();
    env.attach_movers = Some("off");
    env.sc_local = Some("1");
    let from_new = resolve_lighting_launch(&[], &env).unwrap();
    settings.apply_launch(&from_new);
    assert!(!settings.surface_cache.attach_movers);

    env.attach_movers = None;
    env.sc_local = Some("1");
    let from_old = resolve_lighting_launch(&[], &env).unwrap();
    settings.apply_launch(&from_old);
    assert!(settings.surface_cache.attach_movers);

    let cli = resolve_lighting_launch(&["--surface-cache-attach-movers=off"], &env).unwrap();
    settings.apply_launch(&cli);
    assert!(!settings.surface_cache.attach_movers);
    assert!(check_lighting_arg("--surface-cache-attach-movers", Some("maybe")).is_err());
}

#[test]
fn direct_specular_argument_is_on_or_off() {
    let on = resolve_lighting_launch(&["--lighting-direct-specular", "on"], &empty()).unwrap();
    let mut settings = LightingSettings::default();
    assert!(!settings.direct.specular);
    settings.apply_launch(&on);
    assert!(settings.direct.specular);
    let off = resolve_lighting_launch(&["--lighting-direct-specular=off"], &empty()).unwrap();
    settings.apply_launch(&off);
    assert!(!settings.direct.specular);
    assert!(check_lighting_arg("--lighting-direct-specular", Some("maybe")).is_err());
}

#[test]
fn blend_and_firefly_arguments_win_over_the_mirrors() {
    let mut settings = LightingSettings::default();
    assert_eq!(settings.surface_cache.blend, SurfaceCacheBlend::Msme);
    assert!((settings.surface_cache.firefly_sigma - 8.0).abs() < 1.0e-6);

    let mut env = empty();
    env.blend = Some("hold");
    env.firefly_sigma = Some("4");
    let from_env = resolve_lighting_launch(&[], &env).unwrap();
    settings.apply_launch(&from_env);
    assert_eq!(settings.surface_cache.blend, SurfaceCacheBlend::Hold);
    assert!((settings.surface_cache.firefly_sigma - 4.0).abs() < 1.0e-6);

    let cli = resolve_lighting_launch(
        &[
            "--surface-cache-blend",
            "msme",
            "--surface-cache-firefly-sigma=12",
        ],
        &env,
    )
    .unwrap();
    settings.apply_launch(&cli);
    assert_eq!(settings.surface_cache.blend, SurfaceCacheBlend::Msme);
    assert!((settings.surface_cache.firefly_sigma - 12.0).abs() < 1.0e-6);

    assert!(check_lighting_arg("--surface-cache-blend", Some("snap")).is_err());
    assert!(check_lighting_arg("--surface-cache-firefly-sigma", Some("-1")).is_err());
    assert!(check_lighting_arg("--surface-cache-firefly-sigma", Some("0")).is_ok());

    let rays = resolve_lighting_launch(
        &[
            "--surface-cache-ray-budget",
            "4096",
            "--surface-cache-dormant-rays=4",
        ],
        &empty(),
    )
    .unwrap();
    settings = LightingSettings::default();
    settings.apply_launch(&rays);
    assert_eq!(settings.surface_cache.ray_budget, 4096);
    assert_eq!(settings.surface_cache.dormant_rays, 4);
    let clamped =
        resolve_lighting_launch(&["--surface-cache-dormant-rays=20"], &empty()).unwrap();
    settings = LightingSettings::default();
    settings.apply_launch(&clamped);
    assert_eq!(settings.surface_cache.dormant_rays, 16);
    assert_eq!(settings.surface_cache.blend, SurfaceCacheBlend::Msme);
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "this test is the alias contract for process env mirrors"
)]
fn genos_gi2_env_is_a_deprecated_alias() {
    std::env::remove_var("GENOS_LIGHTING_WORLD_CACHE");
    std::env::remove_var("GENOS_GI2_WORLD_CACHE");
    std::env::remove_var("GENOS_LIGHTING_DEBUG");
    std::env::remove_var("GENOS_GI_DEBUG");
    std::env::remove_var("GENOS_GI2_DEBUG");

    assert!(lighting_env("GENOS_LIGHTING_WORLD_CACHE").is_err());
    std::env::set_var("GENOS_GI2_WORLD_CACHE", "0");
    assert_eq!(lighting_env("GENOS_LIGHTING_WORLD_CACHE").unwrap(), "0");
    std::env::set_var("GENOS_LIGHTING_WORLD_CACHE", "1");
    assert_eq!(lighting_env("GENOS_LIGHTING_WORLD_CACHE").unwrap(), "1");

    std::env::set_var("GENOS_GI_DEBUG", "1");
    assert!(lighting_env_os("GENOS_LIGHTING_DEBUG").is_some());
    std::env::set_var("GENOS_LIGHTING_DEBUG", "1");
    assert!(lighting_env_os("GENOS_LIGHTING_DEBUG").is_some());

    std::env::remove_var("GENOS_LIGHTING_WORLD_CACHE");
    std::env::remove_var("GENOS_GI2_WORLD_CACHE");
    std::env::remove_var("GENOS_LIGHTING_DEBUG");
    std::env::remove_var("GENOS_GI_DEBUG");
    std::env::remove_var("GENOS_GI2_DEBUG");
}

#[test]
fn gi2_alias_table_covers_every_lighting_env_and_gi_debug() {
    assert!(GI2_ENV_ALIASES.iter().any(
        |&(old, neu)| old == "GENOS_GI2_WORLD_CACHE" && neu == "GENOS_LIGHTING_WORLD_CACHE"
    ));
    assert!(GI2_ENV_ALIASES
        .iter()
        .any(|&(old, neu)| old == "GENOS_GI_DEBUG" && neu == "GENOS_LIGHTING_DEBUG"));
    assert!(GI2_ENV_ALIASES
        .iter()
        .any(|&(old, neu)| old == "GENOS_GI2_DEBUG" && neu == "GENOS_LIGHTING_DEBUG"));
}

#[test]
fn potato_is_a_deprecated_alias_for_fallback() {
    assert_eq!(LightingPreset::parse("potato"), Some(LightingPreset::Fallback));
    assert_eq!(LightingPreset::parse("fallback"), Some(LightingPreset::Fallback));
    assert_eq!(LightingPreset::Fallback.name(), "fallback");
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "this test is the alias contract for process env mirrors"
)]
fn cli_flag_beats_deprecated_genos_gi2_env_alias() {
    std::env::remove_var("GENOS_LIGHTING_PRESET");
    std::env::remove_var("GENOS_GI2_PRESET");
    std::env::set_var("GENOS_GI2_PRESET", "fallback");

    let alias = lighting_env("GENOS_LIGHTING_PRESET").unwrap();
    assert_eq!(alias, "fallback");
    let mut env = empty();
    env.preset = Some(alias.as_str());

    let from_alias = resolve_lighting_launch(&[], &env).unwrap();
    assert_eq!(from_alias.preset, Some(LightingPreset::Fallback));

    let from_cli = resolve_lighting_launch(&["--preset", "high"], &env).unwrap();
    assert_eq!(from_cli.preset, Some(LightingPreset::High));
    let mut settings = LightingSettings::default();
    settings.apply_launch(&from_cli);
    assert_eq!(settings.preset_label(), "high");
    assert!(settings.cone.enabled);

    std::env::remove_var("GENOS_LIGHTING_PRESET");
    std::env::remove_var("GENOS_GI2_PRESET");
}

#[test]
fn restir_env_defaults_match_the_preset() {
    let env = |name: &str| -> Option<String> {
        match name {
            "GENOS_RESTIR_DI" => Some("off".to_string()),
            "GENOS_RESTIR_SPATIAL_NEIGHBORS" => Some(RESTIR_SPATIAL_NEIGHBORS.to_string()),
            "GENOS_RESTIR_SPATIAL_RADIUS" => Some(RESTIR_SPATIAL_RADIUS.to_string()),
            "GENOS_RESTIR_RESOLUTION_SCALE" => Some(RESTIR_RESOLUTION_SCALE.to_string()),
            "GENOS_RESTIR_CANDIDATES" => Some(RESTIR_CANDIDATES.to_string()),
            "GENOS_RESTIR_SPATIAL_CHECKERBOARD" => {
                Some(RESTIR_SPATIAL_CHECKERBOARD.to_string())
            }
            "GENOS_RESTIR_SPLIT_PASSES" => Some(RESTIR_SPLIT_PASSES.to_string()),
            _ => None,
        }
    };
    for preset in [
        LightingPreset::High,
        LightingPreset::Fallback,
        LightingPreset::Gi1Bounce,
    ] {
        let mut base = LightingSettings::preset(preset);
        base.sanitize();
        let mut over = base.clone();
        over.apply_env_from(&[], &env).unwrap();
        assert_eq!(over, base, "{}", preset.name());
    }
}
