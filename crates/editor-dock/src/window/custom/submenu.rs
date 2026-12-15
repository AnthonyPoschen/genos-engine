use super::config::{fields, text};
use crate::window::px;
use genos_json::{array, int, object, string, Value};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::window) enum MenuMode {
    #[default]
    Attached,
    Page,
    Floating,
    Fixed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::window) enum MenuSide {
    Auto,
    Left,
    #[default]
    Right,
    Above,
    Below,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::window) struct Submenu {
    pub mode: MenuMode,
    pub side: MenuSide,
    pub offset: [f32; 2],
}

impl Submenu {
    pub(super) fn parse(row: &Value, widget: &str) -> Result<Option<Self>, String> {
        let Some(menu) = row.get("submenu") else {
            return Ok(None);
        };
        if !matches!(widget, "color" | "choice") {
            return Err("submenu requires a color or choice widget".into());
        }
        Self::placement(menu)
            .map(Some)
            .map_err(|error| format!("submenu {error}"))
    }

    fn placement(menu: &Value) -> Result<Self, String> {
        fields(menu, &["mode", "side", "offset"])?;
        let mode = match text(menu, "mode")?.as_deref() {
            None | Some("attached") => MenuMode::Attached,
            Some("page") => MenuMode::Page,
            Some("floating") => MenuMode::Floating,
            Some("fixed") => MenuMode::Fixed,
            Some(_) => return Err("mode must be attached, page, floating or fixed".into()),
        };
        if mode == MenuMode::Page {
            if menu.get("side").is_some() || menu.get("offset").is_some() {
                return Err(
                    "page mode uses the parent bounds and accepts no side or offset".into(),
                );
            }
            return Ok(Self {
                mode,
                ..Self::default()
            });
        }
        if mode == MenuMode::Fixed {
            if menu.get("side").is_some() {
                return Err("fixed mode does not accept side".into());
            }
            let Some([x, y]) = menu.get("offset").and_then(Value::as_array) else {
                return Err("fixed mode requires offset [x, y] in pixels".into());
            };
            return Ok(Self {
                mode,
                offset: [offset(x)?, offset(y)?],
                ..Self::default()
            });
        }
        if menu.get("offset").is_some() {
            return Err("only fixed mode accepts offset".into());
        }
        let side = match text(menu, "side")?.as_deref() {
            None => MenuSide::default(),
            Some("auto") => MenuSide::Auto,
            Some("left") => MenuSide::Left,
            Some("right") => MenuSide::Right,
            Some("above") => MenuSide::Above,
            Some("below") => MenuSide::Below,
            Some(_) => return Err("side must be auto, left, right, above or below".into()),
        };
        Ok(Self {
            mode,
            side,
            ..Self::default()
        })
    }
}

fn offset(value: &Value) -> Result<f32, String> {
    let n = value
        .as_f64()
        .filter(|n| (-32768.0..=32768.0).contains(n))
        .ok_or("offset must contain two numbers between -32768 and 32768 px")?;
    px(n)
}

pub(super) fn example() -> Value {
    let picker = object([
        ("surface", string("settings")),
        ("bind", string("selection.color")),
        ("widget", string("color")),
        ("when", object([("kind", string("light"))])),
        (
            "submenu",
            object([
                ("mode", string("fixed")),
                ("offset", array(vec![int(340), int(48)])),
            ]),
        ),
    ]);
    object([
        ("action", string("validate")),
        (
            "patch",
            object([("components", object([("tint", picker)]))]),
        ),
    ])
}
