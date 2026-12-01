//! `fin render [--template <name>] [--from <t>] [--to <t>] [--out <file>] [--overwrite] [--qa]
//! [--check] [--json] [--no-wait]` and `fin render --list-templates` (plan 6E Task 15,
//! Decisions 17, 21; owner answer 12): an export of a range of a timeline, made by a
//! `media.render` job on the server's media worker. `fin` links no media crate: it sends the
//! request, follows the job and prints the export report.
//!
//! - `--template` takes a bundled pack's bare name (`av1-web`) or a content pack's `@<pub>/<pack>:<name>`
//!   (checked here with `fin-plugin-api`'s `ContentRef`: a malformed reference is a usage error,
//!   exit 2, before anything is sent). Without it the server picks by the timeline's aspect
//!   among the templates this machine supports (9:16 → `social-9x16-1080p`, else
//!   `master-16x9-1080p`; when that one is unsupported, `av1-web`) and `fin render` says which
//!   it took and why (`picked`, and a line on stderr).
//! - Times are typed as anywhere else (`12.4s`, `00:12.4`, `f300`, `62/5`); the range defaults to
//!   the whole timeline (`--timeline`, the global flag, picks it: default the first).
//! - Scopes are the server's (`media.render`'s rule in `scopes.ts`): `project.read` and
//!   `jobs.submit`, plus `project.write` when `--out` or `--overwrite` is given; `fin` sends the
//!   flags and asks for nothing itself. An agent's destination is confined server-side.
//!   Following reads the job (`jobs.watch`, `jobs.get`: `jobs.read`, Decision 21); a principal
//!   without it gets the job id and a notice, as `--no-wait` does. `jobs.cancel` after Ctrl-C
//!   is the job owner's own.
//! - `--check` answers the preflight without submitting (`{preflight, lines}`); a refusal fails
//!   with the first refusal's code (its exit code) and every refused asset or item listed one
//!   per line in `details.lines`. `--no-wait` answers `{job, next}` at once (`fin wait`).
//! - Otherwise the job is submitted with `wait: false` and followed through `jobs.watch` on its
//!   own connection, outside fin's overall deadline (`render_follow.rs`): progress goes to
//!   stderr as one JSON line each (`{"render": {job, phase, done, total, unit, etaS}}`), and the
//!   answer is `{job, file, lines, picked?}` (the report as text; `--json`: the report alone).
//!   Ctrl-C cancels the job through `jobs.cancel` and exits 130; a second Ctrl-C exits at once.
//!   A principal without `jobs.read` cannot follow: it gets `{job, notice, next}`.
//! - `--list-templates` answers `media.templates`: every template with whether this machine can
//!   produce it (`{templates, lines}`).

use clap::Args;
use fin_core::CoreError;
use fin_plugin_api::content_ref::ContentRef;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::render_follow::{self, Followed};
use super::{Globals, target_branch};
use crate::addr;
use crate::backend::Backend;
use crate::output::{unavailable, usage};

/// Export a range of a timeline through a format template.
#[derive(Debug, Clone, Default, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenderArgs {
    /// A bundled pack's template by its bare name (`av1-web`) or any pack's `@<pub>/<pack>:<name>`; default: picked
    /// by the timeline's aspect among the templates this machine supports.
    #[arg(long, value_name = "name")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    /// The range's start (default 0).
    #[arg(long, value_name = "t", allow_hyphen_values = true)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// The range's end (default the timeline's end).
    #[arg(long, value_name = "t", allow_hyphen_values = true)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// The destination `.mp4`, absolute or relative to the project folder (default
    /// `workspace/shared/exports/<timeline>-<template>.mp4`).
    #[arg(long, value_name = "file")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<String>,
    /// Replace an existing file at the destination.
    #[arg(long)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub overwrite: bool,
    /// A QA render (into `workspace/shared/qa/`) instead of an export.
    #[arg(long)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub qa: bool,
    /// Answer the preflight only: nothing is submitted.
    #[arg(long, conflicts_with = "no_wait")]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub check: bool,
    /// Answer the export report alone instead of the summary lines.
    #[arg(long)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub json: bool,
    /// Answer `{job}` at once instead of following the export.
    #[arg(long = "no-wait")]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_wait: bool,
    /// List the format templates and whether this machine can produce each.
    #[arg(long = "list-templates", conflicts_with_all = ["template", "from", "to", "out", "check", "no_wait"])]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub list_templates: bool,
}

