//! Declared outputs (arch D54, #325 Task 3): what a command answers on success, as one Rust
//! type per command. [`output_of`] makes both the schema `fin schema <cmd> --output` prints
//! (`schemars`', as the input's) and the check (the document deserialised into the type, every
//! object refusing unknown keys), so the schema cannot describe something the check does not
//! check and no JSON Schema validator is needed. A streamed answer (JSONL) declares its line
//! type with [`lines_of`].
//!
//! The check runs in tests only: with `test-hooks` and `FIN_TEST_CHECK_OUTPUT` (set for every
//! CLI test by `tests/support`), `output::ok` and `output::stream_line` check what the running
//! command prints against its declaration ([`crate::output::begin`], before dispatch). Exported
//! schemas never say `additionalProperties: false`: readers are tolerant (D39), the strictness
//! is the writer's.
//!
//! A command not yet typed is [`Output::Untyped`] and listed in
//! `tests/data/untyped-outputs.txt` (the list only shrinks; `check-registry.mjs` holds it to the
//! merge base). The plugin-command pattern is [`Output::Dynamic`]: its result is the plugin's.

use schemars::JsonSchema;

/// A JSON object whose members are its producer's own (a kind's params, a warning's details):
/// typed `object` in the schema, unlike a bare `Value` (#571: a value under a key typed
/// elsewhere has a type too).
pub type Object = Map<String, Value>;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};

use crate::registry::{Command, commands};

/// What a command answers on success.
#[derive(Clone, Copy)]
pub enum Output {
    /// Not declared yet (#325 Task 4): listed in `tests/data/untyped-outputs.txt`.
    Untyped,
    /// A shape that depends on what the command names: a plugin command's result (under the
    /// plugin spec), `fin schema <cmd>`'s JSON Schema of that command (#571 item 1).
    Dynamic,
    /// One JSON document, an object (it may carry `deprecated`, arch D54).
    Document(Shape),
    /// JSONL lines, each one value of the type; no `deprecated` (no line changes shape).
    Lines(Shape),
}

/// A declared type's schema and check.
#[derive(Clone, Copy)]
pub struct Shape {
    /// The exported schema: open, `deprecated` declared on a document.
    pub schema: fn() -> Value,
    /// `schemars`' schema as generated (closed objects included), for the tests.
    #[cfg(test)]
    pub raw: fn() -> Value,
    /// `Err(reason)` when the value is not one of the type.
    pub check: fn(&Value) -> Result<(), String>,
}

/// The notice a live alias's answer carries (arch D54, Task 1 point 2).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Deprecated {
    /// The alias the command was run as.
    pub command: String,
    /// The command's current name.
    #[serde(rename = "use")]
    pub use_name: String,
}

/// A timestamp: milliseconds since the Unix epoch, under a key ending in `At` (the output
/// conventions, #571; `scripts/output-conventions.mjs`). The schema says `format: unix-ms`, and
/// the check refuses a value from 1 to below [`UnixMs::FLOOR`] (1973-03-03 in ms, 5138 CE in
/// seconds), so a command that answers seconds fails its test; 0 (the epoch, a "none yet" some
/// records keep) passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct UnixMs(pub u64);

impl UnixMs {
    /// The smallest value taken: anything below is seconds (or a placeholder), not ms.
    pub const FLOOR: u64 = 100_000_000_000;
}

impl<'de> Deserialize<'de> for UnixMs {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = u64::deserialize(d)?;
        if v != 0 && v < Self::FLOOR {
            return Err(serde::de::Error::custom(format!(
                "{v} is not a timestamp in ms since the Unix epoch (seconds?)"
            )));
        }
        Ok(UnixMs(v))
    }
}

impl JsonSchema for UnixMs {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "UnixMs".into()
    }
    fn inline_schema() -> bool {
        true
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "integer",
            "format": "unix-ms",
            "minimum": 0,
            "description": "Milliseconds since the Unix epoch."
        })
    }
}

/// A warning (the output conventions, #571): the error document's shape, always in a list
/// named `warnings`. `details` is the code's own (any JSON).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Warning {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<crate::registry_output::Object>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

