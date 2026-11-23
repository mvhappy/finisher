//! A ratchet on host paths in media job types (#327, arch D38).
//!
//! Walks the JSON Schemas of the documents a media worker reads (`in/snapshot.json`,
//! `in/manifest.json`) and of every media kind's params and result types, and collects each
//! string property whose name says it is a place on a machine (`path`, `dir`, `root`, `cache`,
//! `file`, `out`, `outDir`) or whose description says it is absolute. The set must equal the two
//! lists below: a new field fails the test, and so does an entry that no longer exists, so the
//! #327 tasks delete entries as they go.

use std::collections::BTreeSet;

use fin_media::jobs::*;
use schemars::{JsonSchema, Schema, schema_for};
use serde_json::{Map, Value};

/// Fields a worker document may still hold until #327's batch B (inventory rows 1–6b), and
/// answers a worker or the host gives that name a file, which are not job inputs (media spec
/// §3.2).
const WORKER_KNOWN: &[&str] = &[
    // #327 input: `in/snapshot.json`'s stored path (a schema-8 path verbatim; blanked by the
    // worker's snapshot projection for `legacy` locations).
    "Asset.path",
    // #327 input: the original's absolute path (rows 1 and 5).
    "OriginalFile.path",
    // #327 input: a media-cache proxy entry's directory (row 2).
    "ManifestProxy.dir",
    // #327 input: a `pcm48` entry's directory (row 3).
    "ManifestPcm.dir",
    // #327 input: `<server-data>/fonts` (row 4).
    "ManifestFonts.cache",
    // #327 input: a library's canonical root, in `ProxyParams.file` and `PcmParams.file`
    // (rows 6 and 6b).
    "ProxyLibraryFile.root",
    // answer, not an input: the export's project-relative path in the report.
    "ExportFile.path",
    // answer, not an input: relative to `out/`, then the frame's final path in the stored result.
    "LookFrame.file",
    // answer, not an input: the file in the frame's cache entry.
    "PreviewFrame.file",
    // answer, not an input: the plan's file name in its cache entry.
    "PreviewFramePlan.file",
    // answer, not an input: a sprite's file in the filmstrip entry.
    "StripSprite.file",
    // answer, not an input: a thumbnail's file in its entry.
    "ThumbItem.file",
];

/// Destinations the host commits to (inventory row 8): allowed in the submitted params for
/// good; the projected `start` is checked by #327 Task 5.
const HOST_ONLY: &[&str] = &[
    // #327 destination: where `media.look`'s `onSucceeded` moves the frames.
    "LookParams.outDir",
    // #327 destination: where `media.render`'s `onSucceeded` commits the export.
    "RenderParams.out",
];

/// Names a string property must not have unless listed.
const NAMES: &[&str] = &["path", "dir", "root", "cache", "file", "out", "outDir"];

fn schemas() -> Vec<Schema> {
    fn s<T: JsonSchema>() -> Schema {
        schema_for!(T)
    }
    vec![
        // The worker's inputs.
        s::<JobSnapshot>(),
        s::<RenderManifest>(),
        // Each media kind's params and results, and the documents beside them.
        s::<LookParams>(),
        s::<LookResult>(),
        s::<CapabilitiesParams>(),
        s::<MediaCapabilities>(),
        s::<BackendAvoid>(),
        s::<ShaderCacheParams>(),
        s::<ShaderCacheResult>(),
        s::<SvgCheckParams>(),
        s::<SvgCheckResult>(),
        s::<SvgChecks>(),
        s::<TemplateCheckParams>(),
        s::<TemplateCheckResult>(),
        s::<TemplateChecks>(),
        s::<MatteEncodeParams>(),
        s::<MatteEncodeResult>(),
        s::<TestMatteProducerParams>(),
        s::<TestMatteProducerResult>(),
        s::<ProbeDeepParams>(),
        s::<ProbeDeepResult>(),
        s::<ProxyParams>(),
        s::<ProxyResult>(),
        s::<ProxyStatus>(),
        s::<ThumbsParams>(),
        s::<ThumbItem>(),
        s::<StripIndex>(),
        s::<ThumbsRun>(),
        s::<ThumbsPlanRequest>(),
        s::<ThumbsPlan>(),
        s::<FramesParams>(),
        s::<FramesResult>(),
        s::<FeedGpu>(),
        s::<FeedMeta>(),
        s::<FramesPlanRequest>(),
        s::<FramesPlan>(),
        s::<PreviewFramesParams>(),
        s::<PreviewFrame>(),
        s::<PreviewFramesResult>(),
        s::<PreviewFramePlanRequest>(),
        s::<PreviewFramePlan>(),
        s::<PcmParams>(),
        s::<PcmResult>(),
        s::<WaveParams>(),
        s::<WaveResult>(),
        s::<ListenParams>(),
        s::<ListenResult>(),
        s::<RenderParams>(),
        s::<RenderResult>(),
        s::<ExportReport>(),
        s::<EncoderQualityParams>(),
        s::<EncoderQualityResult>(),
    ]
}

