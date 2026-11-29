//! The analysis kinds (sub-project 8C Decision 26): `analysis.run` (`finisherd`) and
//! `model.fetch` (`fin-node`).
//!
//! Neither holds free text. Transcript text, model URLs and file names are never recorded
//! (plugins spec §11, "Never recorded"). An analyzer or a model is a [`Name`] only when its
//! declaring plugin is in `BUNDLED_PLUGINS` and the id is in `ANALYZERS` / `MODELS`; any other
//! is the journal's keyed hash of its raw id, so a registry plugin that declares `silero-vad`
//! is hashed. Sizes are log₂ buckets; the language is a `LANGUAGES` name (`other` for an
//! unlisted tag, `und` while not known), never absent.
//!
//! `provider` is `cpu` in 8C: the host only runs ONNX Runtime's CPU provider
//! (`PluginContext.runtimes.onnxruntime`), and says so; it is never guessed from a job.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::PluginKeys;
use super::jobs::JobOutcome;
use super::plugin::log2_bucket;
use crate::CoreError;
use crate::events::approx::{ApproxBytes, approx_struct};
use crate::events::class::{Code, Hashed, IdRef, Name};
use crate::events::kinds::{AnyPayload, decode_payload, require_kind};
use crate::events::names;

/// An analyzer as the journal names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum AnalyzerRef {
    #[serde(deserialize_with = "names::analyzer")]
    Name(Name),
    Hashed(Hashed),
}

/// A model as the journal names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum AnalysisModelRef {
    #[serde(deserialize_with = "names::model")]
    Name(Name),
    Hashed(Hashed),
}

impl ApproxBytes for AnalyzerRef {
    fn approx_bytes(&self) -> usize {
        12 + match self {
            AnalyzerRef::Name(n) => n.approx_bytes(),
            AnalyzerRef::Hashed(h) => h.approx_bytes(),
        }
    }
}

impl ApproxBytes for AnalysisModelRef {
    fn approx_bytes(&self) -> usize {
        12 + match self {
            AnalysisModelRef::Name(n) => n.approx_bytes(),
            AnalysisModelRef::Hashed(h) => h.approx_bytes(),
        }
    }
}

/// The execution provider of an analysis run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum AnalysisProvider {
    Cpu,
    Gpu,
}

/// `analysis.run`: one analysis answered, from a job or from the cache.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisRun {
    pub analyzer: AnalyzerRef,
    /// The models the run used, in the order given (none for a cache hit).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<AnalysisModelRef>,
    /// `LANGUAGES`.
    #[serde(deserialize_with = "names::language")]
    pub language: Name,
    pub outcome: JobOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Code")]
    pub code: Option<Code>,
    /// The input's seconds as a log₂ bucket; only a succeeded run has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "u8")]
    pub input_seconds_log2: Option<u8>,
    /// Run seconds per input second, times 1000; only a succeeded run has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "u32")]
    pub rtf_milli: Option<u32>,
    pub provider: AnalysisProvider,
    pub cache_hit: bool,
    pub attempts: u32,
    /// The committed artifact; only a succeeded run has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "IdRef")]
    pub artifact: Option<IdRef>,
}
approx_struct!(AnalysisRun {
    analyzer,
    models,
    language,
    outcome,
    code,
    input_seconds_log2,
    rtf_milli,
    provider,
    cache_hit,
    attempts,
    artifact
});

/// How a model fetch ended: downloaded, already placed, failed, or stopped by a person taking
/// its choice back (8C Task 29: `model.fetch` v2; not a failure, what arrived is kept).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ModelFetchOutcome {
    Ok,
    Failed,
    Cached,
    Cancelled,
}

