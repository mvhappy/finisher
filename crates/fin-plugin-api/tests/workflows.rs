//! The `workflows` contribution and closed expression form (fc §3.9, §4.7, §6.4; plan 8L
//! Task 11, Decisions 9 and 13): declarative step lists over server-side commands with typed
//! parameters, closed JSON expressions (literals, `$ref`, flat comparisons), trigger base
//! (`event` default or `main`), and behaviour-changing status (never auto-updated).
//!
//! `kind:workflows` is NOT in `HOST_FEATURES` until Task 14, so tests that exercise validation
//! pass a feature set holding `kind:workflows`; against `host_features()` the kind stays
//! `PLUGIN_CONTRIBUTION_UNSUPPORTED`.

use crate::support;

use std::collections::{BTreeMap, BTreeSet};

use fin_plugin_api::features::{FeatureId, HOST_FEATURES};
use fin_plugin_api::manifest::{
    WorkflowContribution, WorkflowFailPolicy, WorkflowStep, WorkflowStepOn, WorkflowTrigger,
    WorkflowTriggerBase,
};
use fin_plugin_api::protocol::HookEvent;
use fin_plugin_api::workflow::expr::{EvalCtx, EvalError, WorkflowExpr, eval};
use fin_plugin_api::{
    ContributionKind, Invalid, Manifest, SourceClass, ValidateCtx, behaviour_changing_key,
    consumable, host_features,
};
use serde_json::{Value, json};
use support::{MemFiles, check_with, ctx, fixture, remove, set};

const KIND: &str = "kind:workflows";

fn with_feature() -> ValidateCtx<'static> {
    let mut features: BTreeSet<FeatureId> = host_features();
    features.insert(FeatureId::parse(KIND).unwrap());
    ValidateCtx {
        features,
        ..ctx(SourceClass::Registry)
    }
}

fn wf_files() -> MemFiles {
    let en = json!({
        "style.boldPop": "Bold pop",
        "cmd.tidy": "Tidy",
        "wf.autoCaption": "Auto caption",
        "wf.arg.branch": "Branch name",
        "wf.arg.limit": "Limit",
        "wf.arg.flag": "Dry run",
    });
    MemFiles::full().with("i18n/en.json", en.to_string().as_bytes())
}

fn code_plugin() -> Value {
    let v = set(fixture("code-node"), "/messages", json!("i18n"));
    let v = set(v, "/locales", json!(["en"]));
    let v = set(v, "/hostApi", json!("^1.6"));
    let v = set(v, "/requires", json!(["kind:commands", KIND]));
    let v = set(
        v,
        "/permissions",
        json!([{ "perm": "project:read" }, { "perm": "project:write" }]),
    );
    set(
        v,
        "/contributes",
        json!({
            "commands": [
                {
                    "name": "tidy",
                    "title": "cmd.tidy",
                    "args": { "type": "object", "additionalProperties": false }
                }
            ],
            "workflows": [
                {
                    "name": "auto-caption",
                    "title": "wf.autoCaption",
                    "params": {
                        "type": "object",
                        "properties": {
                            "branchName": { "type": "string", "description": "wf.arg.branch" },
                            "limit": { "type": "integer", "description": "wf.arg.limit" },
                            "flag": { "type": "boolean", "description": "wf.arg.flag" }
                        },
                        "additionalProperties": false
                    },
                    "steps": [
                        {
                            "run": "branch.new",
                            "args": { "name": { "$ref": "params.branchName" } }
                        },
                        {
                            "run": "plugin:@acme/glue/tidy",
                            "args": {
                                "branch": { "$ref": "steps.0.branch" },
                                "big": { "$gt": [{ "$ref": "params.limit" }, 10] }
                            },
                            "on": { "fail": "continue" }
                        }
                    ],
                    "triggers": [
                        {
                            "event": "JobDone",
                            "match": { "kind": "media.proxy" }
                        }
                    ]
                }
            ]
        }),
    )
}

