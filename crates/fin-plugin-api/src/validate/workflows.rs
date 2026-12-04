//! Workflows validation (fc §3.9, §6.4; plan 8L Task 11, Decisions 9 and 13), checked only
//! where the host consumes `kind:workflows` (`content::check`). Every problem is
//! `PLUGIN_MANIFEST_INVALID {path, reason, …}` with a distinct reason string:
//! - `workflowName`, `duplicateWorkflow`;
//! - `paramsSchema {at, problem}`;
//! - `workflowEmpty`, `tooManySteps {count, max}`;
//! - `stepCommand`, `contentPackPluginStep {command}`, `foreignPluginStep {command, plugin}`,
//!   `fileCommandStep {command}`, `unknownPluginCommand {command}`;
//! - expressions: `exprTemplate`, `exprOperator`, `exprShape`, `exprNestedComparison`, `exprRef`,
//!   `unknownParam {param}`, `stepRefOrder`, `undeclaredOutput {name}`, `comparisonType`;
//! - triggers: `triggerEvent {event}`, `triggerMatch`.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::Invalid;
use crate::content_ref::is_content_name;
use crate::manifest::{
    CommandContribution, MAX_COMMAND_OUTPUTS, MAX_WORKFLOW_STEPS, Manifest, PluginKind,
    WorkflowContribution,
};
use crate::protocol::HookEvent;
use crate::workflow::OutputIdKind;
use crate::workflow::expr::{self, ExprProblem, ExprSchema, ExprType};
use crate::workflow::steps::{
    is_json_pointer, is_kernel_file_command, is_kernel_step, is_output_name, kernel_step_outputs,
};

const TRIGGER_EVENTS: &[HookEvent] = &[
    HookEvent::JobDone,
    HookEvent::BranchReady,
    HookEvent::PostRender,
];

/// Validates `commands[].outputs` (fc §3.9, plan 8L Task 12, Decision 10): at most
/// [`MAX_COMMAND_OUTPUTS`] outputs, valid unique names, and valid RFC 6901 JSON pointers into
/// `data`. The typed id kind (`branch | item | asset | job`) is enforced by [`OutputIdKind`].
pub(super) fn check_command_outputs(c: &CommandContribution, base: &str, out: &mut Vec<Invalid>) {
    let Some(outputs) = &c.outputs else { return };
    let list_path = format!("{base}/outputs");
    if outputs.len() > MAX_COMMAND_OUTPUTS {
        out.push(
            Invalid::manifest(
                &list_path,
                "tooManyCommandOutputs",
                format!(
                    "command {} declares {} outputs; at most {MAX_COMMAND_OUTPUTS}",
                    c.name,
                    outputs.len()
                ),
            )
            .with("count", outputs.len())
            .with("max", MAX_COMMAND_OUTPUTS),
        );
    }
    let mut seen = BTreeSet::new();
    for (j, o) in outputs.iter().enumerate() {
        let item = format!("{list_path}/{j}");
        if !is_output_name(&o.name) {
            out.push(Invalid::manifest(
                &format!("{item}/name"),
                "commandOutputName",
                format!(
                    "{:?} is not a command output name [a-z][a-zA-Z0-9_-]{{0,63}}",
                    o.name
                ),
            ));
        } else if !seen.insert(o.name.as_str()) {
            out.push(
                Invalid::manifest(
                    &format!("{item}/name"),
                    "duplicateCommandOutput",
                    format!("output {} of command {} is listed twice", o.name, c.name),
                )
                .with("name", o.name.as_str()),
            );
        }
        if !is_json_pointer(&o.pointer) {
            out.push(
                Invalid::manifest(
                    &format!("{item}/pointer"),
                    "commandOutputPointer",
                    format!(
                        "{:?} is not a non-empty RFC 6901 JSON pointer (must start with '/' with valid ~0/~1 escapes)",
                        o.pointer
                    ),
                )
                .with("pointer", o.pointer.as_str()),
            );
        }
    }
}

pub(super) fn check(m: &Manifest, out: &mut Vec<Invalid>) {
    let mut names = BTreeSet::new();
    for (i, w) in m.contributes.workflows.iter().flatten().enumerate() {
        let base = format!("/contributes/workflows/{i}");
        check_workflow(m, w, &base, &mut names, out);
    }
}

