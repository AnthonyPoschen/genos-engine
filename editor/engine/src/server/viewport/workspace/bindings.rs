//! Advertise the window's real controls to the dock's declarative UI. A
//! binding chosen by an author follows the same path as a Settings click.
use super::super::preferences::{Kind, Preferences, Setting};
use genos_ui::{Action, PanelCheck, PanelDropdown, PanelRow, PanelSlider, SliderStep};

fn number(n: usize) -> f64 {
    f64::from(u16::try_from(n).unwrap_or(u16::MAX))
}
fn value(key: Setting, index: usize) -> f64 {
    key.option(index).parse().unwrap_or_else(|_| number(index))
}

pub(super) fn rows(prefs: &Preferences) -> Vec<(String, PanelRow)> {
    Setting::all()
        .enumerate()
        .map(|(index, key)| {
            let control = prefs.control(key);
            let id = u32::try_from(index).unwrap_or(u32::MAX);
            let mut row = PanelRow {
                label: control.label.into(),
                slider: None,
                buttons: vec![],
                checks: vec![],
                dropdown: None,
            };
            match control.kind {
                Kind::Toggle => row.checks.push(PanelCheck {
                    id,
                    text: control.label.into(),
                    on: control.value != 0,
                }),
                Kind::Choice => {
                    let choices = (0..=control.max)
                        .map(|i| SliderStep {
                            name: key.option(i),
                            value: number(i),
                        })
                        .collect();
                    row.dropdown = Some(PanelDropdown::new(id, number(control.value), choices));
                }
                Kind::Slider => {
                    let min = value(key, 0);
                    row.slider = Some(PanelSlider::range(
                        id,
                        value(key, control.value),
                        min,
                        value(key, control.max),
                        value(key, 1) - min,
                        control.text,
                    ));
                }
            }
            (key.definition().0.into(), row)
        })
        .collect()
}

pub(in crate::server::viewport) fn apply(
    prefs: &mut Preferences,
    action: Action,
) -> Result<bool, String> {
    let (id, raw) = if let Action::Toggle { id, on } = action {
        (id, f64::from(u8::from(on)))
    } else if let Action::Slide { id, value } | Action::Select { id, value } = action {
        (id, value)
    } else {
        return Err("Unknown display control".into());
    };
    let key = Setting::all()
        .nth(usize::try_from(id).map_err(|e| e.to_string())?)
        .ok_or("Unknown setting")?;
    let index = (0..=prefs.control(key).max)
        .find(|i| (value(key, *i) - raw).abs() < 1e-5)
        .ok_or("Invalid control value")?;
    prefs.set(key, index)
}
