//! `fin analysis get|marks|status` (plan 8C Task 20a; Gitea #684 decision 5): thin views over
//! the analysis cache's read RPCs (8C Task 17, read half). `get` answers one page of
//! `analysis.get` as the server sends it (`cursor`/`nextCursor`, `firstWord`, `firstSegment`,
//! `firstSilence`, `transcript`), its transcript slice checked by `fin` first
//! ([`crate::transcripts::check_page`]: an adopted artifact is not validated by the host);
//! `marks` is `analysis.marks`; `status` is `analysis.status` for the project, or with `--cache`
//! the cache's totals (`library.read`). `run` comes with 8C's run half. `fin models ls|fetch`
//! (`models.rs`) is the model manager's surface; removing a model stays the console's
//! (`finisherd models rm`, human-only).

use clap::{Args, Subcommand};
use fin_core::CoreError;
use fin_core::analysis::Transcript;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Globals, target_branch};
use crate::backend::Backend;
use crate::output::usage;
use crate::transcripts::{check_page, read_failed};

#[derive(Debug, Clone, Subcommand)]
pub enum AnalysisCmd {
    /// One page of a cached analysis artifact (`analysis.get`).
    Get(GetArgs),
    /// A transcript's marks in a window (`analysis.marks`).
    Marks(MarksArgs),
    /// What the project can read from the analysis cache, or with --cache its totals.
    Status(StatusArgs),
}

/// An artifact by ref, or the newest of a kind made from an asset's file.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct GetArgs {
    /// `ar:<kind>:<hex16>`, an artifact serving the project.
    #[arg(long = "ref", value_name = "ar:…", conflicts_with = "asset")]
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<String>,
    #[arg(long, value_name = "a", required_unless_present = "artifact")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    /// With --asset: the kind (default `transcript`).
    #[arg(long, value_name = "kind", requires = "asset")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The page's first item (the last page's `nextCursor`).
    #[arg(long, value_name = "n")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<u64>,
    /// The page's size cap in bytes (65,536 to 768,000).
    #[arg(long, value_name = "n")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<u64>,
    /// The first page's `contentBlake3`: a changed artifact is `ARTIFACT_STALE`.
    #[arg(long, value_name = "hash")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<String>,
}

/// Marks of set `set` (`words`, `segments`, `silences`, `fillers`) in `[fromMs, toMs)`.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct MarksArgs {
    #[arg(value_name = "ar:…")]
    #[serde(rename = "ref")]
    pub artifact: String,
    #[arg(long, value_name = "set")]
    pub set: String,
    #[arg(long, value_name = "ms")]
    pub from_ms: u64,
    #[arg(long, value_name = "ms")]
    pub to_ms: u64,
    /// At most this many (1 to 2000; every k-th is kept past it).
    #[arg(long, value_name = "n", default_value_t = 200)]
    pub max_marks: u64,
}

#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StatusArgs {
    /// The cache's totals over every project (needs library.read).
    #[arg(long)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cache: bool,
}

/// One page as `analysis.get` sent it, its transcript slice checked.
fn checked(page: Value) -> Result<Value, CoreError> {
    let Some(slice) = page.get("transcript") else {
        return Ok(page);
    };
    let artifact = page["artifact"].as_str().unwrap_or_default();
    let t: Transcript = serde_json::from_value(slice.clone()).map_err(|e| {
        read_failed(
            artifact,
            "json",
            None,
            format!("the page does not parse: {e}"),
        )
    })?;
    let first =
        ["firstWord", "firstSegment", "firstSilence"].map(|k| page[k].as_u64().unwrap_or(0));
    let count = page["wordCount"].as_u64().unwrap_or(0);
    let duration = page["durationMs"].as_u64().unwrap_or(0);
    check_page(artifact, &t, first, count, duration)?;
    Ok(page)
}

pub fn run(backend: &dyn Backend, g: &Globals, cmd: &AnalysisCmd) -> Result<Value, CoreError> {
    match cmd {
        AnalysisCmd::Get(a) => {
            let mut p = json!({});
            match (&a.artifact, &a.asset) {
                (Some(r), None) => p["ref"] = json!(r),
                (None, Some(asset)) => {
                    p["asset"] = json!(asset);
                    p["kind"] = json!(a.kind.as_deref().unwrap_or("transcript"));
                    p["branch"] = json!(target_branch(backend, g)?);
                }
                _ => {
                    return Err(usage(
                        "analysis get needs exactly one of --ref and --asset",
                        json!({ "alternatives": ["ref", "asset"] }),
                        "pass --ref ar:… or --asset <a>",
                    ));
                }
            }
            for (key, v) in [("cursor", a.cursor), ("maxBytes", a.max_bytes)] {
                if let Some(v) = v {
                    p[key] = json!(v);
                }
            }
            if let Some(e) = &a.expect {
                p["expect"] = json!(e);
            }
            checked(backend.project_call("analysis.get", p)?)
        }
        AnalysisCmd::Marks(a) => backend.project_call(
            "analysis.marks",
            json!({ "ref": a.artifact, "set": a.set, "fromMs": a.from_ms, "toMs": a.to_ms,
                    "maxMarks": a.max_marks }),
        ),
        AnalysisCmd::Status(a) if a.cache => backend.server_call("analysis.status", json!({})),
        AnalysisCmd::Status(_) => backend.project_call(
            "analysis.status",
            json!({ "branch": target_branch(backend, g)? }),
        ),
    }
}

/// The declared outputs (arch D54, #325).
#[path = "analysis_out.rs"]
pub mod out;

/// `fin models ls|fetch`.
#[path = "models.rs"]
pub mod models;