/// The check's half of a key that is always emitted, `null` or a value (#571 item 7): a
/// missing key is refused (serde takes a missing `Option` as `None` unless the field says how
/// to read it). Paired with `#[schemars(required, transform = crate::registry_output::or_null)]`,
/// so the schema says `required` and still admits `null` ([`or_null`]).
pub fn nullable<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d)
}

/// The schema's half of [`nullable`]: `#[schemars(required, transform = crate::registry_output::or_null)]` on an `Option<T>` makes the
/// property from `T`'s schema, which refuses `null`; this adds `null` back as `schemars` does
/// for an `Option` (a `type` gains `"null"`, a `const` or `enum` the value `null`, a schema
/// with subschemas becomes `anyOf: [it, {type: null}]`), so the key is required and nullable.
pub fn or_null(schema: &mut schemars::Schema) {
    let Some(obj) = schema.as_object_mut() else {
        if schema.as_bool() == Some(false) {
            *schema = schemars::json_schema!({ "type": "null" });
        }
        return;
    };
    let is_null = |v: &Value| v.get("type") == Some(&json!("null"));
    if obj.len() == 1
        && obj
            .get("anyOf")
            .and_then(Value::as_array)
            .is_some_and(|a| a.iter().any(is_null))
    {
        return;
    }
    if ["if", "allOf", "anyOf", "oneOf", "$ref"]
        .iter()
        .any(|k| obj.contains_key(*k))
    {
        let inner = Value::Object(std::mem::take(obj));
        *schema = schemars::json_schema!({ "anyOf": [inner, { "type": "null" }] });
        return;
    }
    match obj.get_mut("type") {
        Some(Value::Array(a)) if !a.contains(&json!("null")) => a.push(json!("null")),
        Some(t @ Value::String(_)) if t != "null" => *t = json!([t.take(), "null"]),
        _ => {}
    }
    if let Some(c) = obj.remove("const") {
        if !c.is_null() {
            obj.insert("enum".into(), json!([c, null]));
        }
    } else if let Some(Value::Array(e)) = obj.get_mut("enum")
        && !e.contains(&Value::Null)
    {
        e.push(Value::Null);
    }
}

/// The schema of an always-emitted, nullable stored value (#740): a reference to `T`'s
/// definition (a fin-core stored or model type, `STORED_DEFS` in
/// `scripts/output-conventions.mjs`) or `null`, marked `x-stored` where it is referenced, so
/// the output conventions take it as typed and leave its members alone. With
/// `#[serde(deserialize_with = "crate::registry_output::nullable")]` and `required`.
pub fn stored_or_null<T: JsonSchema>(g: &mut schemars::SchemaGenerator) -> schemars::Schema {
    let mut s = ref_or_null::<T>(g);
    s.insert("x-stored".into(), json!(true));
    s
}

/// The schema of an always-emitted, nullable stored value whose type `fin` cannot name (#740):
/// fin-probe's `Probe` (`fin` does not depend on fin-probe). The marker names the model
/// contract's definition (`"x-stored": "Probe"`, as the contracts' `stored` does), so the output
/// conventions type it by that definition; the check takes any object or `null`.
pub fn stored_probe_or_null(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({ "anyOf": [{ "type": "object", "x-stored": "Probe" }, { "type": "null" }] })
}

/// The schema of an always-emitted, nullable value of a named type: a reference to `T`'s
/// definition or `null` (`or_null` on a required `Option<T>` inlines `T`, so another crate's
/// type would lose its name). With `nullable` and `required`, as [`stored_or_null`].
pub fn ref_or_null<T: JsonSchema>(g: &mut schemars::SchemaGenerator) -> schemars::Schema {
    let inner = g.subschema_for::<T>();
    schemars::json_schema!({ "anyOf": [inner, { "type": "null" }] })
}

/// The schema of a stored value `fin` relays as it is, untouched (#740): a reference to `T`'s
/// definition marked `x-stored`, for a field kept as `Value` because `T` cannot be read back
/// here (a journal kind's payload). Its members are the producer's to check.
pub fn stored_value<T: JsonSchema>(g: &mut schemars::SchemaGenerator) -> schemars::Schema {
    let mut s = g.subschema_for::<T>();
    s.insert("x-stored".into(), json!(true));
    s
}

