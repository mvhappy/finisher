//! A ratchet on host paths in media job types (#327, arch D38; plan
//! `2026-11-23-arch-job-inputs.md` Task 1).
//!
//! Walks the JSON Schemas of the documents a media worker reads (`in/snapshot.json`,
//! `in/manifest.json`) and of every media kind's params, results and side documents, and collects
//! each string property whose name says it is a place on a machine ([`path_like`]) or whose
//! description says it is absolute. The set must equal the lists below: a new field fails the
//! test, and so does an entry that no longer exists, so the #327 tasks delete entries as they go.
//! [`every_media_job_type_is_walked`] keeps the roots in step with `fin_media::jobs`.
//!
//! Not reachable from here: `start.job.extra` and `start.job.params` (TypeScript, rows 7 and 8:
//! the projected `start` is checked by finisherd's `jobs-materialiser.test.ts`) and `fin-jobs`'
//! `FileGrant`/`Dirs` (placement, row 9). The binding (`in/inputs.local.json`: [`InputBinding`])
//! is the one document that holds host paths: it is in [`NOT_WALKED`].
//!
//! #327's batch B emptied the list of host paths a worker document held (`WORKER_KNOWN`): media
//! documents name inputs ([`InputName`]), and `ManifestFonts.cache` became `cacheInput`.

use std::collections::BTreeSet;

use fin_media::jobs::*;
use schemars::{JsonSchema, Schema, schema_for};
use serde_json::{Map, Value};

/// The model's stored path in `in/snapshot.json` and an asset input's source in
/// `in/inputs.json`: relative to its root. A `legacy` location's path is schema 8's (often
/// absolute): the worker's snapshot blanks it (`JobSnapshot::for_worker`) and an input source
/// carries no `legacy` location, which fin-node's `no_worker_document_holds_a_host_path` checks
/// by value.
const SCHEMA_REPLACED: &[&str] = &["AssetLocation.path"];

/// Answers a worker or the host gives that name a file: not job inputs (media spec §3.2), allowed
/// for good.
const ANSWERS: &[&str] = &[
    // The export's project-relative path in the report.
    "ExportFile.path",
    // Relative to `out/`, then the frame's final path in the stored result.
    "LookFrame.file",
    // The file in the frame's cache entry.
    "PreviewFrame.file",
    // The plan's file name in its cache entry.
    "PreviewFramePlan.file",
    // A sprite's file in the filmstrip entry.
    "StripSprite.file",
    // A thumbnail's file in its entry.
    "ThumbItem.file",
];

/// Host-only fields of the submitted params (inventory row 8 and a library file's root): allowed
/// there for good; the kinds' `workerParams` leave them out of `start` (#327 Task 5).
const HOST_ONLY: &[&str] = &[
    // #327 destination: where `media.look`'s `onSucceeded` moves the frames.
    "LookParams.outDir",
    // #327 destination: where `media.render`'s `onSucceeded` commits the export.
    "RenderParams.out",
    // #327 host only: a library file's root, which the materialiser binds (stripped from the
    // worker's `media.proxy` and `media.pcm` params).
    "ProxyLibraryFile.root",
];

/// Words that name a place on a machine: a property is flagged when its name is one of them or
/// ends with one at a camelCase or snake_case boundary (`srcPath`, `font_dir`), any case, plural
/// or not; never a word that merely ends so (`profile`).
const SUFFIXES: &[&str] = &["path", "dir", "root", "file", "folder"];

/// Names flagged only as a whole word (any case).
const EXACT: &[&str] = &["out", "outdir", "cache"];

fn path_like(name: &str) -> bool {
    let lower = name.to_lowercase();
    if EXACT.contains(&lower.as_str()) {
        return true;
    }
    SUFFIXES.iter().any(|w| {
        [w.to_string(), format!("{w}s")].iter().any(|w| {
            if lower == *w {
                return true;
            }
            let Some(cut) = name.len().checked_sub(w.len()).filter(|&c| c > 0) else {
                return false;
            };
            lower.ends_with(w.as_str())
                && name.is_char_boundary(cut)
                && (name[cut..].starts_with(|c: char| c.is_uppercase())
                    || name[..cut].ends_with('_'))
        })
    })
}

