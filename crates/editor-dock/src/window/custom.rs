//! Declarative workspace extensions. Files describe views, never executable commands.
mod config;
mod inspect;
mod registry;
mod submenu;

use super::Editor;
use crate::ui_layers::UiLayers;
use config::Layout;
use genos_json::{array, bool as flag, object, string, Value};
use genos_ui::{Action, PanelRow};
use std::{collections::BTreeMap, path::PathBuf};

pub(super) use config::{Component, Panel as ComponentPanel, Theme};
pub(super) use inspect::InspectRow;
pub(super) use registry::{Binding, Kind, Range};
pub(super) use submenu::{MenuMode, MenuSide, Submenu};
type Registry = BTreeMap<String, Binding>;

pub(super) struct Custom {
    layers: UiLayers,
    registry: Registry,
    unavailable: BTreeMap<String, String>,
    pub layout: Layout,
    actions: Vec<Action>,
    error: Option<String>,
}

impl Default for Custom {
    fn default() -> Self {
        let layers = UiLayers::default();
        let registry = registry::base();
        let parsed = Layout::parse(layers.effective(), &registry);
        Self {
            layers,
            registry,
            unavailable: BTreeMap::new(),
            actions: vec![],
            error: parsed.as_ref().err().cloned(),
            layout: parsed.unwrap_or_default(),
        }
    }
}

impl Custom {
    fn unbound(&self, id: &str) -> String {
        if inspect::ids().any(|name| name == id) {
            return format!(
                "{id} only applies to Inspect rows. Query editor.ui describe for an example"
            );
        }
        self.unavailable
            .get(id)
            .cloned()
            .unwrap_or_else(|| format!("unknown binding {id}. Query editor.ui bindings"))
    }

    fn rebuild(&mut self) -> Result<(), String> {
        self.layout = Layout::parse(self.layers.effective(), &self.registry)?;
        self.error = None;
        Ok(())
    }

    fn edit(&mut self, action: &str, args: &Value) -> Result<Value, String> {
        let scope = args.get("scope").map_or(Ok("session"), |v| {
            v.as_str().ok_or("scope must be a string")
        })?;
        let registry = &self.registry;
        let validate = |v: &Value| Layout::parse(v, registry).map(|_| ());
        match action {
            "reload" => self.layers.reload(validate)?,
            "save" => self.layers.save(scope, validate)?,
            _ => {
                let patch = args.get("patch").ok_or("provide a patch")?;
                let dry = action == "validate";
                let effective = self.layers.edit(scope, patch, dry, validate)?;
                if dry {
                    return Ok(object([("valid", flag(true)), ("effective", effective)]));
                }
            }
        }
        self.rebuild()?;
        Ok(self.describe())
    }