fn content_pack() -> Value {
    let v = set(fixture("content-pack"), "/messages", json!("i18n"));
    let v = set(v, "/locales", json!(["en"]));
    let v = set(v, "/hostApi", json!("^1.6"));
    let v = set(
        v,
        "/requires",
        json!(["kind:fontCatalogs", "kind:captionStyles", KIND]),
    );
    set(
        v,
        "/contributes/workflows",
        json!([
            {
                "name": "branch-and-checkpoint",
                "title": "wf.autoCaption",
                "params": {
                    "type": "object",
                    "properties": {
                        "branchName": { "type": "string", "description": "wf.arg.branch" }
                    },
                    "additionalProperties": false
                },
                "steps": [
                    {
                        "run": "branch.new",
                        "args": { "name": { "$ref": "params.branchName" } }
                    },
                    {
                        "run": "checkpoint",
                        "args": { "branch": { "$ref": "steps.0.branch" } }
                    }
                ]
            }
        ]),
    )
}

fn run(v: &Value) -> Result<Manifest, Vec<Invalid>> {
    check_with(v, &wf_files(), &with_feature())
}

fn one(v: &Value) -> Invalid {
    let errs = run(v).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    errs.into_iter().next().unwrap()
}

fn reasons(v: &Value) -> Vec<String> {
    run(v)
        .unwrap_err()
        .iter()
        .map(|e| e.reason().map_or_else(|| e.code.clone(), str::to_string))
        .collect()
}

#[test]
fn workflow_parses_and_round_trips() {
    let v = code_plugin();
    let m = run(&v).unwrap();
    let wfs = m.contributes.workflows.as_ref().unwrap();
    assert_eq!(wfs.len(), 1);
    let wf: &WorkflowContribution = &wfs[0];
    assert_eq!(wf.name, "auto-caption");
    assert_eq!(wf.title, "wf.autoCaption");
    assert_eq!(wf.steps.len(), 2);
    assert_eq!(wf.steps[0].run, "branch.new");
    assert_eq!(wf.steps[0].on, None);
    assert_eq!(wf.steps[0].fail_policy(), WorkflowFailPolicy::Stop);
    assert_eq!(
        wf.steps[1].on,
        Some(WorkflowStepOn {
            fail: WorkflowFailPolicy::Continue
        })
    );
    assert_eq!(wf.steps[1].fail_policy(), WorkflowFailPolicy::Continue);
    let triggers: &[WorkflowTrigger] = wf.triggers.as_deref().unwrap();
    assert_eq!(triggers.len(), 1);
    assert_eq!(triggers[0].event, HookEvent::JobDone);
    assert_eq!(triggers[0].base, None);
    assert_eq!(triggers[0].effective_base(), WorkflowTriggerBase::Event);
    assert!(m.contributes.kinds().contains(&ContributionKind::Workflows));
    // Serialises back unchanged.
    assert_eq!(
        serde_json::to_value(&m).unwrap()["contributes"]["workflows"],
        v["contributes"]["workflows"]
    );
    // Present but empty still reports the kind (refused by presence when unconsumed).
    let empty: Manifest =
        serde_json::from_value(set(v.clone(), "/contributes/workflows", json!([]))).unwrap();
    assert_eq!(empty.contributes.workflows.as_deref(), Some(&[][..]));
    assert!(
        empty
            .contributes
            .kinds()
            .contains(&ContributionKind::Workflows)
    );
    assert_eq!(
        serde_json::to_value(&empty).unwrap()["contributes"]["workflows"],
        json!([])
    );
    // Unknown manifest fields on workflow, step, on, trigger are refused at parse.
    for (ptr, val) in [
        ("/contributes/workflows/0/extra", json!(1)),
        ("/contributes/workflows/0/steps/0/extra", json!(1)),
        ("/contributes/workflows/0/steps/1/on/retry", json!(true)),
        ("/contributes/workflows/0/triggers/0/extra", json!(1)),
    ] {
        let bad = set(v.clone(), ptr, val);
        assert!(serde_json::from_value::<Manifest>(bad).is_err(), "{ptr}");
    }
    // Duplicate workflow names are refused.
    let w = v["contributes"]["workflows"][0].clone();
    let dup = set(v.clone(), "/contributes/workflows", json!([w.clone(), w]));
    let e = one(&dup);
    assert_eq!(e.reason(), Some("duplicateWorkflow"));
    assert_eq!(e.path(), Some("/contributes/workflows/1/name"));
    // Invalid workflow name is refused.
    let bad_name = set(
        v.clone(),
        "/contributes/workflows/0/name",
        json!("Bad Name"),
    );
    assert_eq!(one(&bad_name).reason(), Some("workflowName"));
    // Against host_features() (Task 14 not landed), workflows stay non-consumable.
    assert!(!HOST_FEATURES.iter().any(|f| f.id().as_str() == KIND));
    assert!(!consumable(&host_features()).contains(&ContributionKind::Workflows));
    let errs = check_with(&v, &wf_files(), &ctx(SourceClass::Registry)).unwrap_err();
    assert!(
        errs.iter().any(
            |e| e.code == "PLUGIN_CONTRIBUTION_UNSUPPORTED" && e.details["kind"] == "workflows"
        ),
        "{errs:?}"
    );
}