fn check_workflow<'a>(
    m: &Manifest,
    w: &'a WorkflowContribution,
    base: &str,
    names: &mut BTreeSet<&'a str>,
    out: &mut Vec<Invalid>,
) {
    if !is_content_name(&w.name) {
        out.push(Invalid::manifest(
            &format!("{base}/name"),
            "workflowName",
            format!(
                "{:?} is not a workflow name [a-z0-9][a-z0-9-]{{0,63}}",
                w.name
            ),
        ));
    } else if !names.insert(w.name.as_str()) {
        out.push(
            Invalid::manifest(
                &format!("{base}/name"),
                "duplicateWorkflow",
                format!("workflow {} is listed twice", w.name),
            )
            .with("name", w.name.as_str()),
        );
    }

    if let Err(e) = w.params.check() {
        out.push(
            Invalid::manifest(
                &format!("{base}/params"),
                "paramsSchema",
                format!(
                    "workflow {}: params schema at {:?}: {}",
                    w.name, e.at, e.message
                ),
            )
            .with("at", e.at)
            .with("problem", e.problem),
        );
    }

    if w.steps.is_empty() {
        out.push(Invalid::manifest(
            &format!("{base}/steps"),
            "workflowEmpty",
            format!("workflow {} has no steps; at least 1 is required", w.name),
        ));
    } else if w.steps.len() > MAX_WORKFLOW_STEPS {
        out.push(
            Invalid::manifest(
                &format!("{base}/steps"),
                "tooManySteps",
                format!(
                    "workflow {} has {} steps; at most {MAX_WORKFLOW_STEPS}",
                    w.name,
                    w.steps.len()
                ),
            )
            .with("count", w.steps.len())
            .with("max", MAX_WORKFLOW_STEPS),
        );
    }

    let param_types = extract_param_types(w.params.as_value());
    let mut step_outputs: Vec<BTreeMap<String, OutputIdKind>> = Vec::with_capacity(w.steps.len());

    for (j, step) in w.steps.iter().enumerate() {
        let step_base = format!("{base}/steps/{j}");
        let declared = check_step_run(m, &step.run, &format!("{step_base}/run"), out);

        let schema = StepExprSchema {
            params: &param_types,
            steps: &step_outputs,
        };
        for (arg_name, expr) in &step.args {
            let arg_ptr = format!(
                "{step_base}/args/{}",
                arg_name.replace('~', "~0").replace('/', "~1")
            );
            if let Err(err) = expr::check(expr, j, &schema) {
                let mut inv = Invalid::manifest(&arg_ptr, problem_reason(err.problem), err.message);
                if let Some(p) = err.param {
                    inv = inv.with("param", p);
                }
                if let Some(n) = err.name {
                    inv = inv.with("name", n);
                }
                out.push(inv);
            }
        }
        step_outputs.push(declared);
    }

    for (k, trigger) in w.triggers.iter().flatten().enumerate() {
        let t_base = format!("{base}/triggers/{k}");
        if !TRIGGER_EVENTS.contains(&trigger.event) {
            out.push(
                Invalid::manifest(
                    &format!("{t_base}/event"),
                    "triggerEvent",
                    format!(
                        "event {} cannot trigger a workflow (allowed: JobDone, BranchReady, PostRender)",
                        trigger.event.name()
                    ),
                )
                .with("event", trigger.event.name()),
            );
        }
        if let Some(map) = &trigger.r#match {
            for (key, val) in map {
                let ptr = format!(
                    "{t_base}/match/{}",
                    key.replace('~', "~0").replace('/', "~1")
                );
                let key_ok = !key.is_empty()
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
                let val_ok = matches!(val, Value::String(_) | Value::Bool(_) | Value::Number(_));
                if !key_ok || !val_ok {
                    out.push(Invalid::manifest(
                        &ptr,
                        "triggerMatch",
                        "trigger match entries must have plain keys and scalar (string, bool, number) values",
                    ));
                }
            }
        }
    }
}