/// A command answering one document of type `T`.
pub const fn output_of<T: DeserializeOwned + JsonSchema>() -> Output {
    Output::Document(Shape {
        schema: document_schema::<T>,
        #[cfg(test)]
        raw: raw::<T>,
        check: check_document::<T>,
    })
}

/// A command answering JSONL lines of type `T`.
pub const fn lines_of<T: DeserializeOwned + JsonSchema>() -> Output {
    Output::Lines(Shape {
        schema: line_schema::<T>,
        #[cfg(test)]
        raw: raw::<T>,
        check: check_line::<T>,
    })
}

fn raw<T: JsonSchema>() -> Value {
    serde_json::to_value(schemars::schema_for!(T)).unwrap_or_else(|_| json!({}))
}

/// `schema` without `additionalProperties: false` anywhere.
fn open(schema: &mut Value) {
    match schema {
        Value::Object(m) => {
            if m.get("additionalProperties") == Some(&json!(false)) {
                m.remove("additionalProperties");
            }
            m.values_mut().for_each(open);
        }
        Value::Array(a) => a.iter_mut().for_each(open),
        _ => {}
    }
}

fn document_schema<T: JsonSchema>() -> Value {
    let mut schema = raw::<T>();
    let mut notice = raw::<Deprecated>();
    if let Some(m) = notice.as_object_mut() {
        m.remove("$schema");
        m.remove("title");
        m.insert(
            "description".into(),
            json!("Present when the command ran through a live alias (arch D54)."),
        );
    }
    if schema.get("properties").is_some() || schema["type"] == "object" {
        declare(&mut schema, notice);
    } else {
        // A command with several shapes is an untagged enum: `anyOf` (or `oneOf`) with no
        // top-level `properties`. Every object branch declares the notice; a `$ref` branch gets
        // it beside the `$ref`, leaving the shared definition as it is.
        let defs = schema.get("$defs").cloned().unwrap_or(Value::Null);
        for key in ["anyOf", "oneOf"] {
            let Some(branches) = schema.get_mut(key).and_then(Value::as_array_mut) else {
                continue;
            };
            for b in branches {
                let target = match b.get("$ref").and_then(Value::as_str) {
                    Some(r) => r.strip_prefix("#/$defs/").map(|n| &defs[n]),
                    None => Some(&*b),
                };
                if target.is_some_and(|t| t["type"] == "object") {
                    declare(b, notice.clone());
                }
            }
        }
    }
    open(&mut schema);
    schema
}

/// `deprecated` among `schema`'s properties (the map made if missing).
fn declare(schema: &mut Value, notice: Value) {
    if let Some(m) = schema.as_object_mut()
        && let Some(props) = m
            .entry("properties")
            .or_insert_with(|| json!({}))
            .as_object_mut()
    {
        props.insert("deprecated".into(), notice);
    }
}

fn line_schema<T: JsonSchema>() -> Value {
    let mut schema = raw::<T>();
    schema["x-stream"] = json!("jsonl");
    open(&mut schema);
    schema
}

fn check_line<T: DeserializeOwned>(v: &Value) -> Result<(), String> {
    serde_json::from_value::<T>(v.clone())
        .map(drop)
        .map_err(|e| e.to_string())
}

/// `deprecated` checked against its own type, the rest deserialised into `T` (serde cannot
/// flatten into a type that refuses unknown keys).
fn check_document<T: DeserializeOwned>(v: &Value) -> Result<(), String> {
    let mut v = v.clone();
    if let Some(notice) = v.as_object_mut().and_then(|m| m.remove("deprecated")) {
        serde_json::from_value::<Deprecated>(notice).map_err(|e| format!("deprecated: {e}"))?;
    }
    check_line::<T>(&v)
}

// ---- Reads (arch D41, #303; plan `2026-11-23-arch-seen-rev.md` Task 7) ------------------------