/// Follows `$ref` into `defs`.
fn resolve<'a>(v: &'a Value, defs: &'a Map<String, Value>) -> &'a Value {
    match v.get("$ref").and_then(Value::as_str) {
        Some(r) => r
            .rsplit('/')
            .next()
            .and_then(|name| defs.get(name))
            .map_or(v, |d| resolve(d, defs)),
        None => v,
    }
}

/// A string, a nullable string, a string through a reference or a union, or a list of them.
fn is_string(v: &Value, defs: &Map<String, Value>, depth: u8) -> bool {
    if depth > 8 {
        return false;
    }
    let v = resolve(v, defs);
    let types: Vec<&str> = match v.get("type") {
        Some(Value::String(t)) => vec![t.as_str()],
        Some(Value::Array(ts)) => ts.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    };
    if types.contains(&"string") {
        return true;
    }
    if types.contains(&"array")
        && let Some(items) = v.get("items")
    {
        return is_string(items, defs, depth + 1);
    }
    ["anyOf", "oneOf", "allOf"].iter().any(|k| {
        v.get(*k)
            .and_then(Value::as_array)
            .is_some_and(|xs| xs.iter().any(|x| is_string(x, defs, depth + 1)))
    })
}

fn description(v: &Value, defs: &Map<String, Value>) -> String {
    let own = v.get("description").and_then(Value::as_str).unwrap_or("");
    let target = resolve(v, defs)
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("");
    format!("{own} {target}").to_lowercase()
}

/// Every flagged `Type.field` in `v`'s properties and in those of its variants.
fn walk(ty: &str, v: &Value, defs: &Map<String, Value>, out: &mut BTreeSet<String>) {
    if let Some(props) = v.get("properties").and_then(Value::as_object) {
        for (name, p) in props {
            let flagged =
                NAMES.contains(&name.as_str()) || description(p, defs).contains("absolute");
            if flagged && is_string(p, defs, 0) {
                out.insert(format!("{ty}.{name}"));
            }
        }
    }
    for k in ["anyOf", "oneOf", "allOf"] {
        for x in v.get(k).and_then(Value::as_array).into_iter().flatten() {
            walk(ty, x, defs, out);
        }
    }
}

fn found() -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for schema in schemas() {
        let root = schema.as_value();
        let defs = root
            .get("$defs")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let title = root.get("title").and_then(Value::as_str).unwrap_or("?");
        walk(title, root, &defs, &mut out);
        for (name, def) in &defs {
            walk(name, def, &defs, &mut out);
        }
    }
    out
}

#[test]
fn media_job_types_name_no_new_host_path() {
    let found = found();
    let listed: BTreeSet<String> = WORKER_KNOWN
        .iter()
        .chain(HOST_ONLY)
        .map(|s| s.to_string())
        .collect();
    assert_eq!(
        listed.len(),
        WORKER_KNOWN.len() + HOST_ONLY.len(),
        "an entry is listed twice"
    );
    let new: Vec<_> = found.difference(&listed).collect();
    let gone: Vec<_> = listed.difference(&found).collect();
    assert!(
        new.is_empty() && gone.is_empty(),
        "host-path fields changed (#327).\n  new, not listed: {new:?}\n  listed, no longer found: {gone:?}"
    );
}

/// Shapes the walk must see, so that a schema form it misses cannot make the ratchet pass empty.
#[derive(JsonSchema)]
#[allow(dead_code)]
#[serde(rename_all = "camelCase")]
struct Probe {
    path: String,
    out_dir: Option<String>,
    root: Vec<String>,
    /// Absolute.
    somewhere: String,
    inner: ProbeInner,
    either: ProbeEnum,
    size: u64,
    name: String,
}

#[derive(JsonSchema)]
#[allow(dead_code)]
struct ProbeInner {
    #[schemars(with = "String")]
    dir: Option<std::path::PathBuf>,
}

#[derive(JsonSchema)]
#[allow(dead_code)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum ProbeEnum {
    A { file: String },
    B { cache: Option<String> },
}

#[test]
fn the_walk_sees_every_schema_shape() {
    let root = schema_for!(Probe);
    let root = root.as_value();
    let defs = root["$defs"].as_object().cloned().unwrap_or_default();
    let mut out = BTreeSet::new();
    walk("Probe", root, &defs, &mut out);
    for (name, def) in &defs {
        walk(name, def, &defs, &mut out);
    }
    let want: BTreeSet<String> = [
        "Probe.path",
        "Probe.outDir",
        "Probe.root",
        "Probe.somewhere",
        "ProbeInner.dir",
        "ProbeEnum.file",
        "ProbeEnum.cache",
    ]
    .map(String::from)
    .into();
    assert_eq!(out, want);
}
