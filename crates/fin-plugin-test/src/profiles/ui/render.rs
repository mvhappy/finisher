//! Runtime `ui.render` (`plugin.ui` v1) execution and judging for stateful surfaces
//! (plan 8K Tasks 8 & 13; first-class spec §5.4, §5.13, U7).

use std::path::Path;
use std::time::{Duration, Instant};

use fin_jobs::KindVersion;
use fin_plugin_api::Manifest;
use fin_plugin_api::manifest::ui::state::check_state;
use fin_plugin_api::protocol::{
    UI_KIND, UI_KIND_VERSION, UI_RENDER_TIMEOUT_S, UiRender, render_context,
};
use fin_plugin_api::schema_subset::{CompiledArgs, SchemaSubset};
use serde_json::{Map, Value, json};

use crate::fake_host::{Ended, FakeHost, Job, JobBody, JobRun};
use crate::fixtures::Snapshot;
use crate::plugin::{Plugin, resolve_program};
use crate::process::PluginProcess;
use crate::profiles::command::Runner;
use crate::profiles::judge::{answer_error, finding};
use crate::report::{CallRecord, Finding, RunSummary, UiReport, UiSurfaceReport};
use crate::{HarnessError, Options};

pub(super) struct StatefulSurface<'a> {
    pub report_index: usize,
    pub id: &'a str,
    pub schema: &'a SchemaSubset,
    pub depends_on: &'a [String],
}

pub(super) struct RenderInput<'a> {
    pub opts: &'a Options,
    pub dir: &'a Path,
    pub manifest: &'a Manifest,
    pub snapshot: &'a Snapshot,
    pub fixture_ctx: &'a Map<String, Value>,
    pub stateful: &'a [StatefulSurface<'a>],
}

/// Runs `ui.render` for every stateful surface of a code plugin in a warm process.
pub(super) fn run_renders(
    input: &RenderInput<'_>,
    ui_report: &mut UiReport,
    findings: &mut Vec<Finding>,
) -> Result<Vec<CallRecord>, HarnessError> {
    let program = resolve_program(
        input.dir,
        input.manifest,
        input.opts.exec.as_deref(),
        input.opts.node.as_deref(),
    )?;
    let plugin = Plugin {
        manifest: input.manifest.clone(),
        dir: input.dir.to_path_buf(),
        program,
    };
    let plugin_id = input.manifest.id.to_string();
    let mut runner = Runner::new(&plugin, input.snapshot)?;
    for s in input.stateful {
        let compiled = match CompiledArgs::new(s.schema) {
            Ok(c) => c,
            Err(e) => {
                runner.findings.push(finding(
                    "state",
                    "PLUGIN_MANIFEST_INVALID",
                    Some(s.id),
                    None,
                    format!("{}'s state schema does not compile: {}", s.id, e.message),
                    json!({ "reason": "stateSchema", "at": e.at }),
                ));
                continue;
            }
        };
        let ctx_map = render_context(
            s.depends_on,
            input.fixture_ctx,
            &input.snapshot.project.id,
            "main",
        );
        let entry = &mut ui_report.surfaces[s.report_index];
        if !render_surface(
            &mut runner,
            &plugin_id,
            s,
            &compiled,
            ctx_map,
            &input.snapshot.project.id,
            entry,
        ) {
            break;
        }
    }
    runner.shut_warm();
    // The runtime's findings name no path, as the other code profiles' (the manifest's are
    // checked before any process and carry JSON pointers, which look like paths).
    let mut ran = runner.scan_logs();
    crate::scrub_findings(&mut ran, &plugin);
    findings.extend(ran);
    Ok(std::mem::take(&mut runner.host.records))
}

/// A warm process whose `hello` announces `plugin.ui` v1 within `deadline`; a finding (and `None`)
/// otherwise.
fn start_ui(
    runner: &mut Runner<'_>,
    surface: &str,
    deadline: Instant,
    limit: Duration,
) -> Option<PluginProcess> {
    let p = runner.start_by(true, Some(surface), Some((deadline, limit)))?;
    if p.hello_kinds
        .contains(&KindVersion::new(UI_KIND, UI_KIND_VERSION))
    {
        return Some(p);
    }
    runner.findings.push(finding(
        "protocol",
        "PLUGIN_PROTOCOL",
        Some(surface),
        Some("hello"),
        format!(
            "hello does not name {UI_KIND} v{UI_KIND_VERSION}, and the manifest has stateful surfaces"
        ),
        json!({ "reason": "hello" }),
    ));
    runner.retire(p);
    None
}