fn schemas() -> Vec<Schema> {
    fn s<T: JsonSchema>() -> Schema {
        schema_for!(T)
    }
    vec![
        // The worker's inputs.
        s::<JobSnapshot>(),
        s::<RenderManifest>(),
        s::<JobInputs>(),
        s::<PcmRef>(),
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
        s::<TemplateSizeCheckParams>(),
        s::<TemplateSizeCheckResult>(),
        s::<TemplateChecks>(),
        s::<MatteEncodeParams>(),
        s::<MatteEncodeResult>(),
        s::<TestMatteProducerParams>(),
        s::<TestMatteProducerResult>(),
        s::<ProbeDeepParams>(),
        s::<MediaProbeParams>(),
        s::<ExportCheckParams>(),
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

/// A string, a nullable string, a string through a reference or a union, or a list, tuple or map
/// of them; never a string of a closed set.
fn is_string(v: &Value, defs: &Map<String, Value>, depth: u8) -> bool {
    if depth > 8 {
        return false;
    }
    let v = resolve(v, defs);
    // A closed set of values (`enum`, `const`: `JobMedia.copyPath`) names no place.
    if v.get("enum").is_some() || v.get("const").is_some() {
        return false;
    }
    let types: Vec<&str> = match v.get("type") {
        Some(Value::String(t)) => vec![t.as_str()],
        Some(Value::Array(ts)) => ts.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    };
    if types.contains(&"string") {
        return true;
    }
    if types.contains(&"array") {
        let tuple = v.get("prefixItems").and_then(Value::as_array);
        if tuple.is_some_and(|xs| xs.iter().any(|x| is_string(x, defs, depth + 1))) {
            return true;
        }
        if let Some(items) = v.get("items") {
            return is_string(items, defs, depth + 1);
        }
    }
    // A map of strings (`BTreeMap<String, String>`).
    if let Some(values) = v.get("additionalProperties").filter(|a| a.is_object()) {
        return is_string(values, defs, depth + 1);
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

/// Every flagged `Type.field` in `v`'s properties and in those of its variants, flattened parts
/// (`allOf`), and the inline objects under them (map values, list and tuple items; a referenced
/// type is walked under its own name).
fn walk(ty: &str, v: &Value, defs: &Map<String, Value>, out: &mut BTreeSet<String>) {
    walk_in(ty, v, defs, out, 0);
}

fn walk_in(ty: &str, v: &Value, defs: &Map<String, Value>, out: &mut BTreeSet<String>, depth: u8) {
    if depth > 8 || v.get("$ref").is_some() {
        return;
    }
    if let Some(props) = v.get("properties").and_then(Value::as_object) {
        for (name, p) in props {
            let flagged = path_like(name) || description(p, defs).contains("absolute");
            if flagged && is_string(p, defs, 0) {
                out.insert(format!("{ty}.{name}"));
            }
            walk_in(&format!("{ty}.{name}"), p, defs, out, depth + 1);
        }
    }
    for k in ["anyOf", "oneOf", "allOf", "prefixItems"] {
        for x in v.get(k).and_then(Value::as_array).into_iter().flatten() {
            walk_in(ty, x, defs, out, depth + 1);
        }
    }
    for k in ["items", "additionalProperties"] {
        if let Some(x) = v.get(k).filter(|x| x.is_object()) {
            walk_in(ty, x, defs, out, depth + 1);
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
    let lists = [SCHEMA_REPLACED, ANSWERS, HOST_ONLY];
    let listed: BTreeSet<String> = lists
        .iter()
        .flat_map(|l| l.iter())
        .map(|s| s.to_string())
        .collect();
    assert_eq!(
        listed.len(),
        lists.iter().map(|l| l.len()).sum::<usize>(),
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
/// A field typed `#[schemars(with = "Value")]` (`ProxyLibraryFile.rel`, `.expect`) is opaque to
/// the walk: its schema says nothing, so only its name can flag it.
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
    // Suffixes, any case, and plurals; never a word that merely ends so (`profile`).
    src_path: String,
    font_dir: Option<String>,
    paths: Vec<String>,
    folder: String,
    profile: String,
    copy_path: ProbeLabel,
    // A map of strings under a path-like name, and maps and tuples holding a flagged field.
    files: std::collections::BTreeMap<String, String>,
    by_name: std::collections::BTreeMap<String, ProbeInner>,
    pair_root: (u32, String),
    untagged: ProbeUntagged,
    #[serde(flatten)]
    flat: ProbeFlat,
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

#[derive(JsonSchema)]
#[allow(dead_code)]
#[serde(untagged, rename_all = "camelCase")]
enum ProbeUntagged {
    A {
        #[serde(rename = "lutFile")]
        lut_file: String,
    },
    B(u32),
}

#[derive(JsonSchema)]
#[allow(dead_code)]
#[serde(rename_all = "camelCase")]
enum ProbeLabel {
    ZeroCopy,
    Readback,
}

#[derive(JsonSchema)]
#[allow(dead_code)]
#[serde(rename_all = "camelCase")]
struct ProbeFlat {
    cache_root: String,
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
        "Probe.srcPath",
        "Probe.fontDir",
        "Probe.paths",
        "Probe.folder",
        "Probe.files",
        "Probe.pairRoot",
        "Probe.cacheRoot",
        "ProbeInner.dir",
        "ProbeEnum.file",
        "ProbeEnum.cache",
        "ProbeUntagged.lutFile",
    ]
    .map(String::from)
    .into();
    assert_eq!(
        out,
        want,
        "\n{}",
        serde_json::to_string_pretty(root).unwrap()
    );
}

/// Every module of `fin_media::jobs`, as `mod.rs` declares them.
const MODULES: &[(&str, &str)] = &[
    ("caps", include_str!("../src/jobs/caps.rs")),
    (
        "encoder_quality",
        include_str!("../src/jobs/encoder_quality.rs"),
    ),
    ("frames", include_str!("../src/jobs/frames.rs")),
    ("inputs", include_str!("../src/jobs/inputs.rs")),
    // The kinds' descriptors (#230): no schema types of their own.
    ("kind", include_str!("../src/jobs/kind.rs")),
    ("kinds", include_str!("../src/jobs/kinds_gen.rs")),
    ("listen", include_str!("../src/jobs/listen.rs")),
    ("look", include_str!("../src/jobs/look.rs")),
    ("manifest", include_str!("../src/jobs/manifest.rs")),
    ("matte", include_str!("../src/jobs/matte.rs")),
    ("media_probe", include_str!("../src/jobs/media_probe.rs")),
    ("pcm", include_str!("../src/jobs/pcm.rs")),
    ("pcm_read", include_str!("../src/jobs/pcm_read.rs")),
    (
        "preview_frames",
        include_str!("../src/jobs/preview_frames.rs"),
    ),
    ("probe", include_str!("../src/jobs/probe.rs")),
    ("proxy", include_str!("../src/jobs/proxy.rs")),
    ("render", include_str!("../src/jobs/render.rs")),
    (
        "render_report",
        include_str!("../src/jobs/render_report.rs"),
    ),
    ("shader_cache", include_str!("../src/jobs/shader_cache.rs")),
    ("svg_check", include_str!("../src/jobs/svg_check.rs")),
    (
        "template_check",
        include_str!("../src/jobs/template_check.rs"),
    ),
    ("thumbs", include_str!("../src/jobs/thumbs.rs")),
    ("wave", include_str!("../src/jobs/wave.rs")),
];

/// `JsonSchema` types of `fin_media::jobs` that no root reaches, on purpose.
const NOT_WALKED: &[&str] = &[
    // `in/inputs.local.json`: made where the worker runs, the one file of a job directory that
    // may hold a host path (#327, design point 3).
    "InputBinding",
    "Bound",
    "BoundFile",
];

/// The public `JsonSchema` types each module defines (a derive line, then `pub struct|enum`).
fn schema_types(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut derive = false;
    for line in src.lines().map(str::trim) {
        if line.starts_with("#[derive(") {
            derive = line.contains("JsonSchema");
        } else if let Some(rest) = line
            .strip_prefix("pub struct ")
            .or_else(|| line.strip_prefix("pub enum "))
        {
            if derive {
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                out.push(name);
            }
            derive = false;
        } else if !line.starts_with("#[") && !line.starts_with("///") && !line.starts_with("//") {
            derive = false;
        }
    }
    out
}

#[test]
fn every_media_job_type_is_walked() {
    let mods: BTreeSet<String> = include_str!("../src/jobs/mod.rs")
        .lines()
        .filter_map(|l| {
            let l = l.trim().strip_prefix("pub ").unwrap_or(l.trim());
            l.strip_prefix("mod ")?.strip_suffix(';').map(str::to_owned)
        })
        .collect();
    let listed: BTreeSet<String> = MODULES.iter().map(|(m, _)| m.to_string()).collect();
    assert_eq!(mods, listed, "a jobs module is not read here");
    let mut reached = BTreeSet::new();
    for schema in schemas() {
        let v = schema.as_value();
        reached.extend(v.get("title").and_then(Value::as_str).map(str::to_owned));
        if let Some(defs) = v.get("$defs").and_then(Value::as_object) {
            reached.extend(defs.keys().cloned());
        }
    }
    let unreached: Vec<String> = MODULES
        .iter()
        .flat_map(|(m, src)| {
            schema_types(src)
                .into_iter()
                .map(move |t| format!("{m}::{t}"))
        })
        .filter(|t| {
            let name = t.rsplit("::").next().unwrap();
            !reached.contains(name) && !NOT_WALKED.contains(&name)
        })
        .collect();
    assert!(
        unreached.is_empty(),
        "add these to `schemas()` or `NOT_WALKED`: {unreached:?}"
    );
}
