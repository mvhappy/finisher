//! The fake host's answers to host calls (host API 1.1; `apps/finisherd/src/plugins/host/
//! calls.ts` and `egress.ts` are the real ones), in the real host's order: the method's name
//! (one it does not serve is `INVALID_REQUEST {method, feature, reason: featureMissing}`, any
//! other `{reason: unknownMethod}`), the params decoded by the `fin-plugin-api` types
//! (`PLUGIN_PROTOCOL`), the method's permission against the manifest's (`PLUGIN_PERMISSION_DENIED {perm, missing:
//! grant}`), then the call: snapshot pages and the `fin view` text of the fixture, `log`
//! recorded, `net.fetch` to a declared `https` origin through the fake API and `net.read` of
//! the bodies it holds for the job ([`net`]), and `media.pcm` of a cold analyzer job's synthetic
//! input ([`media`]).
//!
//! A call outside the declared permissions, to an undeclared origin, of a method the host API
//! does not have, or that does not decode is a violation: the profile records each one.

use std::collections::HashMap;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use fin_jobs::JobError;
use fin_plugin_api::protocol::calls::{
    Log, NetFetch, NetRead, ProjectSnapshot, ProjectView, decode_params, reserved_method,
};
use fin_plugin_api::protocol::calls_analysis::MediaPcm;
use fin_plugin_api::protocol::{HostMethod, UI_KIND};
use fin_plugin_api::{FeatureId, Permission};
use serde_json::{Value, json};

use crate::fake_https::FakeApi;

mod media;
mod net;

use crate::fixtures::Snapshot;
pub use media::Media;

/// Answered `featureMissing`: this harness serves `media.pcm` (the `analyzer` profile, 8C Task
/// 26) but no analysis store and no job queue.
#[rustfmt::skip]
const HARNESS_PENDING: &[HostMethod] =
    &[HostMethod::AnalysisGet, HostMethod::AnalysisFind, HostMethod::JobSubmit];

/// The feature ids the fake host announces: the host's one availability set (arch D39), less
/// the methods this harness does not serve yet ([`HARNESS_PENDING`]).
pub fn announced_features() -> Vec<FeatureId> {
    let pending: Vec<FeatureId> = HARNESS_PENDING
        .iter()
        .map(|m| FeatureId::call(m.name()))
        .collect();
    fin_plugin_api::host_features()
        .into_iter()
        .filter(|f| !pending.contains(f))
        .collect()
}

/// A page of a paged reply, in bytes before base64 (the host's `PAGE_BYTES`, spec §24).
pub const PAGE_BYTES: usize = 768_000;
/// The largest `project.view` text, as JSON-encoded bytes (the host's `VIEW_BYTES`).
pub const VIEW_BYTES: usize = 768 * 1024;

/// A `log` call as the plugin made it (the real host scrubs it; the profile checks it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    /// The command and phase of the job that logged it.
    pub command: String,
    pub phase: &'static str,
    pub level: String,
    pub msg: String,
}

/// A call's reply and, when the call should not have been made, why.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub reply: Result<Value, JobError>,
    /// `(check, message)`: `permission` or `protocol`.
    pub violation: Option<(&'static str, String)>,
}

impl Answer {
    fn ok(value: Value) -> Answer {
        Answer {
            reply: Ok(value),
            violation: None,
        }
    }

    fn refused(e: JobError) -> Answer {
        Answer {
            reply: Err(e),
            violation: None,
        }
    }

    fn violation(e: JobError, check: &'static str, message: String) -> Answer {
        Answer {
            reply: Err(e),
            violation: Some((check, message)),
        }
    }
}

fn err(code: &str, message: impl Into<String>, details: Value) -> JobError {
    JobError::new(code, message).with_details(details)
}

