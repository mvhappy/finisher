//! `net.fetch` through the fake API and `net.read` of the bodies it holds for the job.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use fin_plugin_api::protocol::calls::{HttpRequest, NetFetch, NetRead};
use serde_json::{Value, json};

use fin_plugin_api::protocol::HostMethod;

use super::{Answer, Calls, PAGE_BYTES, Violation, clip, err, header_problem, parse_https};

impl Calls {
    pub(super) fn fetch(&mut self, p: NetFetch) -> Answer {
        if let Some(name) = p.grant.as_deref().map(clip) {
            return Answer::refused(err(
                "SECRET_MISSING",
                format!(
                    "no secret named {name} is bound to this plugin (secret injection is not served before 8G)"
                ),
                json!({ "name": name }),
            ));
        }
        let HttpRequest {
            method,
            url,
            headers,
            body_b64,
        } = p.request;
        let target = match parse_https(&url) {
            Ok(t) => t,
            Err(e) => return Answer::refused(e),
        };
        if !self.origins().contains(&target.origin.as_str()) {
            let origin = clip(&target.origin);
            let e = err(
                "EGRESS_DENIED",
                format!("{origin} is not an origin this plugin was approved to reach"),
                json!({ "origin": origin }),
            );
            let why = format!("fetched {origin}, an origin its net permission does not name");
            return Answer::violation(e, "permission", why);
        }
        let body = match body_b64.map(|b| B64.decode(b)).transpose() {
            Ok(b) => b.unwrap_or_default(),
            Err(_) => {
                return Answer::refused(err(
                    "PLUGIN_PROTOCOL",
                    "the request body is not base64",
                    json!({ "method": "net.fetch", "reason": "bodyB64" }),
                ));
            }
        };
        if body.len() > PAGE_BYTES {
            return Answer::refused(err(
                "EGRESS_TOO_LARGE",
                format!("the request body is over {PAGE_BYTES} bytes"),
                json!({ "what": "request", "limit": PAGE_BYTES }),
            ));
        }
        let method = serde_json::to_value(method)
            .ok()
            .and_then(|m| m.as_str().map(String::from))
            .unwrap_or_default();
        if let Some(refused) = headers
            .iter()
            .find_map(|h| header_problem(&h.name, &h.value))
        {
            return Answer::refused(refused);
        }
        let headers: Vec<(String, String)> =
            headers.into_iter().map(|h| (h.name, h.value)).collect();
        let Some(api) = &self.api else {
            return Answer::refused(err(
                "EGRESS_UNREACHABLE",
                "the fake API is not running",
                json!({ "origin": target.origin, "reason": "noApi" }),
            ));
        };
        match api.fetch(&target.host, &method, &target.path, &headers, &body) {
            Ok(r) => {
                self.next_handle += 1;
                let handle = format!("b{}", self.next_handle);
                let length = r.body.len();
                self.bodies.insert(handle.clone(), r.body);
                let headers: Vec<Value> = r
                    .headers
                    .iter()
                    .map(|(k, v)| json!({ "name": k, "value": v }))
                    .collect();
                Answer::ok(
                    json!({ "status": r.status, "headers": headers, "handle": handle, "length": length }),
                )
            }
            Err(reason) => Answer::refused(err(
                "EGRESS_UNREACHABLE",
                format!("{} does not answer: {reason}", target.origin),
                json!({ "origin": target.origin, "reason": "connect" }),
            )),
        }
    }

    pub(super) fn read(&self, p: &NetRead) -> Answer {
        let invalid = |message: String, details: Value| {
            Answer::refused(err("INVALID_REQUEST", message, details))
        };
        if p.length as usize > PAGE_BYTES {
            return invalid(
                format!("a net.read page is at most {PAGE_BYTES} bytes"),
                json!({ "reason": "pageTooLarge", "limit": PAGE_BYTES }),
            );
        }
        let Some(body) = self.bodies.get(&p.handle) else {
            return invalid(
                "net.read names no body this job holds".into(),
                json!({ "reason": "unknownHandle" }),
            );
        };
        let offset = p.offset as usize;
        if offset > body.len() {
            return invalid(
                format!("offset {offset} is past the body's {} bytes", body.len()),
                json!({ "reason": "offset", "length": body.len() }),
            );
        }
        let end = (offset + p.length as usize).min(body.len());
        Answer::ok(json!({ "bytesB64": B64.encode(&body[offset..end]), "eof": end == body.len() }))
    }
}

/// A file command's `net.*` call (plan 8L Decision 3): answered as the real broker answers a job
/// whose grants lost every origin (`fileGrants`), in its order (`egress.ts` `fetchAll`):
/// `net.fetch` with a `grant` is `SECRET_MISSING`, then a URL that is no HTTPS one is the
/// broker's refusal of it (`EGRESS_NOT_HTTPS`, `INVALID_REQUEST`), and any other is
/// `EGRESS_DENIED {origin}`; `net.read` is `INVALID_REQUEST {reason: unknownHandle}` (no body is
/// ever held). Each is the profile's finding `EGRESS_DENIED {method, reason: fileCommand}` (with
/// the origin, or the broker's code as `answered`), so it is never taken for a plugin's own bad
/// handle or URL.
pub(super) fn no_egress(m: HostMethod, method: &str, params: &Value) -> Answer {
    let message =
        format!("called {method} in a file command that has no egress (only a publish has)");
    let reply = if matches!(m, HostMethod::NetFetch) {
        fetch_refusal(params)
    } else {
        err(
            "INVALID_REQUEST",
            "net.read names no body this job holds",
            json!({ "reason": "unknownHandle" }),
        )
    };
    let finding = match reply.details.get("origin") {
        Some(origin) if reply.code == "EGRESS_DENIED" => {
            json!({ "method": method, "origin": origin, "reason": "fileCommand" })
        }
        _ => json!({ "method": method, "answered": reply.code, "reason": "fileCommand" }),
    };
    Answer {
        reply: Err(reply),
        violation: Some(Violation {
            check: "permission",
            message,
            finding: Some(("EGRESS_DENIED".into(), finding)),
        }),
    }
}

/// The broker's answer to a `net.fetch` of a job with no origin, in its order.
fn fetch_refusal(params: &Value) -> fin_jobs::JobError {
    if let Some(grant) = params.get("grant").filter(|g| !g.is_null()) {
        let name = clip(
            &grant
                .as_str()
                .map_or_else(|| grant.to_string(), String::from),
        );
        return err(
            "SECRET_MISSING",
            format!(
                "no secret named {name} is bound to this plugin (secret injection is not served before 8G)"
            ),
            json!({ "name": name }),
        );
    }
    let url = params
        .pointer("/request/url")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match parse_https(url) {
        Err(e) => e,
        Ok(t) => {
            let origin = clip(&t.origin);
            err(
                "EGRESS_DENIED",
                format!("{origin} is not an origin this plugin was approved to reach"),
                json!({ "origin": origin }),
            )
        }
    }
}
