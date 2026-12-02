//! Whether a command's answer is what its published output schema says
//! (`check-outputs`, which testkit turns on): every structured result a
//! test's node returns is checked, so every area test is a contract test
//! for the commands it reaches.
//!
//! It reads exactly the JSON Schema 2020-12 that schemars writes for the
//! contracts here, with subschemas inline: `type` (one or several),
//! `properties`, `required`, `additionalProperties`, `items`, `anyOf`,
//! `oneOf`, `allOf`, `enum`, `const`, the length, count and bound
//! keywords, and the `format`s schemars gives (`date-time`, the integer
//! widths, `float` and `double`). A keyword or format it does not know is
//! a mismatch too, so a schema it cannot read fails rather than passes.

use serde_json::{Map, Value};

/// Where an answer leaves its schema, and the rule it breaks there.
#[derive(Debug, PartialEq, Eq)]
pub struct Mismatch {
    /// A JSON pointer into the answer (`/sessions/0/name`), `""` for the
    /// whole answer.
    pub pointer: String,
    pub rule: String,
}

impl std::fmt::Display for Mismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let at = if self.pointer.is_empty() {
            "the answer"
        } else {
            &self.pointer
        };
        write!(f, "at {at}: {}", self.rule)
    }
}

/// Keywords that say what a value means, not what it may be.
const NOTES: &[&str] = &[
    "$schema",
    "title",
    "description",
    "default",
    "examples",
    "deprecated",
    "readOnly",
    "writeOnly",
];

/// Whether `value` is one `schema` allows: the first rule it breaks if not.
pub fn conforms(schema: &Value, value: &Value) -> Result<(), Mismatch> {
    check(schema, value, &mut String::new())
}

fn check(schema: &Value, value: &Value, at: &mut String) -> Result<(), Mismatch> {
    let fields = match schema {
        Value::Bool(true) => return Ok(()),
        Value::Bool(false) => return Err(broken(at, "the schema false allows nothing")),
        Value::Object(fields) => fields,
        other => return Err(broken(at, format!("{other} is not a schema"))),
    };
    for (keyword, rule) in fields {
        if NOTES.contains(&keyword.as_str()) || keyword.starts_with("x-") {
            continue;
        }
        match keyword.as_str() {
            "type" => kind(rule, value, at)?,
            "enum" => {
                let choices = rule.as_array().map(Vec::as_slice).unwrap_or_default();
                if !choices.contains(value) {
                    return Err(broken(at, format!("enum: {value} is not one of {rule}")));
                }
            }
            "const" => {
                if rule != value {
                    return Err(broken(at, format!("const: {value} is not {rule}")));
                }
            }
            "properties" | "required" | "additionalProperties" => {
                if let Value::Object(object) = value {
                    object_rule(keyword, rule, fields, object, at)?;
                }
            }
            "items" => {
                if let Value::Array(items) = value {
                    for (index, item) in items.iter().enumerate() {
                        within(at, &index.to_string(), |at| check(rule, item, at))?;
                    }
                }
            }
            "minItems" | "maxItems" => {
                if let Value::Array(items) = value {
                    bound(keyword, rule, items.len() as f64, at)?;
                }
            }
            "minLength" | "maxLength" => {
                if let Value::String(text) = value {
                    bound(keyword, rule, text.chars().count() as f64, at)?;
                }
            }
            "minimum" | "maximum" => {
                if let Some(number) = value.as_f64() {
                    bound(keyword, rule, number, at)?;
                }
            }
            "format" => format(rule, value, at)?,
            "anyOf" | "oneOf" | "allOf" => branches(keyword, rule, value, at)?,
            _ => {
                return Err(broken(
                    at,
                    format!("{keyword}: a keyword this check does not read"),
                ));
            }
        }
    }
    Ok(())
}

fn broken(at: &str, rule: impl Into<String>) -> Mismatch {
    Mismatch {
        pointer: at.to_owned(),
        rule: rule.into(),
    }
}

/// Checks under `step` of the pointer, which is restored afterwards.
fn within(
    at: &mut String,
    step: &str,
    check: impl FnOnce(&mut String) -> Result<(), Mismatch>,
) -> Result<(), Mismatch> {
    let length = at.len();
    at.push('/');
    at.push_str(&step.replace('~', "~0").replace('/', "~1"));
    let checked = check(at);
    at.truncate(length);
    checked
}

fn kind(rule: &Value, value: &Value, at: &str) -> Result<(), Mismatch> {
    let kinds: Vec<&str> = match rule {
        Value::String(one) => vec![one],
        Value::Array(many) => many.iter().filter_map(Value::as_str).collect(),
        _ => return Err(broken(at, format!("type: {rule} names no type"))),
    };
    let fits = |kind: &str| match kind {
        "null" => value.is_null(),
        "boolean" => value.is_boolean(),
        "string" => value.is_string(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        "number" => value.is_number(),
        "integer" => {
            value.is_i64() || value.is_u64() || value.as_f64().is_some_and(|n| n.fract() == 0.)
        }
        _ => false,
    };
    if let Some(unknown) = kinds.iter().find(|kind| {
        !matches!(
            **kind,
            "null" | "boolean" | "string" | "array" | "object" | "number" | "integer"
        )
    }) {
        return Err(broken(at, format!("type: {unknown} is no JSON type")));
    }
    if kinds.iter().any(|kind| fits(kind)) {
        Ok(())
    } else {
        Err(broken(
            at,
            format!("type: {} is not {}", json_kind(value), kinds.join(" or ")),
        ))
    }
}

fn json_kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}