/// A `--template` that starts with `@` must be a whole pack reference.
fn check_template(name: &str) -> Result<(), CoreError> {
    if !name.starts_with('@') {
        return Ok(());
    }
    ContentRef::parse(name).map(|_| ()).map_err(|e| {
        usage(
            format!("--template {name:?}: {e}"),
            json!({ "field": "template", "template": name, "reason": e.reason() }),
            "name a pack's template as @<publisher>/<pack>:<name>, or a first-party one (fin render --list-templates)",
        )
    })
}

fn offline(operation: &str) -> CoreError {
    unavailable(json!({ "mode": "offline", "operation": operation }))
        .with_fix("fin render exports on the server: start finisherd and run it again")
}

fn num(v: &Value) -> String {
    v.as_f64()
        .map_or_else(|| "?".to_string(), |x| format!("{x:.1}"))
}

fn text(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_string)
}

/// The summary lines of an export report.
pub fn report_lines(r: &Value) -> Vec<String> {
    let file = &r["file"];
    let at = file["path"]
        .as_str()
        .or(file["name"].as_str())
        .unwrap_or("?");
    let size = &r["size"];
    let mut lines = vec![format!(
        "file {at} ({} bytes, {} frames, {} s at {} fps, {}x{})",
        r["bytes"],
        r["frames"],
        text(&r["duration"]),
        text(&r["rate"]),
        size["width"],
        size["height"]
    )];
    let t = &r["template"];
    let pack = t["pack"]["id"]
        .as_str()
        .map(|p| format!(" from {p}"))
        .unwrap_or_default();
    lines.push(format!(
        "template {} v{}{pack}; {}",
        text(&t["name"]),
        t["version"],
        text(&r["purpose"])
    ));
    let v = &r["video"];
    if v.is_object() {
        let level = v["level"]
            .as_str()
            .map(|l| format!(" level {l}"))
            .unwrap_or_default();
        let hw = if v["hw"] == true { ", hardware" } else { "" };
        lines.push(format!(
            "video {} {}{level} by {} ({}{hw}) at {} kb/s",
            text(&v["codec"]),
            text(&v["profile"]),
            text(&v["encoder"]),
            text(&v["class"]),
            v["bitrate"].as_u64().unwrap_or(0) / 1000
        ));
    }
    let a = &r["audio"];
    if a.is_object() {
        let l = &a["loudness"];
        let limited = if l["limited"] == true {
            ", limited"
        } else {
            ""
        };
        lines.push(format!(
            "audio {} by {} at {} kb/s, {} Hz, {} ch; loudness {} → {} LUFS (gain {} dB{limited})",
            text(&a["codec"]),
            text(&a["encoder"]),
            a["bitrate"].as_u64().unwrap_or(0) / 1000,
            a["rate"],
            a["channels"],
            num(&l["before"]["integrated"]),
            num(&l["after"]["integrated"]),
            num(&l["gainDb"])
        ));
    }
    let q = &r["verify"];
    if q.is_object() {
        let lu = q["loudnessLu"]
            .as_f64()
            .map(|x| format!("; loudness off by {x:.2} LU"))
            .unwrap_or_default();
        lines.push(format!(
            "verified {} frames, {} samples; first frame {} dB / SSIM {}, last {} dB / SSIM {}{lu}",
            q["frames"],
            q["samples"],
            num(&q["first"]["psnr"]),
            q["first"]["ssim"],
            num(&q["last"]["psnr"]),
            q["last"]["ssim"]
        ));
    }
    for f in r["fellBack"].as_array().into_iter().flatten() {
        lines.push(format!(
            "fell back from {} to {} ({})",
            text(&f["from"]),
            text(&f["to"]),
            text(&f["code"])
        ));
    }
    for w in r["warnings"].as_array().into_iter().flatten() {
        lines.push(format!(
            "warning {}: {}",
            text(&w["code"]),
            text(&w["message"])
        ));
    }
    lines
}

