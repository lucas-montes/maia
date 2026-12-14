//! Converting between the two structured-output dialects.
//!
//! [`crate::StructuredOutput`], the derive macro and the hand-written schemas
//! (`receipt_ocr`, `firstrade_pdf`, `matching::assist`) emit Gemini's
//! `responseSchema`: JSON Schema plus `propertyOrdering`, `"nullable": true`
//! and `"format": "enum"`. OpenAI-style servers want plain JSON Schema, and
//! the ones that constrain decoding with a grammar built from it (Ollama,
//! llama.cpp, vLLM, Nvidia behind OpenRouter) read it literally:
//! - `nullable` means nothing to them, so a field could not be null and small
//!   models wrote `"[null]"`, `"(Not found)"` or a neighbour's text instead;
//! - `"format": "enum"` is refused outright ("Unknown format: enum");
//! - a property left out of `required` may be skipped, and small models
//!   skipped nearly all of them (VAT, address, receipt number);
//! - properties come in the order they are sent, so they are sent in
//!   `propertyOrdering` order (the workspace enables `preserve_order`) rather
//!   than alphabetically.
//!
//! So: `nullable` becomes `"type": [T, "null"]` (and `null` joins an `enum`),
//! `"format": "enum"` and `propertyOrdering` are dropped, properties are put
//! in `propertyOrdering` order, and every property is required. A required
//! nullable field is how OpenAI's strict mode spells "optional": the model
//! must write each key, in reading order, and may write `null`.

use serde_json::{Map, Value};

pub fn to_json_schema(gemini: &Value) -> Value {
    match gemini {
        Value::Object(map) => Value::Object(object(map)),
        Value::Array(items) => Value::Array(items.iter().map(to_json_schema).collect()),
        other => other.clone(),
    }
}

/// One schema node.
fn object(map: &Map<String, Value>) -> Map<String, Value> {
    let nullable = map.get("nullable") == Some(&Value::Bool(true));
    let mut out = Map::new();
    for (key, value) in map {
        match key.as_str() {
            "propertyOrdering" | "nullable" => {}
            "format" if value == "enum" => {}
            "properties" => {
                let order = ordering(map);
                out.insert(key.clone(), Value::Object(properties(value, &order)));
            }
            "required" => {}
            "type" if nullable => {
                out.insert(key.clone(), with_null(value));
            }
            "enum" if nullable => {
                let mut values = value.as_array().cloned().unwrap_or_default();
                if !values.contains(&Value::Null) {
                    values.push(Value::Null);
                }
                out.insert(key.clone(), Value::Array(values));
            }
            _ => {
                out.insert(key.clone(), to_json_schema(value));
            }
        }
    }
    if let Some(Value::Object(props)) = out.get("properties") {
        let all: Vec<Value> = props.keys().cloned().map(Value::String).collect();
        out.insert("required".into(), Value::Array(all));
    } else if let Some(required) = map.get("required") {
        out.insert("required".into(), required.clone());
    }
    out
}

/// The property names in `propertyOrdering`, when the node has it.
fn ordering(map: &Map<String, Value>) -> Vec<String> {
    map.get("propertyOrdering")
        .and_then(Value::as_array)
        .map(|names| {
            names
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The properties, each converted, those named in [order] first and in that
/// order. The keys are names, not keywords: they are never filtered.
fn properties(value: &Value, order: &[String]) -> Map<String, Value> {
    let Some(props) = value.as_object() else {
        return Map::new();
    };
    let mut out = Map::new();
    for name in order {
        if let Some(schema) = props.get(name) {
            out.insert(name.clone(), to_json_schema(schema));
        }
    }
    for (name, schema) in props {
        if !out.contains_key(name) {
            out.insert(name.clone(), to_json_schema(schema));
        }
    }
    out
}

fn with_null(ty: &Value) -> Value {
    match ty {
        Value::String(t) if t == "null" => ty.clone(),
        Value::String(t) => Value::Array(vec![Value::String(t.clone()), "null".into()]),
        Value::Array(types) if types.contains(&Value::String("null".into())) => ty.clone(),
        Value::Array(types) => {
            let mut types = types.clone();
            types.push("null".into());
            Value::Array(types)
        }
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn property_ordering_is_stripped_and_followed_at_every_depth() {
        let gemini = json!({
            "type": "object",
            "properties": {
                "store": { "type": "string" },
                "note": { "type": ["string", "null"] },
                "products": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": { "name": { "type": "string" }, "price": { "type": "number" } },
                        "propertyOrdering": ["price", "name"]
                    }
                }
            },
            "required": ["store"],
            "propertyOrdering": ["store", "note", "products"]
        });
        let schema = to_json_schema(&gemini);
        assert_eq!(
            schema,
            json!({
                "type": "object",
                "properties": {
                    "store": { "type": "string" },
                    "note": { "type": ["string", "null"] },
                    "products": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": { "name": { "type": "string" }, "price": { "type": "number" } },
                            "required": ["price", "name"]
                        }
                    }
                },
                "required": ["store", "note", "products"]
            })
        );
        let keys: Vec<&String> = schema["properties"].as_object().unwrap().keys().collect();
        assert_eq!(keys, ["store", "note", "products"], "sent in reading order");
        let item = schema["properties"]["products"]["items"]["properties"]
            .as_object()
            .unwrap();
        assert_eq!(item.keys().collect::<Vec<_>>(), ["price", "name"]);
    }

    #[test]
    fn nullable_becomes_a_null_type_and_every_property_is_required() {
        let gemini = json!({
            "type": "object",
            "properties": {
                "tax_id": { "type": "string", "nullable": true, "description": "d" },
                "unit": { "type": "string", "format": "enum", "enum": ["kg", "pcs"], "nullable": true },
                "total": { "type": "number" }
            },
            "required": ["total"]
        });
        assert_eq!(
            to_json_schema(&gemini),
            json!({
                "type": "object",
                "properties": {
                    "tax_id": { "type": ["string", "null"], "description": "d" },
                    "unit": { "type": ["string", "null"], "enum": ["kg", "pcs", null] },
                    "total": { "type": "number" }
                },
                "required": ["tax_id", "unit", "total"]
            })
        );
    }

    /// A property is a name, not a keyword: one called like a keyword is kept.
    #[test]
    fn a_property_named_like_a_keyword_is_kept() {
        let schema = json!({ "properties": { "propertyOrdering": { "type": "string" }, "nullable": { "type": "boolean" } } });
        assert_eq!(
            to_json_schema(&schema),
            json!({
                "properties": { "propertyOrdering": { "type": "string" }, "nullable": { "type": "boolean" } },
                "required": ["propertyOrdering", "nullable"]
            })
        );
    }
}
