use genos_load::Image;
use genos_terrain::decals::{Decal, Paint, Tile};

fn swatch() -> Image {
    Image {
        width: 2,
        height: 1,
        pixels: vec![0, 0, 0, 255, 200, 200, 200, 255],
    }
}

#[test]
fn a_stamp_clips_across_tiles_without_restarting_the_base() -> Result<(), String> {
    let draw = |bounds, width| {
        let mut tile = Tile::new(&swatch(), [2., 1.], bounds, [width, 1])?;
        tile.stamp(&Decal {
            center: [0., 0.5],
            size: [1., 1.],
            yaw: 0.,
            paint: Paint::Color([100, 0, 0, 255]),
        })?;
        Ok::<_, String>(tile)
    };
    let left = draw([-2., 0., 0., 1.], 2)?;
    let right = draw([0., 0., 1., 1.], 1)?;
    let combined = draw([-2., 0., 1., 1.], 3)?;
    assert_eq!(combined.rgb(), [0, 0, 0, 150, 100, 100, 50, 0, 0]);
    assert_eq!(combined.rgb(), [left.rgb(), right.rgb()].concat());
    Ok(())
}

#[test]
fn rotated_alpha_image_preserves_the_paint_below() -> Result<(), String> {
    let mut tile = Tile::new(&swatch(), [1., 1.], [0., 0., 3., 2.], [3, 2])?;
    let image = Image {
        width: 2,
        height: 1,
        pixels: vec![255, 0, 0, 128, 255, 255, 255, 0],
    };
    let mut stamp = Decal {
        center: [1.5, 1.],
        size: [2., 1.],
        yaw: std::f64::consts::FRAC_PI_2,
        paint: Paint::Color([0, 0, 255, 255]),
    };
    tile.stamp(&stamp)?;
    stamp.paint = Paint::Image(&image);
    tile.stamp(&stamp)?;
    assert_eq!(&tile.rgb()[3..6], [128, 0, 127]);
    assert_eq!(&tile.rgb()[12..15], [0, 0, 255]);
    assert_eq!(&tile.rgb()[0..3], [200; 3]);
    Ok(())
}

#[test]
fn invalid_grids_and_dimensions_are_rejected() -> Result<(), String> {
    let bake = |size| Tile::new(&swatch(), [1., 1.], [0., 0., 2., 2.], size);
    assert!(bake([0, 1]).is_err());
    assert!(bake([u32::MAX; 2]).is_err());
    let mut tile = bake([1, 1])?;
    assert!(tile
        .stamp(&Decal {
            center: [0., 0.],
            size: [1., -1.],
            yaw: 0.,
            paint: Paint::Color([255; 4]),
        })
        .is_err());
    Ok(())
}