/// One line per asset or item a refusal (or warning) names: `<CODE> <what> [<reason>]`.
pub fn refusal_lines(errors: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    for e in errors.as_array().into_iter().flatten() {
        let code = text(&e["code"]);
        let d = &e["details"];
        let listed: Vec<&Value> = ["assets", "items", "missing"]
            .iter()
            .filter_map(|k| d[*k].as_array())
            .flatten()
            .collect();
        if listed.is_empty() {
            lines.push(format!("{code}: {}", text(&e["message"])));
            continue;
        }
        for x in listed {
            let what = ["asset", "item", "codec"]
                .iter()
                .find_map(|k| x[*k].as_str())
                .map_or_else(|| text(x), str::to_string);
            let why = ["reason", "code"]
                .iter()
                .find_map(|k| x[*k].as_str())
                .map(|r| format!(" ({r})"))
                .unwrap_or_default();
            lines.push(format!("{code} {what}{why}"));
        }
    }
    lines
}

/// `picked`'s line: which template a request that named none took, and why.
fn picked_line(picked: &Value) -> Option<String> {
    picked.is_object().then(|| {
        format!(
            "template {}: {}",
            text(&picked["template"]),
            text(&picked["why"])
        )
    })
}

/// The lines of a `media.templates` answer.
pub fn template_lines(answer: &Value) -> Vec<String> {
    answer["templates"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| {
            let pack = t["pack"]
                .as_object()
                .map(|p| format!(", from {} {}", text(&p["id"]), text(&p["version"])))
                .unwrap_or_default();
            // 6E Task 32: a template that forces a software encoder says so.
            let encoder = if t["encoder"] == "software" {
                ", software encoder"
            } else {
                ""
            };
            // P0 Task 8: the bare name that reaches it, beside its qualified id.
            let alias = t["alias"]
                .as_str()
                .map(|a| format!(", short name {a}"))
                .unwrap_or_default();
            let here = if t["supported"] == true {
                "supported here".to_string()
            } else {
                format!(
                    "not supported here: {}",
                    t["note"].as_str().unwrap_or("no encoder")
                )
            };
            format!(
                "{} v{} ({}): {}/{}{encoder}{pack}{alias}; {here}",
                text(&t["name"]),
                t["templateVersion"],
                text(&t["title"]),
                text(&t["videoCodec"]),
                text(&t["audioCodec"])
            )
        })
        .collect()
}

/// The request's range and timeline: resolved against the branch's snapshot when given.
fn range(
    backend: &dyn Backend,
    globals: &Globals,
    a: &RenderArgs,
    req: &mut Value,
) -> Result<(), CoreError> {
    if a.from.is_none() && a.to.is_none() && globals.timeline.is_none() {
        return Ok(());
    }
    let snap = backend.snapshot(req["branch"].as_str().unwrap_or("main"))?;
    let tl = addr::timeline(&snap.project, globals.timeline.as_deref())?;
    req["timeline"] = json!(tl.id);
    if let Some(from) = &a.from {
        req["from"] = json!(addr::time_at(tl.rate, "from", from.trim())?);
    }
    if let Some(to) = &a.to {
        req["to"] = json!(addr::time_at(tl.rate, "to", to.trim())?);
    }
    Ok(())
}

