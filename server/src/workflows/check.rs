//! What a workflow must be before it is saved: a name, triggers and
//! conditions that can work, known steps whose settings fit their schema,
//! and its own settings.
//!
//! A step's schema is a small part of JSON Schema: `type` (`object`,
//! `string`, `integer`, `number`, `boolean`, `array`), `properties`,
//! `required`, `additionalProperties: false`, `items`, `enum`, `minimum`,
//! `maximum`, `minLength`. Other keywords are not looked at.

use rusqlite::Connection;
use serde_json::Value;

use super::{Condition, Registry, Trigger, Window, Workflow, engine::MAX_TRIES};

/// Why [value] does not fit [schema]; `at` names where, e.g. `settings.limit`.
pub fn settings(schema: &Value, value: &Value, at: &str) -> Result<(), String> {
    if let Some(ty) = schema.get("type").and_then(Value::as_str) {
        let fits = match ty {
            "object" => value.is_object(),
            "string" => value.is_string(),
            "integer" => value.is_i64() || value.is_u64(),
            "number" => value.is_number(),
            "boolean" => value.is_boolean(),
            "array" => value.is_array(),
            _ => true,
        };
        if !fits {
            return Err(format!("{at} must be {}", article(ty)));
        }
    }
    if let Some(options) = schema.get("enum").and_then(Value::as_array)
        && !options.contains(value)
    {
        let names: Vec<String> = options.iter().map(Value::to_string).collect();
        return Err(format!("{at} must be one of {}", names.join(", ")));
    }
    if let Some(n) = value.as_f64() {
        if let Some(min) = schema.get("minimum").and_then(Value::as_f64)
            && n < min
        {
            return Err(format!("{at} must be at least {min}"));
        }
        if let Some(max) = schema.get("maximum").and_then(Value::as_f64)
            && n > max
        {
            return Err(format!("{at} must be at most {max}"));
        }
    }
    if let (Some(s), Some(min)) = (
        value.as_str(),
        schema.get("minLength").and_then(Value::as_u64),
    ) && (s.chars().count() as u64) < min
    {
        return Err(format!("{at} is too short"));
    }
    if let (Some(items), Some(schema)) = (value.as_array(), schema.get("items")) {
        for (i, item) in items.iter().enumerate() {
            settings(schema, item, &format!("{at}[{i}]"))?;
        }
    }
    if let Some(object) = value.as_object() {
        let properties = schema.get("properties").and_then(Value::as_object);
        for name in schema
            .get("required")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if !object.contains_key(name) {
                return Err(format!("{at}.{name} is missing"));
            }
        }
        for (name, v) in object {
            match properties.and_then(|p| p.get(name)) {
                Some(schema) => settings(schema, v, &format!("{at}.{name}"))?,
                None if schema.get("additionalProperties") == Some(&Value::Bool(false)) => {
                    return Err(format!("{at}.{name} is not a setting"));
                }
                None => {}
            }
        }
    }
    Ok(())
}

fn article(ty: &str) -> String {
    match ty {
        "object" | "array" | "integer" => format!("an {ty}"),
        _ => format!("a {ty}"),
    }
}

fn window(w: &Window, at: &str) -> Result<(), String> {
    for (name, time) in [("start", &w.start), ("end", &w.end)] {
        if maia_read::ai_setup::minutes(time).is_none() {
            return Err(format!("{at}.{name} must be a time, HH:MM"));
        }
    }
    Ok(())
}

/// A kind of event is `<subject>.<verb>`, in lower case.
fn kind_ok(kind: &str) -> bool {
    let ok = |s: &str| {
        s.chars().next().is_some_and(|c| c.is_ascii_lowercase())
            && s.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    };
    kind.split_once('.')
        .is_some_and(|(subject, verb)| ok(subject) && verb.split('.').all(ok))
}