/// `properties`, `required` or `additionalProperties` on an object;
/// `additionalProperties` reads `properties` beside it.
fn object_rule(
    keyword: &str,
    rule: &Value,
    schema: &Map<String, Value>,
    object: &Map<String, Value>,
    at: &mut String,
) -> Result<(), Mismatch> {
    match keyword {
        "properties" => {
            let Some(properties) = rule.as_object() else {
                return Err(broken(at, "properties: not an object"));
            };
            for (name, property) in properties {
                if let Some(field) = object.get(name) {
                    within(at, name, |at| check(property, field, at))?;
                }
            }
        }
        "required" => {
            for name in rule.as_array().into_iter().flatten() {
                let name = name.as_str().unwrap_or_default();
                if !object.contains_key(name) {
                    return Err(broken(at, format!("required: {name} is missing")));
                }
            }
        }
        _ => {
            let described = schema.get("properties").and_then(Value::as_object);
            for (name, field) in object {
                if described.is_some_and(|d| d.contains_key(name)) {
                    continue;
                }
                if *rule == Value::Bool(false) {
                    return Err(broken(
                        at,
                        format!("additionalProperties: {name} is not a described field"),
                    ));
                }
                within(at, name, |at| check(rule, field, at))?;
            }
        }
    }
    Ok(())
}

fn bound(keyword: &str, rule: &Value, measured: f64, at: &str) -> Result<(), Mismatch> {
    let Some(limit) = rule.as_f64() else {
        return Err(broken(at, format!("{keyword}: {rule} is not a number")));
    };
    let holds = if keyword.starts_with("min") {
        measured >= limit
    } else {
        measured <= limit
    };
    if holds {
        Ok(())
    } else {
        Err(broken(
            at,
            format!("{keyword}: {measured} is not within {limit}"),
        ))
    }
}

fn format(rule: &Value, value: &Value, at: &str) -> Result<(), Mismatch> {
    let name = rule.as_str().unwrap_or_default();
    let fits = |low: i128, high: i128| match value {
        Value::Number(number) => number
            .as_i64()
            .map(i128::from)
            .or_else(|| number.as_u64().map(i128::from))
            .is_some_and(|n| (low..=high).contains(&n)),
        // A format holds only for the type it is about.
        _ => true,
    };
    let holds = match name {
        "date-time" => value
            .as_str()
            .is_none_or(|text| text.parse::<jiff::Timestamp>().is_ok()),
        "float" | "double" => true,
        "int8" => fits(i8::MIN.into(), i8::MAX.into()),
        "int16" => fits(i16::MIN.into(), i16::MAX.into()),
        "int32" | "int" => fits(i32::MIN.into(), i32::MAX.into()),
        "int64" => fits(i64::MIN.into(), i64::MAX.into()),
        "uint8" => fits(0, u8::MAX.into()),
        "uint16" => fits(0, u16::MAX.into()),
        "uint32" => fits(0, u32::MAX.into()),
        "uint64" | "uint" => fits(0, u64::MAX.into()),
        _ => {
            return Err(broken(
                at,
                format!("format: {rule} is a format this check does not read"),
            ));
        }
    };
    if holds {
        Ok(())
    } else {
        Err(broken(at, format!("format: {value} is not a {name}")))
    }
}