/// What other authors committed on the branch since the reader's read cursor, on a read's
/// answer (`crate::seen`). Present only when there is something to tell.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Since {
    /// The reader's cursor: what came after it is told.
    pub from_rev: u64,
    /// The last rev told; below the answer's `rev` when the list or the server's scan was cut
    /// (read again to hear the rest).
    pub through_rev: u64,
    /// The records of other authors in `(fromRev, throughRev]`, oldest first.
    pub others: Vec<SeenNotice>,
    /// The records the server found: `others` and those past the list (for a person, the
    /// server lists every author's, so those past the list may include the person's own).
    pub others_total: u64,
    /// One line per record, and one saying what is left untold.
    pub lines: Vec<String>,
}

/// One record of another author: who, when, and the entities it changed (`fin log <txId>`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SeenNotice {
    pub rev: u64,
    pub author: String,
    pub tx_id: String,
    /// At most 16 of the entity ids its diff names.
    pub ids: Vec<String>,
    pub ids_total: u64,
}

/// A read's declared output (a `Mark::Sees` row): `T` and an optional `since`.
pub const fn read_output_of<T: DeserializeOwned + JsonSchema>() -> Output {
    read_shape::<T, false>()
}

/// [`read_output_of`] for a read whose `T` has no `rev`: the answer gains a required one.
pub const fn read_output_with_rev<T: DeserializeOwned + JsonSchema>() -> Output {
    read_shape::<T, true>()
}

const fn read_shape<T: DeserializeOwned + JsonSchema, const REV: bool>() -> Output {
    Output::Document(Shape {
        schema: read_schema::<T, REV>,
        #[cfg(test)]
        raw: read_raw::<T, REV>,
        check: read_check::<T, REV>,
    })
}

#[cfg(test)]
fn read_raw<T: JsonSchema, const REV: bool>() -> Value {
    let mut schema = raw::<T>();
    with_read_keys(&mut schema, REV);
    schema
}

fn read_schema<T: JsonSchema, const REV: bool>() -> Value {
    let mut schema = document_schema::<T>();
    with_read_keys(&mut schema, REV);
    open(&mut schema);
    schema
}

/// `raw::<T>()` as a part of another schema: no `$schema` or `title`, its `$defs` taken out.
fn part<T: JsonSchema>() -> (Value, Map<String, Value>) {
    let mut schema = raw::<T>();
    let mut defs = Map::new();
    if let Some(m) = schema.as_object_mut() {
        m.remove("$schema");
        m.remove("title");
        if let Some(Value::Object(d)) = m.remove("$defs") {
            defs = d;
        }
    }
    (schema, defs)
}

/// `since` (and with `rev` a required `rev`) on `schema` when it is an object, else on each
/// object branch of its union (beside a `$ref`, as `deprecated` is); `Since`'s definitions
/// join `$defs`.
fn with_read_keys(schema: &mut Value, rev: bool) {
    let (since, defs) = part::<Since>();
    let (rev_schema, _) = part::<u64>();
    let add = |b: &mut Value| {
        let Some(m) = b.as_object_mut() else { return };
        if let Some(props) = m
            .entry("properties")
            .or_insert_with(|| json!({}))
            .as_object_mut()
        {
            props.insert("since".into(), since.clone());
            if rev {
                props.insert("rev".into(), rev_schema.clone());
            }
        }
        if rev
            && let Some(req) = m
                .entry("required")
                .or_insert_with(|| json!([]))
                .as_array_mut()
        {
            req.push(json!("rev"));
        }
    };
    if schema.get("properties").is_some() || schema["type"] == "object" {
        add(schema);
    } else {
        let all = schema.get("$defs").cloned().unwrap_or(Value::Null);
        for key in ["anyOf", "oneOf"] {
            for b in schema
                .get_mut(key)
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                let target = match b.get("$ref").and_then(Value::as_str) {
                    Some(r) => r.strip_prefix("#/$defs/").map(|n| &all[n]),
                    None => Some(&*b),
                };
                if target.is_some_and(|t| t["type"] == "object") {
                    add(b);
                }
            }
        }
    }
    if let Some(m) = schema.as_object_mut()
        && let Some(all) = m
            .entry("$defs")
            .or_insert_with(|| json!({}))
            .as_object_mut()
    {
        all.extend(defs);
    }
}