    fn describe(&self) -> Value {
        let example = object([
            ("action", string("apply")),
            (
                "patch",
                object([(
                    "components",
                    object([(
                        "object_height",
                        object([
                            ("bind", string("selection.y")),
                            ("widget", string("slider")),
                            ("label", string("Height")),
                            ("min", genos_json::int(-5)),
                            ("max", genos_json::int(20)),
                            ("when", object([("kind", string("light"))])),
                        ]),
                    )]),
                )]),
            ),
        ]);
        object([
            ("effective", self.layers.effective().clone()),
            ("layers", self.layers.describe()),
            ("error", self.error.as_ref().map_or(Value::Null, string)),
            ("targeting", string(concat!(
                "Use when on components, inspector rows and tools. Combine kind, scene, objects ",
                "(any stable handle, requires scene), groups (any), tags and components (all). ",
                "Declare membership in objects.<scene>.<handle> with groups, tags and components arrays. ",
                "Set tools.<name> = {when, sliders, enabled}. Toggle just enabled in session for temporary use. ",
                "Use project for durable presets. Use null to clear an override."
            ))),
            ("component_fields", string(concat!(
                "bind (required), widget (defaults to the first compatible widget), label, visible, ",
                "surface (viewport by default, settings for a row that follows the menu layout), ",
                "accent #RRGGBB, x, y, width, height in px, when (see targeting), min/max/step for sliders, ",
                "submenu for color or choice. For a light picker, set bind to selection.color and widget to color."
            ))),
            ("inspector_fields", string(concat!(
                "inspectors maps light, solid, wall, floor and model to ordered arrays. ",
                "Each array replaces that kind's page. Use [] to clear it or null to inherit. ",
                "Rows accept bind, label, widget, when (see targeting), slider min/max/step and submenu for color or choice. ",
                "For lights use light.mode for the White and RGB buttons. Filter any light row ",
                "with when.mode set to white or rgb. Use selection.color for the picker. ",
                "Query bindings for inspector-only rows. ",
                "The readable and writable flags cover direct editor.ui calls."
            ))),
            ("inspector_example", object([
                ("action", string("validate")),
                ("patch", object([("inspectors", object([("light", array(vec![
                    object([("bind", string("light.mode"))]),
                    object([("bind", string("light.brightness")), ("label", string("Power"))]),
                    object([("bind", string("light.warmth")), ("when", object([("mode", string("white"))]))]),
                    object([("bind", string("selection.color")), ("when", object([("mode", string("rgb"))])), ("submenu", object([("mode", string("page"))]))]),
                    object([("bind", string("object.tuning"))]),
                ]))]))])),
            ])),
            ("submenu_fields", string(concat!(
                "Use submenu on color or choice widgets in Inspect, Settings or the viewport. ",
                "The default light inspector sets mode page, which replaces the panel body without a side or offset. ",
                "Without submenu, color opens an attached picker and choice cycles. ",
                "For mode attached (default) or floating, use side right (default), left, above, below or auto. ",
                "For mode fixed, omit side and set offset [x,y] in pixels from the parent's top left. ",
                "Each offset accepts -32768 to 32768. Only fixed mode accepts offset."
            ))),
            ("submenu_example", submenu::example()),
            ("example", example),
            ("workflow", string(concat!(
                "Query bindings or probe with binding. validate and apply take a patch and default to session. ",
                "save requires scope system or project. reload keeps session edits. ",
                "Use null in a patch to remove an override."
            ))),
            ("save_example", object([("action", string("save")), ("scope", string("project"))])),
        ])
    }
}

fn blocked(id: &str, reason: &str) -> Value {
    object([
        ("id", string(id)),
        ("available", flag(false)),
        ("readable", flag(false)),
        ("writable", flag(false)),
        ("widgets", array(vec![])),
        ("reason", string(reason)),
    ])
}

impl Editor {
    /// Supply the native menu catalog before loading the workspace or serving discovery.
    pub fn set_ui_catalog(
        &mut self,
        rows: Vec<(String, PanelRow)>,
        blocked: Vec<(String, String)>,
    ) {
        self.custom.registry = registry::base();
        self.custom.unavailable = blocked
            .into_iter()
            .map(|(k, r)| (format!("setting.{k}"), r))
            .collect();
        self.refresh_ui_rows(rows);
    }

    /// Refresh only the settings the workspace currently displays.
    pub fn refresh_ui_rows(&mut self, rows: Vec<(String, PanelRow)>) {
        for key in &self.custom.layout.keys {
            if let Some(entry) = self.custom.registry.get_mut(&format!("setting.{key}")) {
                entry.reason = Some("setting currently unavailable".into());
            }
        }
        for (k, row) in rows {
            self.custom
                .registry
                .insert(format!("setting.{k}"), Binding::row(&k, row));
        }
    }

    /// Stable menu keys referenced by components and inspector rows.
    #[must_use]
    pub fn ui_keys(&self) -> &[String] {
        &self.custom.layout.keys
    }

    /// Deliver validated native actions once to the same host as the debug menu.
    pub fn take_ui_actions(&mut self) -> Vec<Action> {
        std::mem::take(&mut self.custom.actions)
    }

