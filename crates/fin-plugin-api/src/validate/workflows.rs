//! Workflows validation (fc §3.9, §6.4; plan 8L Task 11, Decisions 9 and 13), checked only
//! where the host consumes `kind:workflows` (`content::check`). Every problem is
//! `PLUGIN_MANIFEST_INVALID {path, reason, …}` with a distinct reason string:
//! - `workflowName`, `duplicateWorkflow`;
//! - `paramsSchema {at, problem}`;
//! - `workflowEmpty`, `tooManySteps {count, max}`;
//! - `stepCommand`, `contentPackPluginStep {command}`, `foreignPluginStep {command, plugin}`,
//!   `fileCommandStep {command}`, `unknownPluginCommand {command}`, `unknownKernelStep {command}`;
//! - kernel step arguments, against the step's closed argument set (`KERNEL_STEP_ARGS`):
//!   `missingStepArg {command, arg}` (one its `fin` command sends with the ones stated),
//!   `reservedStepArg {command, arg}` (one the run supplies, `RESERVED_STEP_ARGS`),
//!   `unknownStepArg {command, arg}` (one it never sends), `stepArgCombination {command, args}`
//!   (ones it never sends together);
//! - expressions: `exprTemplate`, `exprOperator`, `exprShape`, `exprDepth`, `exprNodes`,
//!   `exprNestedComparison`, `exprRef`, `unknownParam {param}`, `stepRefOrder`,
//!   `undeclaredOutput {name}`, `comparisonType`;
//! - triggers: `triggerEvent {event}`, `triggerMatch`.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::Invalid;
use crate::content_ref::is_content_name;
use crate::manifest::{
    CommandContribution, MAX_COMMAND_OUTPUTS, MAX_WORKFLOW_STEPS, Manifest, PluginKind,
    WorkflowContribution, WorkflowStep,
};
use crate::protocol::HookEvent;
use crate::workflow::OutputIdKind;
use crate::workflow::expr::{self, WorkflowExprProblem, ExprSchema, ExprType};
use crate::workflow::steps::{
    KernelStepOutput, StepArgProblem, is_json_pointer, is_kernel_file_command, is_kernel_step,
    is_output_name, kernel_step_arg_problems, kernel_step_outputs,
};

const TRIGGER_EVENTS: &[HookEvent] = &[
    HookEvent::JobDone,
    HookEvent::BranchReady,
    HookEvent::PostRender,
];

/// Validates `commands[].outputs` (fc §3.9, plan 8L Task 12, Decision 10): at most
/// [`MAX_COMMAND_OUTPUTS`] outputs, valid unique names, and valid RFC 6901 JSON pointers into
/// `data` (`""` for a bare id root, or starting with `/`). The typed id kind
/// (`branch | item | asset | job`) is enforced by [`OutputIdKind`].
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
                        "{:?} is not an RFC 6901 JSON pointer (must be \"\" or start with '/' with valid ~0/~1 escapes)",
                        o.pointer
                    ),
                )
                .with("pointer", o.pointer.as_str()),
            );
        }
    }
}

/// Pre-indexed manifest command & file-command tables built once per manifest so step validation
/// avoids per-step linear scans and repeated output-map copies.
struct ManifestStepIndex<'a> {
    own_id: String,
    kind: PluginKind,
    file_commands: BTreeSet<&'a str>,
    commands: BTreeMap<&'a str, BTreeMap<&'a str, OutputIdKind>>,
}

impl<'a> ManifestStepIndex<'a> {
    fn build(m: &'a Manifest) -> Self {
        let file_commands = m
            .contributes
            .file_commands
            .iter()
            .flatten()
            .map(|fc| fc.name.as_str())
            .collect();
        let mut commands: BTreeMap<&'a str, BTreeMap<&'a str, OutputIdKind>> = BTreeMap::new();
        for c in &m.contributes.commands {
            let entry = commands.entry(c.name.as_str()).or_default();
            for o in c.outputs.iter().flatten() {
                entry.entry(o.name.as_str()).or_insert(o.id);
            }
        }
        Self {
            own_id: m.id.to_string(),
            kind: m.kind,
            file_commands,
            commands,
        }
    }
}

/// Borrowed view of one step's declared outputs (zero per-step map allocations).
#[derive(Clone, Copy)]
enum StepOutputs<'a> {
    None,
    Kernel(&'static [KernelStepOutput]),
    Plugin(&'a BTreeMap<&'a str, OutputIdKind>),
}

impl StepOutputs<'_> {
    fn get(&self, name: &str) -> Option<OutputIdKind> {
        match self {
            StepOutputs::None => None,
            StepOutputs::Kernel(slice) => slice.iter().find(|o| o.name == name).map(|o| o.kind),
            StepOutputs::Plugin(map) => map.get(name).copied(),
        }
    }
}

pub(super) fn check(m: &Manifest, out: &mut Vec<Invalid>) {
    let Some(wfs) = &m.contributes.workflows else {
        return;
    };
    if wfs.is_empty() {
        return;
    }
    let index = ManifestStepIndex::build(m);
    let mut names = BTreeSet::new();
    for (i, w) in wfs.iter().enumerate() {
        let base = format!("/contributes/workflows/{i}");
        check_workflow(&index, w, &base, &mut names, out);
    }
}