/// The host side of the calls for one plugin and one fixture.
pub struct Calls {
    grants: Vec<Permission>,
    snapshot: Snapshot,
    api: Option<FakeApi>,
    bodies: HashMap<String, Vec<u8>>,
    next_handle: u64,
    /// The running job's command and phase.
    job: (String, &'static str),
    /// Every `log` call.
    pub logs: Vec<LogLine>,
    /// The running analyzer job's input (`media.pcm`); none for a warm job.
    pub media: Option<Media>,
    /// Whether the running job is a `plugin.ui` render (no `net.fetch`, no `job.submit`; #964).
    pub surface_job: bool,
}

impl Calls {
    pub fn new(grants: Vec<Permission>, snapshot: Snapshot, api: Option<FakeApi>) -> Calls {
        Calls {
            grants,
            snapshot,
            api,
            bodies: HashMap::new(),
            next_handle: 0,
            job: (String::new(), ""),
            logs: Vec::new(),
            media: None,
            surface_job: false,
        }
    }

    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    pub fn api(&self) -> Option<&FakeApi> {
        self.api.as_ref()
    }

    /// A job of `command` starts (its `log` calls are named by it).
    pub fn start_job(&mut self, command: &str, phase: &'static str) {
        self.job = (command.into(), phase);
    }

    /// The job ended: the bodies it held are released (`net.read` of them fails), and its
    /// input with them.
    pub fn end_job(&mut self) {
        self.bodies.clear();
        self.media = None;
        self.surface_job = false;
    }

    fn origins(&self) -> Vec<&str> {
        self.grants
            .iter()
            .flat_map(|g| match g {
                Permission::Net { origins } => origins.iter().map(|o| o.0.as_str()).collect(),
                _ => Vec::new(),
            })
            .collect()
    }

    pub fn answer(&mut self, raw_method: &str, params: &Value) -> Answer {
        // A `plugin.ui` render job gets neither `net.fetch` nor `job.submit` (fc §5.1 U7; #964).
        if self.surface_job {
            if raw_method == "net.fetch" {
                let e = err(
                    "EGRESS_DENIED",
                    "a plugin.ui render job may not call net.fetch",
                    json!({ "reason": "surfaceJob", "kind": UI_KIND }),
                );
                return Answer::violation(
                    e,
                    "permission",
                    "called net.fetch from a plugin.ui render job".into(),
                );
            }
            if raw_method == "job.submit" {
                let e = err(
                    "PLUGIN_PERMISSION_DENIED",
                    "a plugin.ui render job may not submit child jobs",
                    json!({ "perm": "jobs:submit", "reason": "surfaceJob" }),
                );
                return Answer::violation(
                    e,
                    "permission",
                    "called job.submit from a plugin.ui render job".into(),
                );
            }
        }
        // Plugin text echoed in a reply is clipped, so the reply always fits one line.
        let method = clip(raw_method);
        let method = method.as_str();
        // `HARNESS_PENDING` is answered as a feature this host lacks (the real host serves it).
        let pending =
            HostMethod::from_name(raw_method).is_some_and(|m| HARNESS_PENDING.contains(&m));
        let Some(m) = HostMethod::from_name(raw_method).filter(|_| !pending) else {
            let feature = if pending {
                Some(FeatureId::call(method))
            } else {
                reserved_method(method)
            };
            let e = match feature {
                Some(feature) => err(
                    "INVALID_REQUEST",
                    format!("{method} is not served by this host (it needs {feature})"),
                    json!({ "method": method, "feature": feature, "reason": "featureMissing" }),
                ),
                None => err(
                    "INVALID_REQUEST",
                    format!("{method} is not a host method"),
                    json!({ "method": method, "reason": "unknownMethod" }),
                ),
            };
            return Answer::violation(
                e,
                "protocol",
                format!("called {method}, which this host does not serve"),
            );
        };
        let params = match decode_params(m, params) {
            Ok(p) => p,
            Err(error) => {
                let error = clip(&error);
                let e = err(
                    "PLUGIN_PROTOCOL",
                    format!("the {method} call's params do not decode: {error}"),
                    json!({ "method": method, "error": error }),
                );
                return Answer::violation(
                    e,
                    "protocol",
                    format!("{method}'s params do not decode"),
                );
            }
        };
        let perm = match m {
            HostMethod::ProjectSnapshot | HostMethod::ProjectView => Some("project:read"),
            HostMethod::NetFetch | HostMethod::NetRead => Some("net"),
            HostMethod::Log => None,
            HostMethod::MediaPcm => Some("media:read"),
            HostMethod::AnalysisGet | HostMethod::AnalysisFind | HostMethod::JobSubmit => {
                unreachable!("answered above")
            }
        };
        if let Some(perm) = perm
            && !self.grants.iter().any(|g| g.key() == perm)
        {
            let e = err(
                "PLUGIN_PERMISSION_DENIED",
                format!("the plugin was not granted {perm}"),
                json!({ "perm": perm, "missing": "grant" }),
            );
            return Answer::violation(
                e,
                "permission",
                format!("called {method} without declaring {perm}"),
            );
        }
        // The params decoded by their type above, so these conversions hold.
        match m {
            HostMethod::Log => {
                let log: Log = serde_json::from_value(params).expect("decoded");
                let level = serde_json::to_value(log.level).ok();
                self.logs.push(LogLine {
                    command: self.job.0.clone(),
                    phase: self.job.1,
                    level: level
                        .and_then(|l| l.as_str().map(String::from))
                        .unwrap_or_default(),
                    msg: log.msg,
                });
                Answer::ok(json!({}))
            }
            HostMethod::ProjectSnapshot => {
                let p: ProjectSnapshot = serde_json::from_value(params).expect("decoded");
                self.snapshot_page(p.page.unwrap_or(0) as usize)
            }
            HostMethod::ProjectView => {
                let p: ProjectView = serde_json::from_value(params).expect("decoded");
                self.view(&p)
            }
            HostMethod::NetFetch => {
                let p: NetFetch = serde_json::from_value(params).expect("decoded");
                self.fetch(p)
            }
            HostMethod::NetRead => {
                let p: NetRead = serde_json::from_value(params).expect("decoded");
                self.read(&p)
            }
            HostMethod::MediaPcm => {
                let p: MediaPcm = serde_json::from_value(params).expect("decoded");
                self.pcm(&p)
            }
            HostMethod::AnalysisGet | HostMethod::AnalysisFind | HostMethod::JobSubmit => {
                unreachable!("answered above")
            }
        }
    }

