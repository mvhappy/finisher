//! Plugin → host calls of host API 1.1 (`call {id, method, params}` → `reply`, Decision 2;
//! spec §3.6). Each call's params decode with these types before the host checks rights and
//! reach; a malformed call is `PLUGIN_PROTOCOL`. 8C's methods (`media.pcm`, `analysis.get`,
//! `analysis.find`, `job.submit`) take their types from [`super::calls_analysis`], 8K's
//! (`ui.state.set`, `ui.notify`, `ui.reveal`) from [`super::ui_calls`]. Methods of
//! later steps ([`RESERVED_METHODS`]) are not here: the host answers them
//! `INVALID_REQUEST {method, feature, reason: featureMissing}` (arch D39).

use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::calls_analysis::{AnalysisFind, AnalysisGet, JobSubmit, MediaPcm};
use super::ui_calls::{UiNotify, UiReveal, UiStateSet};
use crate::features::FeatureId;

/// The host methods: host API 1.1's and 8C's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum HostMethod {
    /// [`ProjectSnapshot`] → [`ProjectSnapshotPage`] (`project:read`).
    #[serde(rename = "project.snapshot")]
    ProjectSnapshot,
    /// [`ProjectView`] → [`ProjectViewText`] (`project:read`).
    #[serde(rename = "project.view")]
    ProjectView,
    /// [`NetFetch`] → [`NetFetchReply`] (`net`).
    #[serde(rename = "net.fetch")]
    NetFetch,
    /// [`NetRead`] → [`NetReadPage`] (`net`).
    #[serde(rename = "net.read")]
    NetRead,
    /// [`Log`] → `{}`.
    #[serde(rename = "log")]
    Log,
    /// [`MediaPcm`] → [`super::calls_analysis::MediaPcmReply`] (`media:read`; 8C).
    #[serde(rename = "media.pcm")]
    MediaPcm,
    /// [`AnalysisGet`] → [`super::calls_analysis::AnalysisGetReply`] (8C).
    #[serde(rename = "analysis.get")]
    AnalysisGet,
    /// [`AnalysisFind`] → [`super::calls_analysis::AnalysisFindReply`] (8C).
    #[serde(rename = "analysis.find")]
    AnalysisFind,
    /// [`JobSubmit`] → [`super::calls_analysis::JobSubmitReply`] (`jobs:submit`; 8C).
    #[serde(rename = "job.submit")]
    JobSubmit,
    /// [`UiStateSet`] → `{}`: a surface's state document (8K Task 9).
    #[serde(rename = "ui.state.set")]
    UiStateSet,
    /// [`UiNotify`] → `{}`: a toast for the people watching (8K Task 9).
    #[serde(rename = "ui.notify")]
    UiNotify,
    /// [`UiReveal`] → `{}`: a revealable surface shown to the people viewing the branch (8K Task 9).
    #[serde(rename = "ui.reveal")]
    UiReveal,
}

impl HostMethod {
    pub const ALL: [HostMethod; 12] = [
        HostMethod::ProjectSnapshot,
        HostMethod::ProjectView,
        HostMethod::NetFetch,
        HostMethod::NetRead,
        HostMethod::Log,
        HostMethod::MediaPcm,
        HostMethod::AnalysisGet,
        HostMethod::AnalysisFind,
        HostMethod::JobSubmit,
        HostMethod::UiStateSet,
        HostMethod::UiNotify,
        HostMethod::UiReveal,
    ];

    pub fn name(self) -> &'static str {
        match self {
            HostMethod::ProjectSnapshot => "project.snapshot",
            HostMethod::ProjectView => "project.view",
            HostMethod::NetFetch => "net.fetch",
            HostMethod::NetRead => "net.read",
            HostMethod::Log => "log",
            HostMethod::MediaPcm => "media.pcm",
            HostMethod::AnalysisGet => "analysis.get",
            HostMethod::AnalysisFind => "analysis.find",
            HostMethod::JobSubmit => "job.submit",
            HostMethod::UiStateSet => "ui.state.set",
            HostMethod::UiNotify => "ui.notify",
            HostMethod::UiReveal => "ui.reveal",
        }
    }

    pub fn from_name(name: &str) -> Option<HostMethod> {
        HostMethod::ALL.into_iter().find(|m| m.name() == name)
    }
}

/// `project.snapshot`: one page of the call's project and branch at the job's pinned `rev`,
/// as canonical JSON (page 0 when absent).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
}

/// One page of a snapshot; every page of one job has the same `rev`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
// A reply: decoded leniently (a field from a newer host is ignored).
#[serde(rename_all = "camelCase")]
pub struct ProjectSnapshotPage {
    /// At most the context's `pageBytes` before base64 (768,000 from finisherd; never above
    /// `PAGE_BYTES`).
    pub bytes_b64: String,
    pub page: u32,
    pub pages: u32,
    pub rev: u64,
}

/// `project.view`: the `fin view` text of the call's branch, cut by the host to fit one envelope
/// line (786,432 JSON-encoded bytes on finisherd); not paged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectView {
    /// `fin view --budget`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<u32>,
    /// `fin view --range` (`2s..5s`, `2s..`, `..5s`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
// A reply: decoded leniently (a field from a newer host is ignored).
#[serde(rename_all = "camelCase")]
pub struct ProjectViewText {
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    Get,
    Head,
    Post,
    Put,
    Patch,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Header {
    pub name: String,
    pub value: String,
}

/// An HTTPS request to one of the plugin's approved `net` origins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HttpRequest {
    pub method: HttpMethod,
    /// An `https://` URL.
    pub url: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<Header>,
    /// Before base64, at most the host's request-body cap (768,000 bytes on finisherd; a larger
    /// body is `EGRESS_TOO_LARGE`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_b64: Option<String>,
}

