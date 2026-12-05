//! The edit tools' schemas say what the handlers accept: a client that
//! follows the schema is not refused.

use genos_mcp::inspect;
use genos_mcp::json::Value;

fn property(tool: &str, field: &str) -> Value {
    let spec = inspect::command_specs().into_iter().find(|s| s.name == tool);
    spec.and_then(|s| s.schema.get("properties").and_then(|p| p.get(field)).cloned()).unwrap_or(Value::Null)
}

fn kind(value: &Value) -> Option<&str> {
    value.get("type").and_then(Value::as_str)
}

#[test]
fn vectors_and_factors_are_declared_as_numbers_not_strings() {
    let translation = property("set_transform", "translation");
    assert_eq!(kind(&translation), Some("array"), "{translation:?}");
    assert_eq!(translation.get("maxItems").and_then(Value::as_i64), Some(3));
    assert_eq!(property("set_transform", "rotation").get("maxItems").and_then(Value::as_i64), Some(4));
    assert_eq!(kind(&property("set_material", "roughness")), Some("number"));
    assert_eq!(kind(&property("set_material", "base_color")), Some("array"));
    assert_eq!(kind(&property("set_transform", "id")), Some("string"));
}

#[test]
fn no_string_field_is_described_as_numbers() {
    for spec in inspect::command_specs() {
        let Some(Value::Object(fields)) = spec.schema.get("properties") else { continue };
        for (name, field) in fields {
            let said = field.get("description").and_then(Value::as_str).unwrap_or_default();
            let numeric = ["numbers", "quaternion", "0 to 1"].iter().any(|w| said.contains(w));
            assert!(!(numeric && kind(field) == Some("string")), "{}.{name} says {said:?} but is declared a string", spec.name);
        }
    }
}