/// `model.fetch`: one model fetch (a download, or a request for a placed model).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ModelFetch {
    pub model: AnalysisModelRef,
    /// The model's bytes as a log₂ bucket.
    pub bytes_log2: u8,
    pub outcome: ModelFetchOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Code")]
    pub code: Option<Code>,
    /// A file continued from an earlier attempt's `part.json`.
    pub resumed: bool,
    pub micros: u64,
}
approx_struct!(ModelFetch {
    model,
    bytes_log2,
    outcome,
    code,
    resumed,
    micros
});

fn invalid(kind: &str, m: impl Into<String>) -> CoreError {
    CoreError::new("EVENT_INVALID", m).with_details(json!({ "kind": kind }))
}

fn name_or_hash(
    named: Option<Name>,
    raw: &str,
    keys: &PluginKeys,
    wrap: fn(Name) -> Value,
) -> Option<Value> {
    match named {
        Some(n) => Some(wrap(n)),
        None => (keys.hash)(raw).map(|h| json!({ "hashed": h.as_str() })),
    }
}

fn analyzer_value(qualified: &str, plugin_id: &str, keys: &PluginKeys) -> Option<Value> {
    let named = qualified
        .strip_prefix(plugin_id)
        .and_then(|r| r.strip_prefix(':'))
        .and_then(|a| names::bundled_analyzer_name(plugin_id, a));
    name_or_hash(named, qualified, keys, |n| json!({ "name": n.as_str() }))
}

fn model_value(id: &str, plugin_id: &str, keys: &PluginKeys) -> Option<Value> {
    let named = names::bundled_model_name(plugin_id, id);
    name_or_hash(
        named,
        &format!("{plugin_id}:{id}"),
        keys,
        |n| json!({ "name": n.as_str() }),
    )
}

/// A BCP 47 tag's lower-cased primary subtag (`en-US` is `en`).
fn primary_language(tag: &str) -> String {
    let t = tag.to_ascii_lowercase();
    t.split(['-', '_']).next().unwrap_or("und").to_string()
}

fn take_str(obj: &mut Map<String, Value>, kind: &str, key: &str) -> Result<String, CoreError> {
    match obj.remove(key) {
        Some(Value::String(s)) => Ok(s),
        _ => Err(invalid(kind, format!("{key} is a string"))),
    }
}

fn take_u64(obj: &mut Map<String, Value>, kind: &str, key: &str) -> Result<Option<u64>, CoreError> {
    match obj.remove(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(Some)
            .ok_or_else(|| invalid(kind, format!("{key} is a non-negative integer"))),
    }
}

fn take_flag(obj: &mut Map<String, Value>, kind: &str, key: &str) -> Result<bool, CoreError> {
    match obj.remove(key) {
        Some(Value::Bool(b)) => Ok(b),
        _ => Err(invalid(kind, format!("{key} is a boolean"))),
    }
}

/// The payload `fin-node`'s `recordAnalysis` records for `kind` (`analysis.run` or
/// `model.fetch`, version 1) of plugin `plugin_id` (`@publisher/name`); `raw` holds only
/// fields this function reads, any other is dropped, so no free text can pass through.
///
/// - `analysis.run`: `analyzer` (the qualified id `<plugin id>:<analyzer>`), `models` (raw
///   ids), `language` (a tag), `outcome`, `code?`, `inputSeconds?` (whole seconds, bucketed
///   here), `rtfMilli?`, `provider` (`cpu`|`gpu`), `cacheHit`, `attempts`, `artifact?` (a
///   raw id, made an `IdRef`). `inputSeconds`, `rtfMilli` and `artifact` are kept only when
///   `outcome` is `succeeded`.
/// - `model.fetch`: `model` (the raw id), `bytes` (bucketed here), `outcome`, `code?`,
///   `resumed`, `micros`.
///
/// `None` when `keys` is `None` (the journal is off; nothing is hashed) or a needed key is
/// unavailable.
pub fn analysis_payload(
    kind: &str,
    kv: u16,
    plugin_id: &str,
    raw: Value,
    keys: Option<&PluginKeys>,
) -> Result<Option<AnyPayload>, CoreError> {
    if !matches!((kind, kv), ("analysis.run", 1) | ("model.fetch", 2)) {
        return Err(invalid(
            kind,
            format!("recordAnalysis takes analysis.run v1 and model.fetch v2, not {kind} v{kv}"),
        ));
    }
    let spec = require_kind(kind, kv)?;
    let Value::Object(mut raw) = raw else {
        return Err(invalid(kind, "the payload is not an object"));
    };
    let Some(keys) = keys else {
        return Ok(None);
    };
    let mut out = Map::new();
    let built = if kind == "analysis.run" {
        run_fields(&mut raw, &mut out, plugin_id, keys)?
    } else {
        fetch_fields(&mut raw, &mut out, plugin_id, keys)?
    };
    if !built {
        return Ok(None);
    }
    decode_payload(spec, &Value::Object(out)).map(Some)
}