/// Why [w] cannot be saved. Every step is looked up in [registry]; a
/// workflow trigger must name another workflow that exists.
pub fn workflow(registry: &Registry, conn: &Connection, w: &Workflow) -> Result<(), String> {
    if w.name.trim().is_empty() {
        return Err("a workflow needs a name".into());
    }
    for (i, t) in w.triggers.iter().enumerate() {
        let at = format!("triggers[{i}]");
        match t {
            Trigger::Daily { window: win } => window(win, &at)?,
            Trigger::Every { minutes } if *minutes == 0 => {
                return Err(format!("{at}.minutes must be at least 1"));
            }
            Trigger::Every { .. } => {}
            Trigger::Event { kinds } => {
                if kinds.is_empty() {
                    return Err(format!("{at}.kinds needs a kind of event"));
                }
                if let Some(bad) = kinds.iter().find(|k| !kind_ok(k)) {
                    return Err(format!(
                        "{at}: “{bad}” is not a kind of event (subject.verb)"
                    ));
                }
            }
            Trigger::Workflow { workflow, .. } => {
                if *workflow == w.id {
                    return Err(format!("{at}: a workflow cannot follow itself"));
                }
                let exists: bool = conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM workflows WHERE id = ?1)",
                        [workflow],
                        |r| r.get(0),
                    )
                    .map_err(|e| e.to_string())?;
                if !exists {
                    return Err(format!("{at}: there is no workflow {workflow}"));
                }
            }
        }
    }
    for (i, c) in w.conditions.iter().enumerate() {
        let at = format!("conditions[{i}]");
        match c {
            Condition::Window { window: win } => window(win, &at)?,
            Condition::FieldEquals { field, .. } | Condition::FieldContains { field, .. }
                if field.split('.').any(str::is_empty) =>
            {
                return Err(format!("{at}.field must be a path such as data.state"));
            }
            _ => {}
        }
    }
    if w.steps.is_empty() {
        return Err("a workflow needs a step".into());
    }
    for (i, call) in w.steps.iter().enumerate() {
        let Some(step) = registry.get(&call.step) else {
            return Err(format!("steps[{i}]: there is no step {}", call.step));
        };
        let at = format!("steps[{i}].settings");
        settings(&step.settings_schema(), &call.settings, &at)?;
        step.check(conn, &call.settings)
            .map_err(|e| format!("{at}.{e}"))?;
    }
    settings(&own_settings_schema(), &w.settings, "settings")
}

/// The schema of a workflow's own settings.
pub fn own_settings_schema() -> Value {
    serde_json::json!({
        "type": "object",
        "properties": {
            "maxTries": { "type": "integer", "minimum": 1, "maximum": MAX_TRIES },
        },
        "additionalProperties": false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn settings_fit_their_schema_or_say_where_not() {
        let schema = json!({
            "type": "object",
            "properties": {
                "limit": { "type": "integer", "minimum": 1, "maximum": 10 },
                "mode": { "type": "string", "enum": ["fast", "slow"] },
                "names": { "type": "array", "items": { "type": "string", "minLength": 1 } },
            },
            "required": ["limit"],
            "additionalProperties": false,
        });
        let check = |v: Value| settings(&schema, &v, "settings");
        assert_eq!(
            check(json!({ "limit": 3, "mode": "fast", "names": ["a"] })),
            Ok(())
        );
        assert_eq!(check(json!({})), Err("settings.limit is missing".into()));
        assert_eq!(
            check(json!({ "limit": 1.5 })),
            Err("settings.limit must be an integer".into())
        );
        assert_eq!(
            check(json!({ "limit": 11 })),
            Err("settings.limit must be at most 10".into())
        );
        assert_eq!(
            check(json!({ "limit": 1, "mode": "medium" })),
            Err(r#"settings.mode must be one of "fast", "slow""#.into())
        );
        assert_eq!(
            check(json!({ "limit": 1, "names": ["a", ""] })),
            Err("settings.names[1] is too short".into())
        );
        assert_eq!(
            check(json!({ "limit": 1, "other": true })),
            Err("settings.other is not a setting".into())
        );
        assert_eq!(check(json!([])), Err("settings must be an object".into()));
    }

    #[test]
    fn a_kind_of_event_is_subject_dot_verb() {
        assert!(kind_ok("receipt.read"));
        assert!(kind_ok("product.line_linked"));
        assert!(kind_ok("stage.ocr.done"));
        for bad in [
            "receipt",
            "Receipt.read",
            ".read",
            "receipt.",
            "receipt read",
        ] {
            assert!(!kind_ok(bad), "{bad}");
        }
    }
}
