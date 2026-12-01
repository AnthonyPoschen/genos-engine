//! Line-oriented gizmo scenes. One file is one selection and a list of drags.

use genos_gizmo::{svg, Mode, Picture, Session, Subject, DEFAULT_VIEW_TAN};
use genos_math::{Quat, Vec3};

/// What one scene run drew and checked.
#[derive(Clone, Debug)]
pub struct SceneRun {
    /// Strokes in the overlay after the last line.
    pub strokes: u32,
    /// Triangles in the overlay after the last line.
    pub triangles: u32,
    /// Expect lines that passed.
    pub expects: u32,
}

struct Built {
    picture: Picture,
    subjects: Vec<Subject>,
    lines: Vec<Action>,
}

enum Action {
    Mode(Mode),
    Drive {
        index: u32,
        handle: String,
        offset: Vec3,
    },
    Spin {
        index: u32,
        handle: String,
        degrees: f32,
    },
    Undo,
    Redo,
    Expect(Expect),
}

enum Expect {
    Translation { axis: Axis, value: f32, tol: f32 },
    Yaw { value: f32, tol: f32 },
    Scalar { name: String, value: f32, tol: f32 },
    Same(Axis),
}

#[derive(Clone, Copy)]
enum Axis {
    X,
    Y,
    Z,
}

struct Draft {
    index: u32,
    generation: u32,
    translation: Vec3,
    yaw_deg: f32,
    scale: Vec3,
    components: Vec<String>,
    scalars: Vec<(String, f32)>,
}

impl Draft {
    fn new() -> Self {
        Self {
            index: 0,
            generation: 1,
            translation: Vec3::ZERO,
            yaw_deg: 0.0,
            scale: Vec3::new(1.0, 1.0, 1.0),
            components: Vec::new(),
            scalars: Vec::new(),
        }
    }

    fn finish(self) -> Subject {
        let mut subject = Subject::pose(
            self.index,
            self.generation,
            self.translation,
            self.yaw_deg.to_radians(),
        );
        subject.scale = self.scale;
        if !self.components.is_empty() {
            subject.components = self.components;
        }
        subject.scalars = self.scalars;
        subject
    }
}

struct PictureDraft {
    eye: Option<Vec3>,
    forward: Option<Vec3>,
    preset: Option<String>,
    view_tan: f32,
    width: f32,
    height: f32,
}

impl PictureDraft {
    fn new() -> Self {
        Self {
            eye: None,
            forward: None,
            preset: None,
            view_tan: DEFAULT_VIEW_TAN,
            width: 200.0,
            height: 100.0,
        }
    }

    fn finish(self) -> Result<Picture, String> {
        if let (Some(eye), Some(forward)) = (self.eye, self.forward) {
            return Ok(Picture::looking(
                eye,
                forward,
                self.width,
                self.height,
                self.view_tan,
                0.0,
            ));
        }
        let name = self.preset.as_deref().unwrap_or("front");
        let width = u32_from_f32(self.width);
        let height = u32_from_f32(self.height);
        Picture::preset(name, width, height).ok_or_else(|| format!("unknown preset {name}"))
    }
}

/// Run one scene. `axis_free` plants the axis fault.
///
/// # Errors
///
/// A line does not parse, a drag misses, or an expect fails.
pub fn run_scene(text: &str, axis_free: bool) -> Result<SceneRun, String> {
    let built = parse(text)?;
    let mut session = Session::standard();
    session.plant_axis_free(axis_free);
    session.set_picture(built.picture);
    session.replace(built.subjects);
    let mut expects = 0_u32;
    for action in built.lines {
        match action {
            Action::Mode(mode) => session.set_mode(mode),
            Action::Drive {
                index,
                handle,
                offset,
            } => drive(&mut session, index, &handle, offset)?,
            Action::Spin {
                index,
                handle,
                degrees,
            } => spin(&mut session, index, &handle, degrees)?,
            Action::Undo => session.undo()?,
            Action::Redo => session.redo()?,
            Action::Expect(expect) => {
                check_expect(&session, &expect)?;
                expects += 1;
            }
        }
    }
    let overlay = session.overlay();
    Ok(SceneRun {
        strokes: u32::try_from(overlay.strokes.len()).unwrap_or(u32::MAX),
        triangles: u32::try_from(overlay.triangles.len()).unwrap_or(u32::MAX),
        expects,
    })
}

/// SVG of the scene after its lines, for the review file.
///
/// # Errors
///
/// A line does not parse, or a drag misses.
pub fn scene_svg(text: &str) -> Result<String, String> {
    let built = parse(text)?;
    let mut session = Session::standard();
    session.set_picture(built.picture);
    session.replace(built.subjects);
    let overlay = session.overlay();
    Ok(svg(&overlay, built.picture.width, built.picture.height))
}

fn drive(session: &mut Session, index: u32, handle: &str, offset: Vec3) -> Result<(), String> {
    let grab = session
        .grab(index, handle)
        .ok_or_else(|| format!("{handle} on {index} has no grab"))?;
    let from = session
        .picture()
        .project(grab)
        .ok_or_else(|| format!("{handle} is behind the picture"))?;
    let to = session
        .picture()
        .project(grab + offset)
        .ok_or_else(|| format!("{handle} target is behind the picture"))?;
    session.drive(index, handle, from, to)?;
    Ok(())
}

