use super::{lamp_range, same_point, spin_y, GpuLamp, World, MAX_LAMPS};

pub(super) fn lamps_of(world: &World) -> Vec<GpuLamp> {
    let count = world.scene.light_len().min(MAX_LAMPS);
    let mut lamps = Vec::with_capacity(count);
    for index in 0..count {
        let color = world.scene.light(index).color;
        let direction = spin_y(
            world.scene.light(index).direction,
            world.scene.light_yaw(index),
        );
        let span =
            direction.x * direction.x + direction.y * direction.y + direction.z * direction.z;
        if span > 1.0e-8 {
            let len = span.sqrt();
            lamps.push(GpuLamp {
                pos: [direction.x / len, direction.y / len, direction.z / len],
                color: world.scene.lighting.solar_irradiance(color, -direction.y / len),
                directional: true,
                range: 0.0,
            });
        } else {
            let position = world.scene.light(index).position;
            let place = world.scene.light_translation(index);
            let pos = if same_point(place, position) {
                [position.x, position.y, position.z]
            } else {
                [place.x, place.y, place.z]
            };
            lamps.push(GpuLamp {
                pos,
                color,
                directional: false,
                range: world
                    .scene
                    .spotlight(index)
                    .map_or_else(|| lamp_range(color), |s| s.range_m),
            });
        }
    }
    lamps
}

#[cfg(test)]
mod tests {
    use super::super::{pack_frame, scene_bytes, FrameMemory, World, SCENE_TAIL};
    use genos_scene::{view_proj, Camera, Floor, Light, Scene, Vec3};
    #[test]
    fn spotlight_moves_after_many_point_lamps_without_changing_their_indices() {
        let lamp = Light {
            position: Vec3::Y,
            direction: Vec3::ZERO,
            color: [1.0; 3],
        };
        let floor = Floor {
            position: Vec3::ZERO,
            half_x: 20.0,
            half_z: 20.0,
            color: [1.0; 3],
        };
        let mut scene = Scene::from_lists(floor, vec![], vec![], vec![lamp; 516]);
        assert!(scene.aim_spotlight(515, Vec3::X, 30.0, 45.0));
        let mut world = World::from_scene(scene);
        let view = view_proj(&Camera::opening(), 1.0);
        let mut memory = FrameMemory::default();
        for axis in [Vec3::X, Vec3::Z] {
            world.scene.light_mut(515).position = axis * 3.0;
            assert!(world.scene.aim_headlight(515, axis, 30.0, 45.0));
            let pack = pack_frame(&world, &view, [0.0; 3], &mut memory);
            let bytes = scene_bytes(&pack);
            let read_u32 = |i: usize| {
                let at = SCENE_TAIL + 4 * i;
                u32::from_ne_bytes(bytes[at..at + 4].try_into().expect("read_u32"))
            };
            let float = |i| f32::from_bits(read_u32(i));
            let lamp = 515 * 8;
            assert_eq!(float(lamp - 5), 0.0);
            assert_eq!(float(lamp), axis.x * 3.0);
            assert_eq!(float(lamp + 2), axis.z * 3.0);
            assert_eq!(float(lamp + 7), 45.0);
            let cone = (516 * 2 + pack.occs.len() * 4) * 4;
            assert_eq!(float(lamp + 3), -(cone as f32 / 4.0));
            assert_eq!(float(cone), axis.x);
            assert_eq!(float(cone + 2), axis.z);
            assert_eq!(float(cone + 3), 30.0_f32.to_radians().cos());
            assert_eq!(read_u32(cone + 4), 515);
            assert_eq!(read_u32(cone + 5), 1);
        }
    }
}

#[test]
fn a_regional_lamp_cell_keeps_every_reaching_lamp_in_scene_order() {
    let lamps: Vec<_> = (0..520_u16)
        .map(|i| GpuLamp {
            pos: [
                -12200. + 12. * f32::from(i % 26),
                210.,
                -16350. + 18. * f32::from(i / 26),
            ],
            color: [1.; 3],
            directional: false,
            range: if i % 7 == 0 { 0. } else { 45. },
        })
        .collect();
    for eye in [[0.; 3], [-12200., 210., -16350.]] {
        let grid = super::build_grid(&lamps, &[], eye, 100.);
        let [x, z, cell, _] = grid.lamp;
        let [_, _, nx, nz] = grid.dims;
        for row in 0..nz {
            for col in 0..nx {
                let at = usize::try_from(grid.at[1] + 2 * (row * nx + col)).unwrap();
                let first = usize::try_from(grid.words[at]).unwrap();
                let count = usize::try_from(grid.words[at + 1]).unwrap();
                let ids = &grid.words[first..first + count];
                assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
                let px = x + (f32::from(u16::try_from(col).unwrap()) + 0.5) * cell;
                let pz = z + (f32::from(u16::try_from(row).unwrap()) + 0.5) * cell;
                for (index, lamp) in lamps.iter().enumerate() {
                    if (lamp.pos[0] - px).hypot(lamp.pos[2] - pz) < lamp.range {
                        assert!(ids.contains(&u32::try_from(index).unwrap()));
                    }
                }
            }
        }
    }
}