pub fn run(backend: &dyn Backend, globals: &Globals, a: &RenderArgs) -> Result<Value, CoreError> {
    if let Some(t) = &a.template {
        check_template(t)?;
    }
    if backend.dry_run_only() {
        return Err(offline(if a.list_templates {
            "media.templates"
        } else {
            "media.render"
        }));
    }
    let purpose = if a.qa { "qaRender" } else { "export" };
    if a.list_templates {
        let answer = backend.server_call("media.templates", json!({ "purpose": purpose }))?;
        let lines = template_lines(&answer);
        return Ok(
            json!({ "kind": "templates", "templates": answer["templates"], "lines": lines }),
        );
    }
    let mut req = json!({ "branch": target_branch(backend, globals)?, "purpose": purpose });
    range(backend, globals, a, &mut req)?;
    if let Some(t) = &a.template {
        req["template"] = json!(t);
    }
    if let Some(out) = &a.out {
        req["out"] = json!(out);
    }
    if a.overwrite {
        req["overwrite"] = json!(true);
    }
    // The global `--dry-run` is `--check`: the server's preflight, nothing fired (CLI-1).
    if a.check || globals.dry_run {
        req["dryRun"] = json!(true);
        let answer = backend.project_call("media.render", req)?;
        return checked(answer);
    }
    req["wait"] = json!(false);
    if !a.no_wait {
        // Before the submission: a Ctrl-C while it is in flight then cancels the job it made.
        crate::interrupt::install();
    }
    let mut answer = backend.project_call("media.render", req)?;
    let picked = answer["picked"].take();
    // The RPC names the job by its id, with its state (#571 item 4).
    let id = text(&answer["job"]);
    let job = json!({ "state": answer["state"].take() });
    let next = crate::follow::cmd(&format!("wait {id}"));
    // `job` is the job's id in every answer (#571 item 4); `fin job show` has its view.
    if a.no_wait {
        let mut out = json!({ "kind": "queued", "job": id, "next": next });
        if picked.is_object() {
            out["picked"] = picked;
        }
        return Ok(out);
    }
    match render_follow::follow(&id, &job, picked_line(&picked).as_deref())? {
        Followed::Report(result) if a.json => {
            let mut report = result["report"].clone();
            if let Some(m) = report.as_object_mut() {
                m.insert("kind".into(), json!("report"));
                // #571: `size` is a count of bytes and `template` a template's name elsewhere.
                for (from, to) in [("size", "dimensions"), ("template", "templateRef")] {
                    if let Some(v) = m.remove(from) {
                        m.insert(to.into(), v);
                    }
                }
            }
            // #771: the report's parts as the answer names them.
            super::media_wire::render_report(&mut report);
            Ok(report)
        }
        Followed::Report(mut result) => {
            let report = result["report"].take();
            let mut lines: Vec<String> = picked_line(&picked).into_iter().collect();
            lines.extend(report_lines(&report));
            let mut out =
                json!({ "kind": "done", "job": id, "file": report["file"], "lines": lines });
            if picked.is_object() {
                out["picked"] = picked;
            }
            Ok(out)
        }
        Followed::CannotRead(e) => Ok(json!({
            "kind": "unfollowed",
            "job": id,
            "notice": format!("this principal cannot follow the export (it needs jobs.read: {}); the job runs on", e.code),
            "next": next,
        })),
    }
}

/// A dry run's answer: the report and its lines, or the first refusal's error listing all.
fn checked(mut answer: Value) -> Result<Value, CoreError> {
    let picked = answer["picked"].take();
    let pf = answer["preflight"].take();
    let refusals = pf["refusals"].as_array().cloned().unwrap_or_default();
    let mut lines: Vec<String> = picked_line(&picked).into_iter().collect();
    if let Some(first) = refusals.first() {
        lines.extend(refusal_lines(&pf["refusals"]));
        lines.extend(refusal_lines(&pf["warnings"]));
        let more = refusals.len() - 1;
        let mut details =
            json!({ "refusals": pf["refusals"], "warnings": pf["warnings"], "lines": lines });
        if picked.is_object() {
            details["picked"] = picked;
        }
        let message = text(&first["message"]);
        let message = if more == 0 {
            message
        } else {
            format!("{message} (and {more} more)")
        };
        let fix = first["fix"]
            .as_str()
            .unwrap_or("fix each refusal listed in details.lines, then run fin render again");
        return Err(CoreError {
            code: text(&first["code"]),
            message,
            details,
            fix: Some(fix.to_string()),
            class: crate::output::wire_class(first),
        });
    }
    lines.extend(refusal_lines(&pf["warnings"]));
    let mut out = json!({ "kind": "checked", "preflight": pf, "lines": lines });
    if picked.is_object() {
        out["picked"] = picked;
    }
    Ok(out)
}

#[cfg(test)]
#[path = "render_tests.rs"]
mod tests;