fn spin(session: &mut Session, index: u32, handle: &str, degrees: f32) -> Result<(), String> {
    let grab = session
        .grab(index, handle)
        .ok_or_else(|| format!("{handle} on {index} has no grab"))?;
    let axis = axis_from_name(handle);
    let origin = session
        .subject(index)
        .ok_or_else(|| format!("subject {index}"))?
        .translation;
    let radial = grab - origin;
    // A quarter turn off the grab leaves the other two rings.
    let start = origin + Quat::from_axis_angle(axis, 45.0_f32.to_radians()).rotate(radial);
    let turned = origin + Quat::from_axis_angle(axis, degrees.to_radians()).rotate(start - origin);
    let from = session
        .picture()
        .project(start)
        .ok_or("spin start is behind the picture")?;
    let to = session
        .picture()
        .project(turned)
        .ok_or("spin end is behind the picture")?;
    session.drive(index, handle, from, to)?;
    Ok(())
}

fn axis_from_name(handle: &str) -> Vec3 {
    match handle.rsplit('.').next() {
        Some("x") => Vec3::X,
        Some("z") => Vec3::Z,
        _ => Vec3::Y,
    }
}

fn check_expect(session: &Session, expect: &Expect) -> Result<(), String> {
    match expect {
        Expect::Translation { axis, value, tol } => {
            let mut seen = false;
            for subject in session_subjects(session) {
                seen = true;
                let got = axis_of(*axis, subject.translation);
                if (got - value).abs() > *tol {
                    return Err(format!("translation {got} is not {value} ± {tol}"));
                }
            }
            if !seen {
                return Err("expect found no subject".into());
            }
            Ok(())
        }
        Expect::Yaw { value, tol } => {
            for subject in session_subjects(session) {
                let got = genos_gizmo::scene_yaw_radians(subject.rotation).to_degrees();
                if (got - value).abs() > *tol {
                    return Err(format!("yaw {got} is not {value} ± {tol}"));
                }
            }
            Ok(())
        }
        Expect::Scalar { name, value, tol } => {
            let mut found = false;
            for subject in session_subjects(session) {
                if let Some((_, got)) = subject.scalars.iter().find(|(key, _)| key == name) {
                    found = true;
                    if (got - value).abs() > *tol {
                        return Err(format!("{name} {got} is not {value} ± {tol}"));
                    }
                }
            }
            if !found {
                return Err(format!("{name} is not on the selection"));
            }
            Ok(())
        }
        Expect::Same(axis) => {
            let mut first = None;
            for subject in session_subjects(session) {
                let got = axis_of(*axis, subject.translation);
                match first {
                    None => first = Some(got),
                    Some(previous) if (previous - got).abs() > 0.05 => {
                        return Err(format!("selection diverged: {previous} vs {got}"));
                    }
                    Some(_) => {}
                }
            }
            first
                .ok_or_else(|| "expect found no subject".to_string())
                .map(|_| ())
        }
    }
}

fn session_subjects(session: &Session) -> Vec<Subject> {
    // The session does not expose the selection list. `subject` is by index,
    // and a scene file's indices are the ones it declared. Walk a small range.
    let mut found = Vec::new();
    for index in 0..64 {
        if let Some(subject) = session.subject(index) {
            found.push(subject.clone());
        }
    }
    found
}

fn axis_of(axis: Axis, translation: Vec3) -> f32 {
    match axis {
        Axis::X => translation.x,
        Axis::Y => translation.y,
        Axis::Z => translation.z,
    }
}

fn parse(text: &str) -> Result<Built, String> {
    let mut picture = PictureDraft::new();
    let mut subjects = Vec::new();
    let mut draft: Option<Draft> = None;
    let mut lines = Vec::new();
    for (number, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let words = split_words(line);
        let at = number + 1;
        match words.first().map(String::as_str) {
            Some("eye") => picture.eye = Some(vec3_at(&words, at)?),
            Some("forward") => picture.forward = Some(vec3_at(&words, at)?),
            Some("preset") => picture.preset = Some(word(&words, 1, at)?),
            Some("view_tan") => picture.view_tan = number_at(&words, 1, at)?,
            Some("width") => picture.width = number_at(&words, 1, at)?,
            Some("height") => picture.height = number_at(&words, 1, at)?,
            Some("subject") => {
                if let Some(done) = draft.take() {
                    subjects.push(done.finish());
                }
                draft = Some(Draft::new());
            }
            Some("index") => draft_mut(&mut draft, at)?.index = u32_at(&words, 1, at)?,
            Some("generation") => draft_mut(&mut draft, at)?.generation = u32_at(&words, 1, at)?,
            Some("translation") => draft_mut(&mut draft, at)?.translation = vec3_at(&words, at)?,
            Some("yaw_deg") => draft_mut(&mut draft, at)?.yaw_deg = number_at(&words, 1, at)?,
            Some("scale") => draft_mut(&mut draft, at)?.scale = vec3_at(&words, at)?,
            Some("component") => draft_mut(&mut draft, at)?
                .components
                .push(word(&words, 1, at)?),
            Some("scalar") => {
                let name = word(&words, 1, at)?;
                let value = number_at(&words, 2, at)?;
                draft_mut(&mut draft, at)?.scalars.push((name, value));
            }
            Some("mode") => lines.push(Action::Mode(parse_mode(&word(&words, 1, at)?)?)),
            Some("drive") => lines.push(parse_drive(&words, at)?),
            Some("spin") => lines.push(parse_spin(&words, at)?),
            Some("undo") => lines.push(Action::Undo),
            Some("redo") => lines.push(Action::Redo),
            Some("expect") => lines.push(Action::Expect(parse_expect(&words, at)?)),
            Some(other) => return Err(format!("line {at}: unknown word {other}")),
            None => {}
        }
    }
    if let Some(done) = draft.take() {
        subjects.push(done.finish());
    }
    if subjects.is_empty() {
        return Err("the scene has no subject".into());
    }
    Ok(Built {
        picture: picture.finish()?,
        subjects,
        lines,
    })
}