    /// Open with engine defaults plus the optional machine and project files.
    ///
    /// # Errors
    /// A malformed or unreadable file leaves defaults in place.
    pub fn load_ui(
        &mut self,
        system: Option<PathBuf>,
        project: Option<PathBuf>,
    ) -> Result<(), String> {
        let config = &mut self.custom;
        let registry = &config.registry;
        let result = config
            .layers
            .load(system, project, |v| Layout::parse(v, registry).map(|_| ()));
        config.rebuild()?;
        if let Err(error) = &result {
            config.error = Some(error.clone());
            self.live.note = format!("UI defaults • {error}");
        }
        result
    }

    pub(super) fn ui_status(&self) -> Value {
        object([
            ("tool", string("editor.ui")),
            (
                "components",
                genos_json::int(
                    i64::try_from(self.custom.layout.components.len()).unwrap_or_default(),
                ),
            ),
            (
                "error",
                self.custom.error.as_ref().map_or(Value::Null, string),
            ),
        ])
    }

    fn describe_binding(&self, id: &str) -> Value {
        if let Some(row) = self.inspect_binding(id) {
            return row;
        }
        let Some(binding) = self.binding(id) else {
            return blocked(id, &self.custom.unbound(id));
        };
        binding.describe(id)
    }

    /// Inspect the live binding catalog, read/write a target, or edit a UI layer.
    ///
    /// # Errors
    /// Reject invalid patch, unsupported operation, binding mismatch or failed save.
    pub fn ui_call(&mut self, args: &Value) -> Result<Value, String> {
        let Value::Object(fields) = args else {
            return Err("expected an object".into());
        };
        let action = args.get("action").map_or(Ok("describe"), |v| {
            v.as_str().ok_or("provide an action name")
        })?;
        let allowed: &[&str] = match action {
            "describe" | "reload" => &[],
            "bindings" | "read" => &["binding"],
            "write" => &["binding", "value"],
            "apply" | "validate" => &["scope", "patch"],
            "save" => &["scope"],
            _ => return Err(format!("unknown editor.ui action {action}")),
        };
        for (key, _) in fields {
            if (key != "action" && !allowed.contains(&key.as_str()))
                || fields.iter().filter(|(k, _)| k == key).count() != 1
            {
                return Err(format!("unexpected or repeated {key} for {action}"));
            }
        }
        let id = args
            .get("binding")
            .map(|v| v.as_str().ok_or("binding must be a string"))
            .transpose()?;
        match action {
            "describe" => Ok(self.custom.describe()),
            "bindings" => {
                if let Some(id) = id {
                    return Ok(self.describe_binding(id));
                }
                let bindings = self
                    .custom
                    .registry
                    .keys()
                    .chain(self.custom.unavailable.keys())
                    .map(|id| self.describe_binding(id))
                    .chain(inspect::ids().map(|id| self.describe_binding(id)));
                Ok(object([("bindings", array(bindings.collect()))]))
            }
            "read" => {
                let id = id.ok_or("provide a binding")?;
                let b = self.binding(id).ok_or_else(|| self.custom.unbound(id))?;
                if let Some(reason) = b.reason {
                    return Err(reason);
                }
                if matches!(b.kind, Kind::Button) {
                    return Err("button has no readable value".into());
                }
                Ok(b.describe(id))
            }
            "write" => {
                let id = id.ok_or("provide a binding")?;
                self.agent_write(id, args.get("value").unwrap_or(&Value::Null))?;
                Ok(object([("accepted", flag(true)), ("binding", string(id))]))
            }
            _ => {
                if let Some(Value::Object(tools)) = args.get("patch").and_then(|p| p.get("tools")) {
                    if let Some((name, _)) = tools.iter().find(|(name, _)| self.offer_exists(name))
                    {
                        return Err(format!("a temporary tool named {name} is already open"));
                    }
                }
                let result = self.custom.edit(action, args)?;
                if action != "validate" {
                    self.sync_submenu()?;
                }
                Ok(result)
            }
        }
    }
}