#[test]
fn at_most_32_steps() {
    let step = json!({ "run": "checkpoint", "args": {} });
    // 0 steps refused.
    let zero = set(code_plugin(), "/contributes/workflows/0/steps", json!([]));
    let e = one(&zero);
    assert_eq!(e.reason(), Some("workflowEmpty"));
    assert_eq!(e.path(), Some("/contributes/workflows/0/steps"));
    // 32 steps accepted.
    let ok32 = set(
        code_plugin(),
        "/contributes/workflows/0/steps",
        Value::Array(vec![step.clone(); 32]),
    );
    assert!(run(&ok32).is_ok());
    // 33 steps refused.
    let bad33 = set(
        code_plugin(),
        "/contributes/workflows/0/steps",
        Value::Array(vec![step; 33]),
    );
    let e = one(&bad33);
    assert_eq!(e.reason(), Some("tooManySteps"));
    assert_eq!(e.path(), Some("/contributes/workflows/0/steps"));
    assert_eq!(e.details["count"], 33);
    assert_eq!(e.details["max"], 32);
}

#[test]
fn ref_to_later_step_refused() {
    // Reference to a later step (step 0 referencing steps.1.branch).
    let later = set(
        code_plugin(),
        "/contributes/workflows/0/steps",
        json!([
            { "run": "checkpoint", "args": { "branch": { "$ref": "steps.1.branch" } } },
            { "run": "branch.new", "args": { "name": "b" } }
        ]),
    );
    let e = one(&later);
    assert_eq!(e.reason(), Some("stepRefOrder"));
    assert_eq!(
        e.path(),
        Some("/contributes/workflows/0/steps/0/args/branch")
    );

    // Reference to itself (step 0 referencing steps.0.branch).
    let self_ref = set(
        code_plugin(),
        "/contributes/workflows/0/steps",
        json!([
            { "run": "branch.new", "args": { "name": { "$ref": "steps.0.branch" } } }
        ]),
    );
    let e = one(&self_ref);
    assert_eq!(e.reason(), Some("stepRefOrder"));
    assert_eq!(e.path(), Some("/contributes/workflows/0/steps/0/args/name"));
}

#[test]
fn ref_to_undeclared_output_refused() {
    // Kernel step `branch.new` declares `branch`, not `bogus`.
    let bad_out = set(
        code_plugin(),
        "/contributes/workflows/0/steps/1/args/branch",
        json!({ "$ref": "steps.0.bogus" }),
    );
    let e = one(&bad_out);
    assert_eq!(e.reason(), Some("undeclaredOutput"));
    assert_eq!(
        e.path(),
        Some("/contributes/workflows/0/steps/1/args/branch")
    );

    // Undeclared parameter is also refused.
    let bad_param = set(
        code_plugin(),
        "/contributes/workflows/0/steps/0/args/name",
        json!({ "$ref": "params.noSuchParam" }),
    );
    let e = one(&bad_param);
    assert_eq!(e.reason(), Some("unknownParam"));
    assert_eq!(e.path(), Some("/contributes/workflows/0/steps/0/args/name"));
    assert_eq!(e.details["param"], "noSuchParam");
}