fn draft_mut(draft: &mut Option<Draft>, at: usize) -> Result<&mut Draft, String> {
    draft
        .as_mut()
        .ok_or_else(|| format!("line {at}: a subject line comes first"))
}

fn parse_mode(name: &str) -> Result<Mode, String> {
    Mode::parse(name).ok_or_else(|| format!("mode is translate, rotate, or scale, got {name}"))
}

fn parse_drive(words: &[String], at: usize) -> Result<Action, String> {
    Ok(Action::Drive {
        index: u32_at(words, 1, at)?,
        handle: word(words, 2, at)?,
        offset: Vec3::new(
            number_at(words, 3, at)?,
            number_at(words, 4, at)?,
            number_at(words, 5, at)?,
        ),
    })
}

fn parse_spin(words: &[String], at: usize) -> Result<Action, String> {
    Ok(Action::Spin {
        index: u32_at(words, 1, at)?,
        handle: word(words, 2, at)?,
        degrees: number_at(words, 3, at)?,
    })
}

fn parse_expect(words: &[String], at: usize) -> Result<Expect, String> {
    match words.get(1).map(String::as_str) {
        Some("same") => Ok(Expect::Same(parse_axis(&word(words, 2, at)?)?)),
        Some("translation.x") => Ok(Expect::Translation {
            axis: Axis::X,
            value: number_at(words, 2, at)?,
            tol: number_at(words, 3, at)?,
        }),
        Some("translation.y") => Ok(Expect::Translation {
            axis: Axis::Y,
            value: number_at(words, 2, at)?,
            tol: number_at(words, 3, at)?,
        }),
        Some("translation.z") => Ok(Expect::Translation {
            axis: Axis::Z,
            value: number_at(words, 2, at)?,
            tol: number_at(words, 3, at)?,
        }),
        Some("yaw_deg") => Ok(Expect::Yaw {
            value: number_at(words, 2, at)?,
            tol: number_at(words, 3, at)?,
        }),
        Some("scalar") => Ok(Expect::Scalar {
            name: word(words, 2, at)?,
            value: number_at(words, 3, at)?,
            tol: number_at(words, 4, at)?,
        }),
        Some(other) => Err(format!("line {at}: unknown expect {other}")),
        None => Err(format!("line {at}: expect needs a field")),
    }
}

fn parse_axis(name: &str) -> Result<Axis, String> {
    match name {
        "translation.x" => Ok(Axis::X),
        "translation.y" => Ok(Axis::Y),
        "translation.z" => Ok(Axis::Z),
        other => Err(format!(
            "same needs translation.x, translation.y, or translation.z, got {other}"
        )),
    }
}

fn split_words(line: &str) -> Vec<String> {
    line.split_whitespace().map(str::to_string).collect()
}

fn word(words: &[String], index: usize, at: usize) -> Result<String, String> {
    words
        .get(index)
        .cloned()
        .ok_or_else(|| format!("line {at}: missing word {index}"))
}

fn number_at(words: &[String], index: usize, at: usize) -> Result<f32, String> {
    let text = word(words, index, at)?;
    text.parse::<f32>()
        .map_err(|_| format!("line {at}: {text} is not a number"))
}

fn u32_at(words: &[String], index: usize, at: usize) -> Result<u32, String> {
    let text = word(words, index, at)?;
    text.parse::<u32>()
        .map_err(|_| format!("line {at}: {text} is not an integer"))
}

fn vec3_at(words: &[String], at: usize) -> Result<Vec3, String> {
    Ok(Vec3::new(
        number_at(words, 1, at)?,
        number_at(words, 2, at)?,
        number_at(words, 3, at)?,
    ))
}

fn u32_from_f32(value: f32) -> u32 {
    let text = format!("{value:.0}");
    text.parse::<u32>().unwrap_or(1)
}