fn branches(keyword: &str, rule: &Value, value: &Value, at: &mut String) -> Result<(), Mismatch> {
    let Some(branches) = rule.as_array() else {
        return Err(broken(at, format!("{keyword}: not a list of schemas")));
    };
    let mut held = Vec::new();
    let mut missed = Vec::new();
    for (index, branch) in branches.iter().enumerate() {
        match check(branch, value, at) {
            Ok(()) => held.push(index),
            Err(mismatch) => missed.push(format!("[{index}] {mismatch}")),
        }
    }
    let holds = match keyword {
        "anyOf" => !held.is_empty(),
        "oneOf" => held.len() == 1,
        _ => missed.is_empty(),
    };
    if holds {
        return Ok(());
    }
    let why = match keyword {
        "oneOf" if held.len() > 1 => format!("branches {held:?} all hold, and one must"),
        "allOf" => format!("a branch does not hold: {}", missed.join("; ")),
        _ => format!("no branch holds: {}", missed.join("; ")),
    };
    Err(broken(at, format!("{keyword}: {why}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use schemars::{JsonSchema, generate::SchemaSettings};
    use serde::Serialize;
    use serde_json::json;

    /// The schema a command publishes for `T`, as `Command::typed` makes it.
    fn schema<T: JsonSchema>() -> Value {
        SchemaSettings::draft2020_12()
            .with(|settings| {
                settings.inline_subschemas = true;
                settings.meta_schema = None;
            })
            .for_serialize()
            .into_generator()
            .into_root_schema_for::<T>()
            .into()
    }

    fn mismatch<T: JsonSchema>(value: Value) -> Mismatch {
        conforms(&schema::<T>(), &value).expect_err("a mismatch")
    }

    fn holds<T: JsonSchema + Serialize>(answer: T) {
        let value = serde_json::to_value(&answer).unwrap();
        conforms(&schema::<T>(), &value).unwrap();
    }

    #[allow(dead_code)]
    #[derive(Serialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct Session {
        name: String,
        width: u16,
        #[serde(skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        #[schemars(extend("format" = "date-time"))]
        seen: Option<String>,
        state: State,
        tags: Vec<Tag>,
    }

    #[allow(dead_code)]
    #[derive(Serialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    enum State {
        Active,
        Idle,
    }

    #[allow(dead_code)]
    #[derive(Serialize, JsonSchema)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    enum Tag {
        Label { text: String },
        Pinned,
    }

    #[allow(dead_code)]
    #[derive(Serialize, JsonSchema)]
    #[serde(untagged)]
    enum Either {
        Count(u8),
        Name { name: String },
    }

    #[test]
    fn what_serde_writes_holds() {
        holds(Session {
            name: "a".into(),
            width: 80,
            cwd: None,
            seen: Some("1970-01-01T00:00:00Z".into()),
            state: State::Idle,
            tags: vec![Tag::Label { text: "x".into() }, Tag::Pinned],
        });
        holds(Either::Count(3));
        holds(Either::Name { name: "a".into() });
        holds(std::collections::BTreeMap::from([("a".to_owned(), 1u32)]));
    }

    #[test]
    fn each_broken_rule_is_named_where_it_breaks() {
        let good = json!({
            "name": "a", "width": 80, "seen": null, "state": "idle",
            "tags": [{ "kind": "pinned" }],
        });
        conforms(&schema::<Session>(), &good).unwrap();
        let cases = [
            ("/name", json!(1), "type: a number is not string"),
            ("/width", json!(70000), "format: 70000 is not a uint16"),
            ("/width", json!(-1), "format: -1 is not a uint16"),
            (
                "/seen",
                json!("yesterday"),
                "format: \"yesterday\" is not a date-time",
            ),
            ("/state", json!("gone"), "enum"),
            (
                "/tags/0",
                json!({ "kind": "label" }),
                "oneOf: no branch holds",
            ),
        ];
        for (pointer, value, rule) in cases {
            let mut answer = good.clone();
            *answer.pointer_mut(pointer).unwrap() = value;
            let found = conforms(&schema::<Session>(), &answer).expect_err(pointer);
            let at = if pointer.starts_with("/tags") {
                "/tags/0"
            } else {
                pointer
            };
            assert_eq!(found.pointer, at, "{found}");
            assert!(found.rule.starts_with(rule), "{pointer}: {found}");
        }
        let mut missing = good.clone();
        missing.as_object_mut().unwrap().remove("seen");
        assert_eq!(
            mismatch::<Session>(missing).rule,
            "required: seen is missing"
        );
        let mut extra = good;
        extra["shell"] = json!("bash");
        assert!(
            mismatch::<Session>(extra)
                .rule
                .starts_with("additionalProperties")
        );
        assert!(mismatch::<Either>(json!(300)).rule.starts_with("anyOf"));
    }

    #[test]
    fn one_of_holds_for_exactly_one_branch() {
        let schema = json!({ "oneOf": [{ "type": "integer" }, { "minimum": 0 }] });
        conforms(&schema, &json!(-1)).unwrap();
        let bounds = json!({ "minimum": 0, "maximum": 9, "minLength": 2 });
        assert!(
            conforms(&bounds, &json!(10))
                .unwrap_err()
                .rule
                .starts_with("maximum")
        );
        assert!(
            conforms(&bounds, &json!(-1))
                .unwrap_err()
                .rule
                .starts_with("minimum")
        );
        assert!(
            conforms(&bounds, &json!("a"))
                .unwrap_err()
                .rule
                .starts_with("minLength")
        );
        let both = conforms(&schema, &json!(1)).unwrap_err();
        assert!(both.rule.contains("[0, 1] all hold"), "{both}");
    }

    #[test]
    fn what_it_does_not_read_is_a_mismatch() {
        let unread = conforms(&json!({ "$ref": "#/$defs/a" }), &json!(1)).unwrap_err();
        assert!(unread.rule.contains("does not read"), "{unread}");
        let format = conforms(&json!({ "format": "uri" }), &json!("x")).unwrap_err();
        assert!(format.rule.contains("does not read"), "{format}");
        // Notes and Ahjo's own marks are not rules.
        conforms(
            &json!({ "description": "d", "x-ahjo-image": true }),
            &json!(1),
        )
        .unwrap();
    }
}