#[test]
fn expression_outside_closed_form_refused() {
    let cases: &[(&str, Value, &str)] = &[
        (
            "string template bare",
            json!("${params.branchName}"),
            "exprTemplate",
        ),
        (
            "string template embedded",
            json!("prefix-${x}-suffix"),
            "exprTemplate",
        ),
        ("$fn operator", json!({ "$fn": "concat" }), "exprOperator"),
        (
            "unknown $op",
            json!({ "$concat": ["a", "b"] }),
            "exprOperator",
        ),
        ("plain object", json!({ "a": 1 }), "exprOperator"),
        (
            "comparison nested in comparison",
            json!({ "$eq": [{ "$lt": [1, 2] }, true] }),
            "exprNestedComparison",
        ),
        (
            "object with two $ keys",
            json!({ "$eq": [1, 1], "$ne": [1, 2] }),
            "exprShape",
        ),
        (
            "$ref alongside another $ key",
            json!({ "$ref": "params.branchName", "$eq": [1, 1] }),
            "exprShape",
        ),
        ("empty object", json!({}), "exprShape"),
        ("array value", json!([1, 2]), "exprShape"),
        ("comparison wrong arity", json!({ "$eq": [1] }), "exprShape"),
        ("malformed $ref", json!({ "$ref": "env.HOME" }), "exprRef"),
        (
            "malformed step $ref",
            json!({ "$ref": "steps.01.branch" }),
            "exprRef",
        ),
    ];
    for (label, expr, want_reason) in cases {
        let v = set(
            code_plugin(),
            "/contributes/workflows/0/steps/0/args/name",
            expr.clone(),
        );
        let e = one(&v);
        assert_eq!(
            e.reason(),
            Some(*want_reason),
            "{label}: expr={expr}, got={e:?}"
        );
        assert_eq!(
            e.path(),
            Some("/contributes/workflows/0/steps/0/args/name"),
            "{label}"
        );
    }
}

#[test]
fn comparison_types_checked() {
    // Valid comparisons.
    for expr in [
        json!({ "$eq": [{ "$ref": "params.branchName" }, "main"] }),
        json!({ "$ne": [{ "$ref": "params.limit" }, 0] }),
        json!({ "$lt": [{ "$ref": "params.limit" }, 100.5] }),
        json!({ "$le": [1, 2] }),
        json!({ "$gt": [{ "$ref": "params.limit" }, 0] }),
        json!({ "$ge": [5, 5] }),
        json!({ "$eq": [{ "$ref": "params.flag" }, true] }),
        json!({ "$eq": [{ "$ref": "steps.0.branch" }, "main"] }),
        json!({ "$eq": [{ "$ref": "steps.0.branch" }, { "$ref": "params.branchName" }] }),
    ] {
        let v = set(
            code_plugin(),
            "/contributes/workflows/0/steps/1/args/check",
            expr.clone(),
        );
        assert!(run(&v).is_ok(), "expected ok for {expr}, got {:?}", run(&v));
    }

    // Invalid comparison types.
    for (label, expr) in [
        (
            "number vs string $eq",
            json!({ "$eq": [{ "$ref": "params.limit" }, "10"] }),
        ),
        (
            "bool vs number $ne",
            json!({ "$ne": [{ "$ref": "params.flag" }, 1] }),
        ),
        (
            "string vs number $lt",
            json!({ "$lt": [{ "$ref": "params.branchName" }, 5] }),
        ),
        (
            "string ordering $lt",
            json!({ "$lt": [{ "$ref": "params.branchName" }, "z"] }),
        ),
        (
            "bool ordering $ge",
            json!({ "$ge": [{ "$ref": "params.flag" }, false] }),
        ),
        (
            "step id ordering $gt",
            json!({ "$gt": [{ "$ref": "steps.0.branch" }, "a"] }),
        ),
        (
            "step id vs number $eq",
            json!({ "$eq": [{ "$ref": "steps.0.branch" }, 42] }),
        ),
        ("null ordering $le", json!({ "$le": [null, 1] })),
    ] {
        let v = set(
            code_plugin(),
            "/contributes/workflows/0/steps/1/args/check",
            expr.clone(),
        );
        let e = one(&v);
        assert_eq!(e.reason(), Some("comparisonType"), "{label}: {e:?}");
        assert_eq!(
            e.path(),
            Some("/contributes/workflows/0/steps/1/args/check"),
            "{label}"
        );
    }
}