/// `since` checked against [`Since`] (and with `REV` a `rev`), the rest as [`check_document`].
fn read_check<T: DeserializeOwned, const REV: bool>(v: &Value) -> Result<(), String> {
    let mut v = v.clone();
    if let Some(m) = v.as_object_mut() {
        if let Some(since) = m.remove("since") {
            serde_json::from_value::<Since>(since).map_err(|e| format!("since: {e}"))?;
        }
        if REV {
            let rev = m.remove("rev").ok_or("missing field `rev`")?;
            serde_json::from_value::<u64>(rev).map_err(|e| format!("rev: {e}"))?;
        }
    }
    check_document::<T>(&v)
}

/// What `fin schema <cmd> --output` prints for `c`.
pub fn schema_of_output(c: &Command) -> Value {
    schema_for(c.id(), c.output)
}

fn schema_for(id: &str, output: Output) -> Value {
    let mut schema = match output {
        Output::Document(s) | Output::Lines(s) => (s.schema)(),
        Output::Untyped => json!({
            "description": "not declared yet (arch D54, #325): any JSON value",
            "x-untyped": true,
        }),
        Output::Dynamic => json!({
            "description": "its shape depends on what it names: a plugin command's result (the plugin's contract), or the JSON Schema `fin schema` prints",
            "x-dynamic": true,
        }),
    };
    schema["title"] = json!(id);
    schema
}

/// The plugin-command pattern's output (`plugin:<id>/<command>`, no registry row).
pub const PLUGIN_COMMAND_OUTPUT: Output = Output::Dynamic;

/// `fin schema --outputs`: `{version, outputs: {<id>: <schema>}}`, every declared output (and
/// the plugin-command pattern's), sorted by id; committed as `packages/contracts/fin-outputs.json`.
pub fn outputs() -> Value {
    let mut all = Map::new();
    for c in commands() {
        if matches!(c.output, Output::Document(_) | Output::Lines(_)) {
            all.insert(c.id().to_string(), schema_of_output(c));
        }
    }
    let pattern = crate::registry_rpcs_edit::PLUGIN_COMMAND;
    all.insert(
        pattern.to_string(),
        schema_for(pattern, PLUGIN_COMMAND_OUTPUT),
    );
    json!({ "version": 1, "outputs": all })
}

/// The `test-hooks` fixtures of the check (`tests/cli_output_schema.rs`): with
/// `FIN_TEST_OUTPUT_FIXTURE` set, `fin` answers a fixture's output under its own declaration
/// instead of running the command. `document-ok` matches; `document` carries a key its type
/// lacks; `lines` streams four lines, the third with such a key. Read only through
/// `backend::test_hook`, which reads nothing in a release build.
pub mod fixture {
    use fin_core::CoreError;
    use schemars::JsonSchema;
    use serde::Deserialize;
    use serde_json::{Value, json};

    use super::{lines_of, output_of};
    use crate::output;

    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct Fixture {
        #[allow(dead_code)]
        n: u32,
    }

    pub fn run() -> Option<Result<Value, CoreError>> {
        let which = crate::backend::test_hook("FIN_TEST_OUTPUT_FIXTURE")?;
        match which.to_str()? {
            "document-ok" => {
                output::begin_with("fixture.document", output_of::<Fixture>());
                Some(Ok(json!({ "n": 1 })))
            }
            "document" => {
                output::begin_with("fixture.document", output_of::<Fixture>());
                Some(Ok(json!({ "n": 1, "bogus": true })))
            }
            "lines" => {
                output::begin_with("fixture.lines", lines_of::<Fixture>());
                output::streaming();
                for n in 1..=4 {
                    let mut line = json!({ "n": n });
                    if n == 3 {
                        line["bogus"] = json!(true);
                    }
                    output::stream_line(&line);
                }
                Some(Ok(Value::Null))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "registry_output_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "registry_output_read_tests.rs"]
mod read_tests;