    fn snapshot_page(&self, page: usize) -> Answer {
        let bytes = &self.snapshot.bytes;
        let pages = bytes.len().div_ceil(PAGE_BYTES).max(1);
        if page >= pages {
            return Answer::refused(err(
                "INVALID_REQUEST",
                format!("page {page} is past the snapshot's {pages} pages"),
                json!({ "page": page, "pages": pages }),
            ));
        }
        let end = ((page + 1) * PAGE_BYTES).min(bytes.len());
        let chunk = &bytes[(page * PAGE_BYTES).min(end)..end];
        Answer::ok(json!({
            "bytesB64": B64.encode(chunk),
            "page": page,
            "pages": pages,
            "rev": self.snapshot.rev,
        }))
    }

    fn view(&self, p: &ProjectView) -> Answer {
        match fin_core::view::screenplay(
            &self.snapshot.seen,
            p.range.as_deref(),
            p.budget.map(u64::from),
        ) {
            Ok(v) => {
                let lines: Vec<String> = v["lines"]
                    .as_array()
                    .map(|l| {
                        l.iter()
                            .filter_map(Value::as_str)
                            .map(String::from)
                            .collect()
                    })
                    .unwrap_or_default();
                Answer::ok(json!({ "text": cap_view(&lines) }))
            }
            Err(e) => Answer::refused(err(&e.code, e.message.clone(), e.details.clone())),
        }
    }
}

/// At most 128 characters of plugin-controlled `s`, an ellipsis marking a cut.
pub fn clip(s: &str) -> String {
    const MAX: usize = 128;
    if s.chars().count() <= MAX {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(MAX).collect();
    out.push('…');
    out
}

/// Headers the broker owns or that are hop-by-hop (`egress.ts`'s `REFUSED_HEADERS`).
const REFUSED_HEADERS: &[&str] = &[
    "host",
    "connection",
    "content-length",
    "transfer-encoding",
    "te",
    "trailer",
    "upgrade",
    "keep-alive",
    "expect",
    "proxy-authorization",
    "proxy-connection",
    "http2-settings",
];

/// Why the broker refuses a request header (`egress.ts`): a name that is not an RFC 9110
/// token, a hop-by-hop or broker-owned name, a value with CR, LF or NUL.
fn header_problem(name: &str, value: &str) -> Option<JobError> {
    let lower = name.to_ascii_lowercase();
    let token = !lower.is_empty()
        && lower
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+.^_`|~-".contains(&b));
    let refused = |extra: Value| {
        Some(err(
            "INVALID_REQUEST",
            "net.fetch refused the request (header)",
            json!({ "method": "net.fetch", "reason": "header" })
                .as_object()
                .map(|m| {
                    let mut m = m.clone();
                    if let Value::Object(e) = extra {
                        m.extend(e);
                    }
                    Value::Object(m)
                })
                .unwrap_or(Value::Null),
        ))
    };
    if !token || REFUSED_HEADERS.contains(&lower.as_str()) || lower.starts_with("proxy-") {
        let shown: String = lower.chars().take(64).collect();
        return refused(json!({ "name": shown }));
    }
    if value.contains(['\r', '\n', '\0']) {
        return refused(json!({ "name": clip(&lower), "problem": "value" }));
    }
    None
}

/// `lines` cut to whole lines so that their JSON encoding stays within [`VIEW_BYTES`].
fn cap_view(lines: &[String]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut size = 2;
    for l in lines {
        let n = Value::String(l.clone()).to_string().len() - 1;
        if size + n > VIEW_BYTES - 64 {
            out.push(format!(
                "… {} more lines cut at {VIEW_BYTES} bytes",
                lines.len() - out.len()
            ));
            break;
        }
        out.push(l.clone());
        size += n;
    }
    out.join("\n")
}

/// An `https` URL's origin (`https://host[:port]`, port 443 left out), host and path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub origin: String,
    pub host: String,
    pub path: String,
}

pub fn parse_https(url: &str) -> Result<Target, JobError> {
    let invalid = |reason: &str| {
        err(
            "INVALID_REQUEST",
            format!("net.fetch refused the request ({reason})"),
            json!({ "method": "net.fetch", "reason": reason }),
        )
    };
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err(invalid("url"));
    };
    let scheme = clip(&scheme.to_ascii_lowercase());
    if scheme != "https" {
        return Err(err(
            "EGRESS_NOT_HTTPS",
            format!("plugins reach the network over HTTPS only, not {scheme}:"),
            json!({ "scheme": scheme }),
        ));
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    if authority.contains('@') {
        return Err(invalid("userinfo"));
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !h.ends_with(']') || authority.starts_with('[') => {
            let port: u16 = p.parse().map_err(|_| invalid("port"))?;
            (h.to_ascii_lowercase(), Some(port))
        }
        _ => (authority.to_ascii_lowercase(), None),
    };
    if host.is_empty() {
        return Err(invalid("host"));
    }
    let origin = match port {
        Some(p) if p != 443 => format!("https://{host}:{p}"),
        _ => format!("https://{host}"),
    };
    let tail = tail.split('#').next().unwrap_or("");
    let path = if tail.starts_with('/') {
        tail.to_owned()
    } else {
        format!("/{tail}")
    };
    Ok(Target { origin, host, path })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echoed_text_is_clipped_and_headers_refused() {
        let long = "m".repeat(5000);
        let mut calls = Calls::new(Vec::new(), Snapshot::builtin(), None);
        let a = calls.answer(&long, &json!({}));
        let e = a.reply.unwrap_err();
        assert!(e.message.len() < 400 && e.details["method"].as_str().unwrap().ends_with('…'));
        for (name, value) in [
            ("Host", "x"),
            ("bad name", "x"),
            ("proxy-x", "x"),
            ("x-ok", "a\r\nb"),
        ] {
            assert_eq!(
                header_problem(name, value).unwrap().details["reason"],
                "header",
                "{name}"
            );
        }
        assert!(header_problem("Accept", "text/html").is_none());
    }

    #[test]
    fn urls_and_origins() {
        let t = parse_https("https://API.example.org/about?x=1#f").unwrap();
        assert_eq!(t.origin, "https://api.example.org");
        assert_eq!(t.path, "/about?x=1");
        assert_eq!(parse_https("https://h:443").unwrap().origin, "https://h");
        assert_eq!(
            parse_https("https://h:8443/").unwrap().origin,
            "https://h:8443"
        );
        assert_eq!(
            parse_https("http://h/").unwrap_err().code,
            "EGRESS_NOT_HTTPS"
        );
        assert_eq!(
            parse_https("https://u@h/").unwrap_err().code,
            "INVALID_REQUEST"
        );
    }
}