/// Runs `ui.render` for one stateful surface in the warm process, checking its returned state
/// against `compiled` and 64 KiB (`UI_STATE_INVALID`). Returns `false` when no process could
/// start at all.
fn render_surface(
    runner: &mut Runner<'_>,
    plugin_id: &str,
    surface: &StatefulSurface<'_>,
    compiled: &CompiledArgs,
    context: Map<String, Value>,
    project: &str,
    report: &mut UiSurfaceReport,
) -> bool {
    report.context = Some(Value::Object(context.clone()));
    let timeout = Duration::from_secs(UI_RENDER_TIMEOUT_S.into());
    let mut submitted = None;
    let mut p = match runner.warm.take() {
        Some(p) => p,
        None => {
            let started = Instant::now();
            submitted = Some(started);
            match start_ui(runner, surface.id, started + timeout, timeout) {
                Some(p) => p,
                None => return false,
            }
        }
    };
    let job = Job {
        command: surface.id,
        body: JobBody::UiRender {
            render: UiRender {
                surface: surface.id.to_owned(),
                context,
                project: project.to_owned(),
                branch: "main".to_owned(),
                args: None,
            },
        },
        submitted,
        timeout,
        phase: "warm",
        cancel: false,
    };
    let run = runner.host.run(&mut p, &job);
    let (summary, valid_state, doc_json) =
        judge_render(plugin_id, surface.id, compiled, &run, &mut runner.findings);
    report.state = valid_state;
    report.document_json = doc_json;
    report.render = Some(summary);
    let ended = matches!(run.ended, Ended::Result(_) | Ended::Error(_));
    if ended {
        match FakeHost::settle(&mut p) {
            Ok(()) => runner.warm = Some(p),
            Err(m) => {
                runner.findings.push(finding(
                    "protocol",
                    "PLUGIN_PROTOCOL",
                    Some(surface.id),
                    Some("warm"),
                    m,
                    json!({ "reason": "ready" }),
                ));
                runner.retire(p);
            }
        }
    } else {
        runner.retire(p);
    }
    true
}

fn judge_render(
    plugin_id: &str,
    surface: &str,
    schema: &CompiledArgs,
    run: &JobRun,
    out: &mut Vec<Finding>,
) -> (RunSummary, Option<Value>, Option<String>) {
    let mut summary = RunSummary {
        outcome: "error",
        ms: run.ms,
        ops: None,
        code: None,
        after_cancel_ms: run.after_cancel_ms,
    };
    let mut find = |check, code: &str, message: String, details: Value| {
        out.push(finding(
            check,
            code,
            Some(surface),
            Some("warm"),
            message,
            details,
        ));
    };
    match &run.ended {
        Ended::Result(v) => {
            // Match `apps/finisherd/src/plugins/ui/documents.ts`: extract `state` leniently
            // (`null` when absent or when `v` is not an object, ignoring extra wrapper fields),
            // then validate with `check_state` (`UI_STATE_INVALID`) and serialise `documentJson`.
            let state = v.get("state").cloned().unwrap_or(Value::Null);
            match check_state(schema, &state) {
                Ok(()) => {
                    summary.outcome = "state";
                    let doc_json = serde_json::to_string(&state).unwrap_or_default();
                    (summary, Some(state), Some(doc_json))
                }
                Err(problems) => {
                    summary.outcome = "invalid";
                    summary.code = Some("UI_STATE_INVALID".into());
                    find(
                        "state",
                        "UI_STATE_INVALID",
                        format!(
                            "{plugin_id}'s surface {surface} answered a state its schema does not allow"
                        ),
                        json!({ "plugin": plugin_id, "surface": surface, "problems": problems }),
                    );
                    (summary, None, None)
                }
            }
        }
        Ended::Error(e) => {
            let e = answer_error(e);
            summary.code = Some(e.code.clone());
            let check = if e.code == "PLUGIN_PROTOCOL" {
                "protocol"
            } else {
                "answer"
            };
            find(
                check,
                &e.code,
                format!("{surface} render failed: {}", e.message),
                e.details,
            );
            (summary, None, None)
        }
        Ended::Timeout => {
            summary.outcome = "timeout";
            summary.code = Some("PLUGIN_TIMEOUT".into());
            find(
                "answer",
                "PLUGIN_TIMEOUT",
                format!(
                    "{plugin_id}'s surface {surface} did not render within {UI_RENDER_TIMEOUT_S} s"
                ),
                json!({
                    "name": format!("{plugin_id}:{surface}"),
                    "surface": surface,
                    "timeoutS": UI_RENDER_TIMEOUT_S,
                }),
            );
            (summary, None, None)
        }
        Ended::Crashed(code) => {
            summary.outcome = "crashed";
            summary.code = Some("PLUGIN_CRASHED".into());
            find(
                "answer",
                "PLUGIN_CRASHED",
                match code {
                    Some(c) => format!("the process exited {c} while rendering {surface}"),
                    None => format!("the process ended while rendering {surface}"),
                },
                json!({ "exitCode": code }),
            );
            (summary, None, None)
        }
        Ended::Protocol(m) => {
            summary.outcome = "protocol";
            summary.code = Some("PLUGIN_PROTOCOL".into());
            find(
                "protocol",
                "PLUGIN_PROTOCOL",
                format!("{surface} broke the envelope: {m}"),
                json!({ "error": m }),
            );
            (summary, None, None)
        }
    }
}
