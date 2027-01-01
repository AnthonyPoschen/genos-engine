use genos_foliage::grass::{planted_instances, Grass, RockFormation};
use genos_json::{parse, Value};
use genos_math::Vec3;

fn field() -> Result<Grass, String> {
    let doc = parse(
        r#"{
        "terrains":{"basalt":{"ground":"dirt","grass_density":0,"plant_density":1,
            "formation":{"diameter":5,"gap":0,"exposure":0.4,"slope":1,"clumping":0.7},
            "mix":[{"mesh":"boulder","weight":1,"scale":[1.25,2.65]}]}},
        "templates":{"Cliff":[{"terrain":"basalt","weight":1,"clump":[1,1]}]},
        "strokes":[]
    }"#,
    )?;
    Grass::terrain_from_json(&doc, Vec3::ZERO, |_, _| Some(0.))
}

fn paint(grass: &Grass, settings: RockFormation, grade: f32, seed: u32) -> Result<Value, String> {
    let mut zone = parse(&format!(
        r#"{{"template":"Cliff","polygon":[[-60,-60],[60,-60],[60,60],[-60,60]],
        "density":20,"length":[1,1],"width":0.01,"seed":{seed}}}"#
    ))?;
    if let Value::Object(fields) = &mut zone {
        fields.push(("formation".into(), settings.json()));
    }
    grass.plant_zone(
        &mut zone,
        grass.is_plant_layer(0).then_some(0),
        3.,
        5.,
        |x, _, _| Some(x * grade),
    )?;
    Ok(zone)
}

#[test]
fn cliffs_fill_in_and_reopening_preserves_burial() -> Result<(), String> {
    let mut grass = field()?;
    let settings = grass.rock_formation("Cliff").unwrap();
    let zone = paint(&grass, settings, 0.82, 63)?;
    grass.apply_json(&zone, |_, _| None)?;
    let saved = grass.to_json();
    let reopened = Grass::terrain_from_json(&saved, Vec3::ZERO, |_, _| None)?;
    assert_eq!(reopened.zone_formation(0), Some(settings));
    let rocks = planted_instances(&saved)?;
    assert!(rocks.iter().all(genos_foliage::grass::Clump::is_rock));
    let flat = paint(&grass, settings, 0., 63)?;
    assert!(rocks.len() > flat.get("plants").unwrap().as_array().unwrap().len() * 2);
    for rock in &rocks {
        let exposed = 1. - (rock.root.x * 0.82 - rock.root.y) / (1.9 * rock.height);
        assert!((0.319..=0.481).contains(&exposed));
    }
    let repaint = paint(&reopened, settings, 0.82, 63)?;
    assert_eq!(repaint.get("plants"), zone.get("plants"));
    let changed = paint(&reopened, settings, 0.82, 64)?;
    assert_ne!(changed.get("plants"), zone.get("plants"));
    let wide = paint(
        &reopened,
        RockFormation {
            gap: 4.,
            ..settings
        },
        0.82,
        63,
    )?;
    assert!(reopened.preview_plants(Some(0), &wide)?.len() < rocks.len() / 2);
    let higher = paint(
        &reopened,
        RockFormation {
            exposure: 0.8,
            ..settings
        },
        0.82,
        63,
    )?;
    let raised = reopened.preview_plants(Some(0), &higher)?;
    assert_eq!(rocks.len(), raised.len());
    for (a, b) in rocks.iter().zip(raised) {
        assert!((a.root.y + 0.4 * 1.9 * a.height - b.root.y).abs() < 0.001);
    }
    Ok(())
}

#[test]
fn clumps_add_close_fragments_with_related_angles_and_individual_heights() -> Result<(), String> {
    let grass = field()?;
    let pairs = |clumping| -> Result<usize, String> {
        let settings = RockFormation {
            clumping,
            gap: 3.,
            ..grass.rock_formation("Cliff").unwrap()
        };
        let stones = grass.preview_plants(None, &paint(&grass, settings, 1., 172)?)?;
        let mut count = 0;
        for a in &stones {
            for b in &stones {
                let dist = (a.root.x - b.root.x).hypot(a.root.z - b.root.z);
                let angle = (a.yaw - b.yaw).abs();
                if dist < 2.5 && b.height < a.height && (0.01..0.32).contains(&angle) {
                    count += 1;
                }
            }
        }
        Ok(count)
    };
    assert_eq!(pairs(0.)?, 0);
    assert!(pairs(1.)? > 30);
    Ok(())
}