#[test]
fn step_naming_other_plugin_refused() {
    let v = set(
        code_plugin(),
        "/contributes/workflows/0/steps/1/run",
        json!("plugin:@other/pack/tidy"),
    );
    let e = one(&v);
    assert_eq!(e.reason(), Some("foreignPluginStep"));
    assert_eq!(e.path(), Some("/contributes/workflows/0/steps/1/run"));
    assert_eq!(e.details["plugin"], "@other/pack");

    // Own plugin command that is not declared is also refused.
    let unknown_own = set(
        code_plugin(),
        "/contributes/workflows/0/steps/1/run",
        json!("plugin:@acme/glue/missing"),
    );
    let e = one(&unknown_own);
    assert_eq!(e.reason(), Some("unknownPluginCommand"));
    assert_eq!(e.path(), Some("/contributes/workflows/0/steps/1/run"));
}

#[test]
fn content_pack_workflow_needs_kernel_steps_only() {
    // Pure kernel steps in a content pack pass.
    assert!(run(&content_pack()).is_ok());
    // Any plugin step in a content pack is refused.
    let v = set(
        content_pack(),
        "/contributes/workflows/0/steps/1/run",
        json!("plugin:@acme/tools/tidy"),
    );
    let e = one(&v);
    assert_eq!(e.reason(), Some("contentPackPluginStep"));
    assert_eq!(e.path(), Some("/contributes/workflows/0/steps/1/run"));
    // Even referencing the content pack's own id is refused.
    let self_plug = set(
        content_pack(),
        "/contributes/workflows/0/steps/1/run",
        json!("plugin:@acme/captions/foo"),
    );
    let e = one(&self_plug);
    assert_eq!(e.reason(), Some("contentPackPluginStep"));
}

#[test]
fn trigger_base_is_event_or_main() {
    // Absent defaults to `event`.
    let m = run(&code_plugin()).unwrap();
    let t = &m.contributes.workflows.as_ref().unwrap()[0]
        .triggers
        .as_ref()
        .unwrap()[0];
    assert_eq!(t.base, None);
    assert_eq!(t.effective_base(), WorkflowTriggerBase::Event);

    // Explicit `event` and `main` both accepted.
    for (raw, want) in [
        ("event", WorkflowTriggerBase::Event),
        ("main", WorkflowTriggerBase::Main),
    ] {
        let v = set(
            code_plugin(),
            "/contributes/workflows/0/triggers/0/base",
            json!(raw),
        );
        let m = run(&v).unwrap();
        let t = &m.contributes.workflows.as_ref().unwrap()[0]
            .triggers
            .as_ref()
            .unwrap()[0];
        assert_eq!(t.base, Some(want));
        assert_eq!(t.effective_base(), want);
    }

    // Any other value (or null) is refused.
    for bad in [json!("develop"), json!("HEAD"), json!(""), Value::Null] {
        let v = set(
            code_plugin(),
            "/contributes/workflows/0/triggers/0/base",
            bad.clone(),
        );
        assert_eq!(reasons(&v), ["schema"], "{bad}");
    }

    // Non-trigger hook events (e.g. PreCommand) are refused.
    let bad_ev = set(
        code_plugin(),
        "/contributes/workflows/0/triggers/0/event",
        json!("PreCommand"),
    );
    let e = one(&bad_ev);
    assert_eq!(e.reason(), Some("triggerEvent"));
    assert_eq!(e.path(), Some("/contributes/workflows/0/triggers/0/event"));

    // Valid trigger events: JobDone, BranchReady, PostRender.
    for ev in ["JobDone", "BranchReady", "PostRender"] {
        let v = set(
            code_plugin(),
            "/contributes/workflows/0/triggers/0/event",
            json!(ev),
        );
        assert!(run(&v).is_ok(), "{ev}");
    }
}