fn check_workflow<'m>(
    index: &ManifestStepIndex<'m>,
    w: &'m WorkflowContribution,
    base: &str,
    names: &mut BTreeSet<&'m str>,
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
        // Stop processing this workflow once it exceeds the step cap.
        return;
    }

    let param_types = extract_param_types(w.params.as_value());
    let mut step_outputs: Vec<StepOutputs<'_>> = Vec::with_capacity(w.steps.len());

    for (j, step) in w.steps.iter().enumerate() {
        let step_base = format!("{base}/steps/{j}");
        let declared = check_step_run(index, &step.run, &format!("{step_base}/run"), out);
        if is_kernel_step(&step.run) {
            check_kernel_step_args(step, &step_base, out);
        }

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

/// A kernel step's arguments are its RPC's payload fields, in a combination its `fin` command
/// sends (`workflow::steps::KERNEL_STEP_ARGS`): nothing else, and nothing the run supplies.
fn check_kernel_step_args(step: &WorkflowStep, step_base: &str, out: &mut Vec<Invalid>) {
    let command = step.run.as_str();
    let arg_ptr = |arg: &str| {
        format!(
            "{step_base}/args/{}",
            arg.replace('~', "~0").replace('/', "~1")
        )
    };
    for problem in kernel_step_arg_problems(command, step.args.keys().map(String::as_str)) {
        let inv = match &problem {
            StepArgProblem::Reserved(arg) => Invalid::manifest(
                &arg_ptr(arg),
                "reservedStepArg",
                format!("workflow step {command:?} cannot state {arg:?}: the run supplies it"),
            )
            .with("arg", arg.as_str()),
            StepArgProblem::Unknown(arg) => Invalid::manifest(
                &arg_ptr(arg),
                "unknownStepArg",
                format!("workflow step {command:?} cannot state {arg:?}: its fin command never sends it"),
            )
            .with("arg", arg.as_str()),
            StepArgProblem::Missing(arg) => Invalid::manifest(
                &format!("{step_base}/args"),
                "missingStepArg",
                format!("workflow step {command:?} must state {arg:?}: its fin command sends it with the arguments stated"),
            )
            .with("arg", *arg),
            StepArgProblem::Combination => Invalid::manifest(
                &format!("{step_base}/args"),
                "stepArgCombination",
                format!("workflow step {command:?} states arguments its fin command never sends together"),
            )
            .with(
                "args",
                step.args.keys().cloned().collect::<Vec<_>>(),
            ),
        };
        out.push(inv.with("command", command));
    }
}

fn check_step_run<'a>(
    index: &'a ManifestStepIndex<'_>,
    run: &str,
    path: &str,
    out: &mut Vec<Invalid>,
) -> StepOutputs<'a> {
    if let Some(rest) = run.strip_prefix("plugin:") {
        if index.kind == PluginKind::Content {
            out.push(
                Invalid::manifest(
                    path,
                    "contentPackPluginStep",
                    format!("content pack workflow cannot run plugin command {run:?}; only kernel steps are allowed"),
                )
                .with("command", run),
            );
            return StepOutputs::None;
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
            return StepOutputs::None;
        };
        if plugin_part != index.own_id {
            out.push(
                Invalid::manifest(
                    path,
                    "foreignPluginStep",
                    format!(
                        "workflow step {run:?} names another plugin ({plugin_part}); a workflow may only call kernel commands or its own plugin's commands ({})",
                        index.own_id
                    ),
                )
                .with("command", run)
                .with("plugin", plugin_part),
            );
            return StepOutputs::None;
        }
        if index.file_commands.contains(cmd_name) {
            out.push(
                Invalid::manifest(
                    path,
                    "fileCommandStep",
                    format!("file command {run:?} cannot be a workflow step"),
                )
                .with("command", run),
            );
            return StepOutputs::None;
        }
        let Some(outputs) = index.commands.get(cmd_name) else {
            out.push(
                Invalid::manifest(
                    path,
                    "unknownPluginCommand",
                    format!("workflow step {run:?} is not declared in this plugin's commands"),
                )
                .with("command", run),
            );
            return StepOutputs::None;
        };
        return StepOutputs::Plugin(outputs);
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
        return StepOutputs::None;
    }
    if !is_kernel_step(run) {
        out.push(
            Invalid::manifest(
                path,
                "unknownKernelStep",
                format!(
                    "{run:?} is not a server-side kernel workflow step (client-side commands with path arguments, local config effects, tx builders, and client-only commands are not steps)"
                ),
            )
            .with("command", run),
        );
        return StepOutputs::None;
    }

    StepOutputs::Kernel(kernel_step_outputs(run))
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
    steps: &'a [StepOutputs<'a>],
}

impl ExprSchema for StepExprSchema<'_> {
    fn param_type(&self, name: &str) -> Option<ExprType> {
        self.params.get(name).copied()
    }

    fn step_output_type(&self, step: usize, output: &str) -> Option<OutputIdKind> {
        self.steps.get(step)?.get(output)
    }
}

fn problem_reason(p: WorkflowExprProblem) -> &'static str {
    match p {
        WorkflowExprProblem::Template => "exprTemplate",
        WorkflowExprProblem::Operator => "exprOperator",
        WorkflowExprProblem::Shape => "exprShape",
        WorkflowExprProblem::Depth => "exprDepth",
        WorkflowExprProblem::Nodes => "exprNodes",
        WorkflowExprProblem::NestedComparison => "exprNestedComparison",
        WorkflowExprProblem::Ref => "exprRef",
        WorkflowExprProblem::UnknownParam => "unknownParam",
        WorkflowExprProblem::StepOrder => "stepRefOrder",
        WorkflowExprProblem::UnknownOutput => "undeclaredOutput",
        WorkflowExprProblem::TypeMismatch => "comparisonType",
    }
}