/// `net.fetch`: brokered HTTPS egress (Decision 10). `grant` names a secret grant; in 8B
/// every such request answers `SECRET_MISSING {name}` (injection is 8G's).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NetFetch {
    pub request: HttpRequest,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant: Option<String>,
}

/// The response's head; the body (at most 64 MiB) stays with the host and is read by
/// `net.read` through `handle` until the job ends (Decision 11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
// A reply: decoded leniently (a field from a newer host is ignored).
#[serde(rename_all = "camelCase")]
pub struct NetFetchReply {
    pub status: u16,
    pub headers: Vec<Header>,
    pub handle: String,
    /// The body's length in bytes.
    pub length: u64,
    /// A cross-origin redirect, returned unfollowed (its `location` is in `headers`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redirect_not_followed: Option<bool>,
}

/// `net.read`: a page of a held response body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NetRead {
    pub handle: String,
    pub offset: u64,
    /// At most the context's `pageBytes` (768,000 from finisherd; never above `PAGE_BYTES`).
    pub length: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
// A reply: decoded leniently (a field from a newer host is ignored).
#[serde(rename_all = "camelCase")]
pub struct NetReadPage {
    pub bytes_b64: String,
    /// Whether the page reaches the end of the body.
    pub eof: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

/// `log`: rate-limited, scrubbed and capped by the host, written to the server log, never
/// journaled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Log {
    pub level: LogLevel,
    pub msg: String,
}

/// Methods of later steps, typed by none of [`HostMethod`]: the host answers them
/// `INVALID_REQUEST {method, feature: "call:<method>", reason: featureMissing}` (arch D39, #300;
/// `secret.grant` is 8B Decision 10's, `media.file` 8H's, `media.frames` waits for the first
/// frame analyzer, 8C Decision 17). Each arrives under its `call:` id, added to
/// [`crate::features::HOST_FEATURES`] in the commit that serves it.
pub const RESERVED_METHODS: &[&str] = &["media.frames", "media.file", "secret.grant"];

/// The feature id a reserved method arrives under, if `method` is one.
pub fn reserved_method(method: &str) -> Option<FeatureId> {
    RESERVED_METHODS
        .contains(&method)
        .then(|| FeatureId::call(method))
}

fn roundtrip<T: Serialize + DeserializeOwned>(params: &Value) -> Result<Value, String> {
    let typed: T = serde_json::from_value(params.clone()).map_err(|e| e.to_string())?;
    serde_json::to_value(typed).map_err(|e| e.to_string())
}

/// `params` decoded by `method`'s type (unknown fields refused), as the canonical JSON the
/// host acts on; the decoder's message otherwise (the host answers `PLUGIN_PROTOCOL`).
pub fn decode_params(method: HostMethod, params: &Value) -> Result<Value, String> {
    match method {
        HostMethod::ProjectSnapshot => roundtrip::<ProjectSnapshot>(params),
        HostMethod::ProjectView => roundtrip::<ProjectView>(params),
        HostMethod::NetFetch => roundtrip::<NetFetch>(params),
        HostMethod::NetRead => roundtrip::<NetRead>(params),
        HostMethod::Log => roundtrip::<Log>(params),
        HostMethod::MediaPcm => {
            let p: MediaPcm = serde_json::from_value(params.clone()).map_err(|e| e.to_string())?;
            p.check()?;
            serde_json::to_value(p).map_err(|e| e.to_string())
        }
        HostMethod::AnalysisGet => roundtrip::<AnalysisGet>(params),
        HostMethod::AnalysisFind => roundtrip::<AnalysisFind>(params),
        HostMethod::JobSubmit => roundtrip::<JobSubmit>(params),
        HostMethod::UiStateSet => roundtrip::<UiStateSet>(params),
        HostMethod::UiNotify => roundtrip::<UiNotify>(params),
        HostMethod::UiReveal => {
            let p: UiReveal = serde_json::from_value(params.clone()).map_err(|e| e.to_string())?;
            p.check()?;
            serde_json::to_value(p).map_err(|e| e.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn decode_params_refuses_unknown_fields_and_wrong_types() {
        let ok = decode_params(HostMethod::ProjectSnapshot, &json!({ "page": 2 })).unwrap();
        assert_eq!(ok, json!({ "page": 2 }));
        assert_eq!(
            decode_params(HostMethod::ProjectSnapshot, &json!({})).unwrap(),
            json!({})
        );
        assert!(decode_params(HostMethod::ProjectSnapshot, &json!({ "page": -1 })).is_err());
        assert!(decode_params(HostMethod::ProjectView, &json!({ "extra": 1 })).is_err());
        assert!(decode_params(HostMethod::Log, &json!({ "level": "loud", "msg": "x" })).is_err());
        assert!(decode_params(HostMethod::Log, &json!(null)).is_err());
        let log = decode_params(HostMethod::Log, &json!({ "level": "warn", "msg": "x" })).unwrap();
        assert_eq!(log, json!({ "level": "warn", "msg": "x" }));
    }

    #[test]
    fn reserved_methods_are_not_host_methods() {
        for m in RESERVED_METHODS {
            assert!(HostMethod::from_name(m).is_none(), "{m}");
            assert_eq!(
                reserved_method(m).map(|f| f.to_string()),
                Some(format!("call:{m}"))
            );
        }
        assert_eq!(reserved_method("log"), None);
    }
}