#[test]
fn workflows_are_behaviour_changing() {
    assert!(ContributionKind::Workflows.behaviour_changing());
    assert!(!ContributionKind::Workflows.agent_facing());
    assert!(behaviour_changing_key("workflows"));
    assert_eq!(ContributionKind::Workflows.key(), "workflows");
    assert_eq!(
        ContributionKind::from_key("workflows"),
        Some(ContributionKind::Workflows)
    );
    let m = run(&code_plugin()).unwrap();
    assert!(m.behaviour_changing());
    let plain: Manifest = serde_json::from_value(fixture("content-pack")).unwrap();
    assert!(!plain.behaviour_changing());
}

#[test]
fn evaluator_evaluates_and_never_panics() {
    let mut params = BTreeMap::new();
    params.insert("name".into(), json!("cut-1"));
    params.insert("limit".into(), json!(12));
    params.insert("flag".into(), json!(true));
    let mut step0 = BTreeMap::new();
    step0.insert("branch".into(), json!("workflow/auto/1"));
    let steps = vec![step0];
    let ctx = EvalCtx {
        params: &params,
        steps: &steps,
    };

    assert_eq!(
        eval(&WorkflowExpr::new(json!("literal")), &ctx),
        Ok(json!("literal"))
    );
    assert_eq!(eval(&WorkflowExpr::new(json!(42)), &ctx), Ok(json!(42)));
    assert_eq!(
        eval(&WorkflowExpr::new(json!({ "$ref": "params.name" })), &ctx),
        Ok(json!("cut-1"))
    );
    assert_eq!(
        eval(
            &WorkflowExpr::new(json!({ "$ref": "steps.0.branch" })),
            &ctx
        ),
        Ok(json!("workflow/auto/1"))
    );
    assert_eq!(
        eval(
            &WorkflowExpr::new(json!({ "$eq": [{ "$ref": "params.limit" }, 12.0] })),
            &ctx
        ),
        Ok(json!(true))
    );
    assert_eq!(
        eval(
            &WorkflowExpr::new(json!({ "$gt": [{ "$ref": "params.limit" }, 10] })),
            &ctx
        ),
        Ok(json!(true))
    );
    assert_eq!(
        eval(
            &WorkflowExpr::new(json!({ "$le": [{ "$ref": "params.limit" }, 10] })),
            &ctx
        ),
        Ok(json!(false))
    );
    assert_eq!(
        eval(
            &WorkflowExpr::new(json!({ "$ne": [{ "$ref": "params.flag" }, false] })),
            &ctx
        ),
        Ok(json!(true))
    );

    // Malformed, missing, type-mismatched and deeply nested inputs never panic.
    let mut deep = json!(1);
    for _ in 0..256 {
        deep = json!({ "$eq": [deep, 1] });
    }
    let malformed = [
        json!("${params.name}"),
        json!([]),
        json!({}),
        json!({ "$fn": "x" }),
        json!({ "$eq": [1, 1], "$ne": [1, 2] }),
        json!({ "$eq": [1] }),
        json!({ "$eq": 1 }),
        json!({ "$ref": 123 }),
        json!({ "$ref": "" }),
        json!({ "$ref": "params.missing" }),
        json!({ "$ref": "steps.999999999999999999999999999.branch" }),
        json!({ "$ref": "steps.1.branch" }),
        json!({ "$ref": "steps.0.missing" }),
        json!({ "$lt": ["a", "b"] }),
        json!({ "$eq": [1, "1"] }),
        json!({ "$gt": [true, false] }),
        deep,
    ];
    for bad in malformed {
        let r = eval(&WorkflowExpr::new(bad.clone()), &ctx);
        assert!(
            matches!(
                r,
                Err(EvalError::InvalidExpr | EvalError::MissingRef | EvalError::TypeMismatch)
            ),
            "expected Err for {bad}, got {r:?}"
        );
    }

    // Smoke test WorkflowStep helper constructor/defaults.
    let s = WorkflowStep {
        run: "checkpoint".into(),
        args: BTreeMap::new(),
        on: None,
    };
    assert_eq!(s.fail_policy(), WorkflowFailPolicy::Stop);
    // Remove triggers is optional and valid.
    let no_trig = remove(code_plugin(), "/contributes/workflows/0/triggers");
    assert!(run(&no_trig).is_ok());
}
