//! The command table with its JSON schemas, computed once. REST/OpenAPI/MCP generators read this.

use crate::registry::{CommandSet, Confirm, Idempotency, McpHints, Registry, Scope, Tier};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::Arc;

/// Replace boolean sub-schemas (`true` = anything, emitted by schemars for free-form JSON values)
/// by their object equivalents. JSON Schema allows both, but the official TypeScript MCP SDK
/// validates `tools/list` with a Zod type that only accepts objects in `properties`, and one
/// such property makes the whole `listTools` call fail. Also rewrites schemars' `uint*`/`int8|16`
/// formats (unknown to validators) into `minimum`.
pub fn normalize_schema(v: &mut Value) {
    fn fix(x: &mut Value) {
        match x {
            Value::Bool(true) => *x = json!({}),
            Value::Bool(false) => *x = json!({"not": {}}),
            _ => normalize_schema(x),
        }
    }
    match v {
        Value::Object(m) => {
            match m.get("format").and_then(Value::as_str) {
                Some(f) if f.starts_with("uint") => {
                    m.remove("format");
                    m.entry("minimum").or_insert_with(|| json!(0));
                }
                Some("int8" | "int16") => {
                    m.remove("format");
                }
                _ => {}
            }
            for (k, child) in m.iter_mut() {
                match (k.as_str(), child) {
                    (
                        "properties" | "$defs" | "definitions" | "patternProperties",
                        Value::Object(map),
                    ) => {
                        map.values_mut().for_each(fix);
                    }
                    ("allOf" | "anyOf" | "oneOf" | "prefixItems", Value::Array(items)) => {
                        items.iter_mut().for_each(fix);
                    }
                    ("items" | "not" | "contains" | "propertyNames", c) => fix(c),
                    (_, c) => normalize_schema(c),
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(normalize_schema),
        _ => {}
    }
}

/// A registry entry with its JSON schemas.
#[derive(Debug, Clone, Serialize)]
pub struct CommandMeta {
    /// Command name.
    pub name: &'static str,
    /// Required scope.
    pub scope: Scope,
    /// LLM-oriented description.
    pub description: &'static str,
    /// Example input (parsed JSON).
    pub example: Value,
    /// Retry safety.
    pub idempotency: Idempotency,
    /// Needs explicit confirmation.
    pub needs_confirmation: bool,
    /// Tier in the prepare and commit protocol.
    pub tier: Tier,
    /// Capability required of integration and agent tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capability: Option<&'static str>,
    /// An agent holding the capability may run the command although it is commit tier.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub delegated: bool,
    /// Confirmation policy for agents.
    pub confirm: Confirm,
    /// Extra error codes.
    pub errors: &'static [&'static str],
    /// MCP annotation overrides.
    #[serde(skip)]
    pub mcp: McpHints,
    /// Not runnable on a device (see `CommandDef::needs_server`).
    pub server_only: bool,
    /// Limited by the caller's entity list.
    pub entity_scoped: bool,
    /// Commit command that consumes the confirmation this prepare command stores.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prepares: Option<&'static str>,
    /// Consumes a stored confirmation before running.
    pub consumes_confirmation: bool,
    /// JSON Schema of the input (normalised).
    pub input_schema: Value,
    /// JSON Schema of the output (normalised).
    pub output_schema: Value,
}

/// All commands with schemas.
#[derive(Debug, Clone)]
pub struct Catalog(pub Arc<Vec<CommandMeta>>);

impl Catalog {
    /// Build from the app's registry.
    pub fn build<D: CommandSet>() -> Self {
        let v = Registry::<D>::commands()
            .iter()
            .map(|c| {
                let (mut input_schema, mut output_schema) = (c.input_schema(), c.output_schema());
                normalize_schema(&mut input_schema);
                normalize_schema(&mut output_schema);
                CommandMeta {
                    name: c.name,
                    scope: c.scope,
                    description: c.description,
                    example: serde_json::from_str(c.example).unwrap_or(Value::Null),
                    idempotency: c.idempotency,
                    needs_confirmation: c.needs_confirmation,
                    tier: c.tier,
                    capability: c.capability,
                    delegated: c.delegated,
                    confirm: c.confirm,
                    errors: c.errors,
                    mcp: c.mcp,
                    server_only: c.needs_server(),
                    entity_scoped: c.entity_scoped,
                    prepares: c.prepares,
                    consumes_confirmation: c.consumes_confirmation,
                    input_schema,
                    output_schema,
                }
            })
            .collect();
        Catalog(Arc::new(v))
    }

    /// Look a command up.
    pub fn get(&self, name: &str) -> Option<&CommandMeta> {
        self.0.iter().find(|c| c.name == name)
    }

    /// Iterate in table order.
    pub fn iter(&self) -> impl Iterator<Item = &CommandMeta> {
        self.0.iter()
    }

    /// Number of commands.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the table is empty.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The command table with JSON Schemas as one pretty JSON document `{"commands": [{name, scope, description,
/// mutation, input, output}]}`. Feeds the TypeScript type generator (`packages/engine-loader/scripts/gen-types.mjs`):
/// an app exposes it from a tiny `examples/schemas.rs` (see `examples/counter`). Needs the `schemars` feature to
/// carry real schemas.
pub fn schema_document<D: CommandSet>() -> String {
    let commands: Vec<Value> = Catalog::build::<D>()
        .iter()
        .map(|c| {
            serde_json::json!({
                "name": c.name,
                "scope": c.scope.as_str(),
                "description": c.description,
                "input": c.input_schema,
                "output": c.output_schema,
            })
        })
        .collect();
    serde_json::to_string_pretty(&serde_json::json!({ "commands": commands })).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boolean_subschemas_become_objects() {
        let mut s = json!({
            "type": "object",
            "properties": {"a": true, "b": {"type": "string"}, "c": {"items": true}, "d": false},
            "$defs": {"X": true},
            "additionalProperties": true,
            "anyOf": [true, {"type": "null"}]
        });
        normalize_schema(&mut s);
        assert_eq!(s["properties"]["a"], json!({}));
        assert_eq!(s["properties"]["b"], json!({"type": "string"}));
        assert_eq!(s["properties"]["c"]["items"], json!({}));
        assert_eq!(s["properties"]["d"], json!({"not": {}}));
        assert_eq!(s["$defs"]["X"], json!({}));
        assert_eq!(
            s["additionalProperties"],
            json!(true),
            "additionalProperties may stay boolean"
        );
        assert_eq!(s["anyOf"][0], json!({}));
        let mut u = json!({"type": "integer", "format": "uint32"});
        normalize_schema(&mut u);
        assert_eq!(u, json!({"type": "integer", "minimum": 0}));
        let mut i = json!({"type": "integer", "format": "int16"});
        normalize_schema(&mut i);
        assert_eq!(i, json!({"type": "integer"}));
    }
}