fn check_step_run(
    m: &Manifest,
    run: &str,
    path: &str,
    out: &mut Vec<Invalid>,
) -> BTreeMap<String, OutputIdKind> {
    let mut outputs = BTreeMap::new();
    if let Some(rest) = run.strip_prefix("plugin:") {
        if m.kind == PluginKind::Content {
            out.push(
                Invalid::manifest(
                    path,
                    "contentPackPluginStep",
                    format!("content pack workflow cannot run plugin command {run:?}; only kernel steps are allowed"),
                )
                .with("command", run),
            );
            return outputs;
        }
        // Expected shape: `plugin:@<publisher>/<name>/<cmd>`
        let Some((plugin_part, cmd_name)) = rest.rsplit_once('/') else {
            out.push(
                Invalid::manifest(
                    path,
                    "stepCommand",
                    format!("{run:?} is not a valid plugin command name (plugin:<id>/<command>)"),
                )
                .with("command", run),
            );
            return outputs;
        };
        let own_id = m.id.to_string();
        if plugin_part != own_id {
            out.push(
                Invalid::manifest(
                    path,
                    "foreignPluginStep",
                    format!(
                        "workflow step {run:?} names another plugin ({plugin_part}); a workflow may only call kernel commands or its own plugin's commands ({own_id})"
                    ),
                )
                .with("command", run)
                .with("plugin", plugin_part),
            );
            return outputs;
        }
        if m.contributes
            .file_commands
            .iter()
            .flatten()
            .any(|fc| fc.name == cmd_name)
        {
            out.push(
                Invalid::manifest(
                    path,
                    "fileCommandStep",
                    format!("file command {run:?} cannot be a workflow step"),
                )
                .with("command", run),
            );
            return outputs;
        }
        let Some(cmd) = m.contributes.commands.iter().find(|c| c.name == cmd_name) else {
            out.push(
                Invalid::manifest(
                    path,
                    "unknownPluginCommand",
                    format!("workflow step {run:?} is not declared in this plugin's commands"),
                )
                .with("command", run),
            );
            return outputs;
        };
        for o in cmd.outputs.iter().flatten() {
            outputs.insert(o.name.clone(), o.id);
        }
        return outputs;
    }

    // Kernel command name: file commands and client-side / unknown commands are refused.
    if is_kernel_file_command(run) {
        out.push(
            Invalid::manifest(
                path,
                "fileCommandStep",
                format!("file command {run:?} cannot be a workflow step"),
            )
            .with("command", run),
        );
        return outputs;
    }
    if !is_kernel_step(run) {
        out.push(
            Invalid::manifest(
                path,
                "unknownKernelStep",
                format!(
                    "{run:?} is not a server-side kernel workflow step (client-side commands with path arguments and client-only commands are not steps)"
                ),
            )
            .with("command", run),
        );
        return outputs;
    }

    for &(k, kind) in kernel_step_outputs(run) {
        outputs.insert(k.to_owned(), kind);
    }
    outputs
}

fn extract_param_types(schema: &Value) -> BTreeMap<String, ExprType> {
    let mut out = BTreeMap::new();
    let Some(props) = schema.get("properties").and_then(Value::as_object) else {
        return out;
    };
    for (name, prop) in props {
        if let Some(ty) = prop
            .get("type")
            .and_then(Value::as_str)
            .and_then(ExprType::from_schema_type)
        {
            out.insert(name.clone(), ty);
        }
    }
    out
}

struct StepExprSchema<'a> {
    params: &'a BTreeMap<String, ExprType>,
    steps: &'a [BTreeMap<String, OutputIdKind>],
}

impl ExprSchema for StepExprSchema<'_> {
    fn param_type(&self, name: &str) -> Option<ExprType> {
        self.params.get(name).copied()
    }

    fn step_output_type(&self, step: usize, output: &str) -> Option<OutputIdKind> {
        self.steps.get(step)?.get(output).copied()
    }
}

fn problem_reason(p: ExprProblem) -> &'static str {
    match p {
        ExprProblem::Template => "exprTemplate",
        ExprProblem::Operator => "exprOperator",
        ExprProblem::Shape => "exprShape",
        ExprProblem::NestedComparison => "exprNestedComparison",
        ExprProblem::Ref => "exprRef",
        ExprProblem::UnknownParam => "unknownParam",
        ExprProblem::StepOrder => "stepRefOrder",
        ExprProblem::UnknownOutput => "undeclaredOutput",
        ExprProblem::TypeMismatch => "comparisonType",
    }
}
