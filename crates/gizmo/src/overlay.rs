//! Overlay tessellation.
//!
//! Strokes are picture pixels. They match `genos_render::ScreenLine`
//! (`a`, `b`, `width`, `color`) and are drawn after the frame on that path.
//! Triangles stay in world space for a depth-tested pass. Neither list is a
//! lighting input. This module does not compile a shader.

use std::fmt::Write;

use genos_math::{Quat, Vec3};

use crate::model::{unit, Primitive};
use crate::picture::{Picture, Pixel};

/// One line in picture pixels. Copy the fields into `ScreenLine`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub width: f32,
    pub color: [f32; 3],
}

/// One triangle in world space. `color[3]` is the opacity.
#[derive(Clone, Copy, Debug)]
pub struct Triangle {
    pub a: Vec3,
    pub b: Vec3,
    pub c: Vec3,
    pub color: [f32; 4],
}

/// The overlay for one describe. `depth_test` is false in the x-ray draw,
/// which is the stroke list. True asks a later pass to depth-test `triangles`.
#[derive(Clone, Debug)]
pub struct Overlay {
    pub strokes: Vec<Stroke>,
    pub triangles: Vec<Triangle>,
    pub depth_test: bool,
}

#[must_use]
pub fn tessellate(primitives: &[Primitive], picture: Picture, depth_test: bool) -> Overlay {
    let mut strokes = Vec::new();
    let mut triangles = Vec::new();
    for primitive in primitives {
        match primitive {
            Primitive::Line { a, b, color } => {
                push_world_line(&mut strokes, picture, *a, *b, *color, 2.0);
            }
            Primitive::Arrow {
                origin,
                direction,
                length,
                color,
            } => arrow(&mut strokes, picture, *origin, *direction, *length, *color),
            Primitive::Arc {
                center,
                axis,
                start,
                sweep,
                radius,
                segments,
                color,
            } => {
                let points = arc_points(*center, *axis, *start, *sweep, *radius, *segments);
                push_polyline(&mut strokes, picture, &points, false, *color, 2.0);
            }
            Primitive::Cone {
                apex,
                axis,
                angle,
                range,
                segments,
                color,
            } => cone(
                &mut strokes,
                &mut triangles,
                picture,
                *apex,
                *axis,
                *angle,
                *range,
                *segments,
                *color,
            ),
            Primitive::Disc {
                center,
                normal,
                radius,
                segments,
                filled,
                color,
            } => disc(
                &mut strokes,
                &mut triangles,
                picture,
                *center,
                *normal,
                *radius,
                *segments,
                *filled,
                *color,
            ),
            Primitive::Box {
                center,
                rotation,
                half,
                color,
            } => box_edges(&mut strokes, picture, *center, *rotation, *half, *color),
            Primitive::Billboard {
                center,
                size_px,
                color,
            } => billboard(
                &mut strokes,
                &mut triangles,
                picture,
                *center,
                *size_px,
                *color,
            ),
        }
    }
    Overlay {
        strokes,
        triangles,
        depth_test,
    }
}

fn arrow(
    strokes: &mut Vec<Stroke>,
    picture: Picture,
    origin: Vec3,
    direction: Vec3,
    length: f32,
    color: [f32; 3],
) {
    let direction = unit(direction);
    let tip = origin + direction * length;
    push_world_line(strokes, picture, origin, tip, color, 2.0);
    let side = crate::model::perpendicular(direction);
    let head = length * 0.22;
    let back = tip - direction * head;
    push_world_line(strokes, picture, tip, back + side * head * 0.45, color, 2.0);
    push_world_line(strokes, picture, tip, back - side * head * 0.45, color, 2.0);
}

#[expect(clippy::too_many_arguments, reason = "each argument is one cone field")]
fn cone(
    strokes: &mut Vec<Stroke>,
    triangles: &mut Vec<Triangle>,
    picture: Picture,
    apex: Vec3,
    axis: Vec3,
    angle: f32,
    range: f32,
    segments: u32,
    color: [f32; 3],
) {
    let rim = cone_rim(apex, axis, angle, range, segments);
    for point in &rim {
        push_world_line(strokes, picture, apex, *point, color, 1.5);
    }
    push_polyline(strokes, picture, &rim, true, color, 1.5);
    let fill = [color[0], color[1], color[2], 0.28];
    for index in 0..rim.len() {
        let next = rim[(index + 1) % rim.len()];
        triangles.push(Triangle {
            a: apex,
            b: rim[index],
            c: next,
            color: fill,
        });
    }
}

#[expect(clippy::too_many_arguments, reason = "each argument is one disc field")]
fn disc(
    strokes: &mut Vec<Stroke>,
    triangles: &mut Vec<Triangle>,
    picture: Picture,
    center: Vec3,
    normal: Vec3,
    radius: f32,
    segments: u32,
    filled: bool,
    color: [f32; 3],
) {
    let points = arc_points(
        center,
        normal,
        crate::model::perpendicular(normal),
        std::f32::consts::TAU,
        radius,
        segments,
    );
    push_polyline(strokes, picture, &points, true, color, 1.5);
    if !filled {
        return;
    }
    let fill = [color[0], color[1], color[2], 0.35];
    for index in 0..points.len() {
        let next = points[(index + 1) % points.len()];
        triangles.push(Triangle {
            a: center,
            b: points[index],
            c: next,
            color: fill,
        });
    }
}