fn copy(raw: &mut Map<String, Value>, out: &mut Map<String, Value>, keys: &[&str]) {
    for k in keys {
        if let Some(v) = raw.remove(*k).filter(|v| !v.is_null()) {
            out.insert((*k).into(), v);
        }
    }
}

fn run_fields(
    raw: &mut Map<String, Value>,
    out: &mut Map<String, Value>,
    plugin_id: &str,
    keys: &PluginKeys,
) -> Result<bool, CoreError> {
    let k = "analysis.run";
    let qualified = take_str(raw, k, "analyzer")?;
    let Some(analyzer) = analyzer_value(&qualified, plugin_id, keys) else {
        return Ok(false);
    };
    out.insert("analyzer".into(), analyzer);
    let mut models = Vec::new();
    match raw.remove("models") {
        None | Some(Value::Null) => {}
        Some(Value::Array(a)) => {
            for m in a {
                let Value::String(id) = m else {
                    return Err(invalid(k, "models are strings"));
                };
                let Some(v) = model_value(&id, plugin_id, keys) else {
                    return Ok(false);
                };
                models.push(v);
            }
        }
        Some(_) => return Err(invalid(k, "models is a list")),
    }
    out.insert("models".into(), Value::Array(models));
    let language = take_str(raw, k, "language").unwrap_or_else(|_| "und".into());
    out.insert("language".into(), json!(primary_language(&language)));
    copy(
        raw,
        out,
        &["outcome", "code", "provider", "cacheHit", "attempts"],
    );
    let succeeded = out.get("outcome") == Some(&json!("succeeded"));
    let seconds = take_u64(raw, k, "inputSeconds")?;
    let rtf = take_u64(raw, k, "rtfMilli")?;
    let artifact = raw.remove("artifact");
    if succeeded {
        if let Some(s) = seconds {
            out.insert("inputSecondsLog2".into(), json!(log2_bucket(s)));
        }
        if let Some(r) = rtf {
            out.insert("rtfMilli".into(), json!(r));
        }
        if let Some(Value::String(id)) = artifact {
            match (keys.id_ref)(&id) {
                Some(r) => {
                    out.insert("artifact".into(), json!(r.as_str()));
                }
                None => return Ok(false),
            }
        }
    }
    Ok(true)
}

fn fetch_fields(
    raw: &mut Map<String, Value>,
    out: &mut Map<String, Value>,
    plugin_id: &str,
    keys: &PluginKeys,
) -> Result<bool, CoreError> {
    let k = "model.fetch";
    let id = take_str(raw, k, "model")?;
    let Some(model) = model_value(&id, plugin_id, keys) else {
        return Ok(false);
    };
    out.insert("model".into(), model);
    let bytes = take_u64(raw, k, "bytes")?.unwrap_or(0);
    out.insert("bytesLog2".into(), json!(log2_bucket(bytes)));
    let resumed = take_flag(raw, k, "resumed")?;
    out.insert("resumed".into(), json!(resumed));
    copy(raw, out, &["outcome", "code", "micros"]);
    Ok(true)
}