fn box_edges(
    strokes: &mut Vec<Stroke>,
    picture: Picture,
    center: Vec3,
    rotation: Quat,
    half: Vec3,
    color: [f32; 3],
) {
    let mut corners = [Vec3::ZERO; 8];
    let mut index = 0;
    for x in [-1.0, 1.0] {
        for y in [-1.0, 1.0] {
            for z in [-1.0, 1.0] {
                let local = Vec3::new(half.x * x, half.y * y, half.z * z);
                corners[index] = center + rotation.rotate(local);
                index += 1;
            }
        }
    }
    let edges = [
        (0, 1),
        (2, 3),
        (4, 5),
        (6, 7),
        (0, 2),
        (1, 3),
        (4, 6),
        (5, 7),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    for (left, right) in edges {
        push_world_line(strokes, picture, corners[left], corners[right], color, 1.5);
    }
}

fn billboard(
    strokes: &mut Vec<Stroke>,
    triangles: &mut Vec<Triangle>,
    picture: Picture,
    center: Vec3,
    size_px: f32,
    color: [f32; 3],
) {
    let half = size_px * 0.5 * picture.world_per_pixel(picture.depth(center).max(0.05));
    let right = picture.right * half;
    let up = picture.up * half;
    let a = center - right - up;
    let b = center + right - up;
    let c = center + right + up;
    let d = center - right + up;
    push_world_line(strokes, picture, a, b, color, 1.5);
    push_world_line(strokes, picture, b, c, color, 1.5);
    push_world_line(strokes, picture, c, d, color, 1.5);
    push_world_line(strokes, picture, d, a, color, 1.5);
    let fill = [color[0], color[1], color[2], 0.4];
    triangles.push(Triangle {
        a,
        b,
        c,
        color: fill,
    });
    triangles.push(Triangle {
        a,
        b: c,
        c: d,
        color: fill,
    });
}

fn cone_rim(apex: Vec3, axis: Vec3, angle: f32, range: f32, segments: u32) -> Vec<Vec3> {
    let axis = unit(axis);
    let side = crate::model::perpendicular(axis);
    let segments = segments.max(3);
    let mut points = Vec::with_capacity(usize_from(segments));
    for step in 0..segments {
        let turns = crate::narrow::f32_from_u32(step) / crate::narrow::f32_from_u32(segments);
        let spin = Quat::from_axis_angle(axis, turns * std::f32::consts::TAU);
        let dir = spin.rotate(axis * angle.cos() + side * angle.sin());
        points.push(apex + dir * range);
    }
    points
}

fn arc_points(
    center: Vec3,
    axis: Vec3,
    start: Vec3,
    sweep: f32,
    radius: f32,
    segments: u32,
) -> Vec<Vec3> {
    let axis = unit(axis);
    let planar = start - axis * start.dot(axis);
    let start = if planar.length_squared() < 1.0e-8 {
        crate::model::perpendicular(axis)
    } else {
        unit(planar)
    };
    let segments = segments.max(1);
    let steps = if (sweep.abs() - std::f32::consts::TAU).abs() < 1.0e-3 {
        segments
    } else {
        segments + 1
    };
    let mut points = Vec::with_capacity(usize_from(steps));
    for step in 0..steps {
        let t = crate::narrow::f32_from_u32(step) / crate::narrow::f32_from_u32(segments.max(1));
        let point = center + Quat::from_axis_angle(axis, sweep * t).rotate(start * radius);
        points.push(point);
    }
    points
}

fn push_polyline(
    strokes: &mut Vec<Stroke>,
    picture: Picture,
    points: &[Vec3],
    closed: bool,
    color: [f32; 3],
    width: f32,
) {
    if points.len() < 2 {
        return;
    }
    for index in 0..points.len() - 1 {
        push_world_line(
            strokes,
            picture,
            points[index],
            points[index + 1],
            color,
            width,
        );
    }
    if closed {
        push_world_line(
            strokes,
            picture,
            points[points.len() - 1],
            points[0],
            color,
            width,
        );
    }
}

fn push_world_line(
    strokes: &mut Vec<Stroke>,
    picture: Picture,
    a: Vec3,
    b: Vec3,
    color: [f32; 3],
    width: f32,
) {
    let Some(pa) = picture.project(a) else {
        return;
    };
    let Some(pb) = picture.project(b) else {
        return;
    };
    strokes.push(stroke(pa, pb, width, color));
}

fn stroke(a: Pixel, b: Pixel, width: f32, color: [f32; 3]) -> Stroke {
    Stroke {
        a: [a.x, a.y],
        b: [b.x, b.y],
        width,
        color,
    }
}

fn usize_from(value: u32) -> usize {
    usize::try_from(value).unwrap_or(0)
}

/// An SVG of the strokes. The origin is the top left, matching the picture.
#[must_use]
pub fn svg(overlay: &Overlay, width: f32, height: f32) -> String {
    let mut body = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width:.0}\" height=\"{height:.0}\" viewBox=\"0 0 {width:.0} {height:.0}\">\n"
    );
    body.push_str("<rect width=\"100%\" height=\"100%\" fill=\"#141418\"/>\n");
    for line in &overlay.strokes {
        let red = channel(line.color[0]);
        let green = channel(line.color[1]);
        let blue = channel(line.color[2]);
        let _ = writeln!(
            body,
            "<line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#{red:02x}{green:02x}{blue:02x}\" stroke-width=\"{:.2}\"/>",
            line.a[0], line.a[1], line.b[0], line.b[1], line.width
        );
    }
    body.push_str("</svg>\n");
    body
}

fn channel(value: f32) -> u8 {
    let scaled = value.clamp(0.0, 1.0) * 255.0;
    let text = format!("{scaled:.0}");
    text.parse::<u8>().unwrap_or(0)
}
