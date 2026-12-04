//! Workflow steps and typed-id outputs (fc §3.9; plan 8L Task 12, Decision 10):
//! - server-side registry commands are steps; client-side path-argument `fin` commands,
//!   client-only commands, and file commands are not;
//! - kernel step outputs come from a closed table of typed ids (`branch | item | asset | job`);
//! - plugin commands declare typed-id outputs via `commands[].outputs: [{name, id, pointer}]`
//!   behind `field:commands[].outputs` (derived, not yet in `HOST_FEATURES`).

use crate::support;

use std::collections::BTreeSet;

use fin_plugin_api::features::{COMMAND_OUTPUTS, DERIVED_FIELDS, FeatureId, HOST_FEATURES};
use fin_plugin_api::manifest::CommandOutput;
use fin_plugin_api::workflow::OutputIdKind;
use fin_plugin_api::workflow::steps::{
    KERNEL_STEP_OUTPUTS, SERVER_REGISTRY_COMMANDS, is_kernel_step, kernel_step_outputs,
};
use fin_plugin_api::{Invalid, Manifest, SourceClass, ValidateCtx, host_features};
use serde_json::{Value, json};
use support::{MemFiles, check_with, ctx, fixture, remove, set};

const KIND_WF: &str = "kind:workflows";
const OUTPUTS_FIELD: &str = "field:commands[].outputs";

fn with_wf_and_outputs() -> ValidateCtx<'static> {
    let mut features: BTreeSet<FeatureId> = host_features();
    features.insert(FeatureId::parse(KIND_WF).unwrap());
    features.insert(FeatureId::parse(OUTPUTS_FIELD).unwrap());
    ValidateCtx {
        features,
        ..ctx(SourceClass::Registry)
    }
}

fn step_files() -> MemFiles {
    let en = json!({
        "style.boldPop": "Bold pop",
        "cmd.make.item": "Make item",
        "cmd.make.branch": "Make branch",
        "file.importSrt": "Import SRT",
        "wf.pipe": "Pipeline",
    });
    MemFiles::full().with("i18n/en.json", en.to_string().as_bytes())
}

fn plugin_with_steps(steps: Value) -> Value {
    let v = set(fixture("code-node"), "/messages", json!("i18n"));
    let v = set(v, "/locales", json!(["en"]));
    let v = set(v, "/hostApi", json!("^1.6"));
    let v = set(
        v,
        "/requires",
        json!(["kind:commands", "kind:fileCommands", KIND_WF, OUTPUTS_FIELD]),
    );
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
                    "name": "make-item",
                    "title": "cmd.make.item",
                    "args": { "type": "object", "additionalProperties": false },
                    "writes": true,
                    "outputs": [
                        { "name": "clip", "id": "item", "pointer": "/clipId" }
                    ]
                },
                {
                    "name": "make-branch",
                    "title": "cmd.make.branch",
                    "args": { "type": "object", "additionalProperties": false },
                    "outputs": [
                        { "name": "branch", "id": "branch", "pointer": "/result/branch" }
                    ]
                }
            ],
            "fileCommands": [
                {
                    "name": "import-srt",
                    "title": "file.importSrt",
                    "direction": "import",
                    "accepts": ["application/x-subrip"],
                    "args": { "type": "object", "additionalProperties": false }
                }
            ],
            "workflows": [
                {
                    "name": "pipe",
                    "title": "wf.pipe",
                    "params": { "type": "object", "additionalProperties": false },
                    "steps": steps
                }
            ]
        }),
    )
}

fn run(v: &Value) -> Result<Manifest, Vec<Invalid>> {
    check_with(v, &step_files(), &with_wf_and_outputs())
}

fn one(v: &Value) -> Invalid {
    let errs = run(v).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    errs.into_iter().next().unwrap()
}

#[test]
fn client_side_command_not_a_step() {
    // Path-argument `fin` commands and client-only commands are not workflow steps.
    for cmd in [
        "asset.add",
        "asset.update",
        "caption.import",
        "render",
        "look",
        "apply",
        "project.create",
        "project.open",
        "project.recover",
        "registry.add",
        "view",
        "help",
        "whoami",
        "schema",
        "schema.param",
        "branch.default",
    ] {
        assert!(!is_kernel_step(cmd), "{cmd} must not be a kernel step");
        let v = plugin_with_steps(json!([{ "run": cmd, "args": {} }]));
        let e = one(&v);
        assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID", "{cmd}: {e:?}");
        assert_eq!(e.reason(), Some("unknownKernelStep"), "{cmd}: {e:?}");
        assert_eq!(
            e.path(),
            Some("/contributes/workflows/0/steps/0/run"),
            "{cmd}"
        );
    }

    // Server-side registry commands are accepted.
    for cmd in [
        "branch.new",
        "checkpoint",
        "clip.insert",
        "analysis.run",
        "media.proxy",
    ] {
        assert!(is_kernel_step(cmd), "{cmd} should be a kernel step");
        let v = plugin_with_steps(json!([{ "run": cmd, "args": {} }]));
        assert!(run(&v).is_ok(), "{cmd}: {:?}", run(&v));
    }
}

#[test]
fn file_command_not_a_step() {
    // Kernel file-command entry points are not workflow steps.
    for cmd in ["plugin.file", "plugin.files"] {
        assert!(!is_kernel_step(cmd), "{cmd} must not be a kernel step");
        let v = plugin_with_steps(json!([{ "run": cmd, "args": {} }]));
        let e = one(&v);
        assert_eq!(e.reason(), Some("fileCommandStep"), "{cmd}: {e:?}");
        assert_eq!(
            e.path(),
            Some("/contributes/workflows/0/steps/0/run"),
            "{cmd}"
        );
    }

    // A plugin's own `fileCommands` entry cannot be invoked as a workflow step either.
    let v = plugin_with_steps(json!([
        { "run": "plugin:@acme/glue/import-srt", "args": {} }
    ]));
    let e = one(&v);
    assert_eq!(e.reason(), Some("fileCommandStep"), "{e:?}");
    assert_eq!(e.path(), Some("/contributes/workflows/0/steps/0/run"));
}

#[test]
fn kernel_outputs_are_typed_ids() {
    assert!(!KERNEL_STEP_OUTPUTS.is_empty());
    let mut seen_steps = BTreeSet::new();
    for (cmd, outputs) in KERNEL_STEP_OUTPUTS {
        assert!(
            seen_steps.insert(*cmd),
            "duplicate step {cmd} in KERNEL_STEP_OUTPUTS"
        );
        assert!(
            is_kernel_step(cmd),
            "{cmd} in KERNEL_STEP_OUTPUTS is not a kernel step"
        );
        assert!(!outputs.is_empty(), "{cmd} has empty output list");
        let mut names = BTreeSet::new();
        for (out_name, id_kind) in *outputs {
            assert!(
                names.insert(*out_name),
                "{cmd}: duplicate output {out_name}"
            );
            assert!(
                matches!(
                    id_kind,
                    OutputIdKind::Branch
                        | OutputIdKind::Item
                        | OutputIdKind::Asset
                        | OutputIdKind::Job
                ),
                "{cmd}.{out_name}: unexpected kind {id_kind:?}"
            );
        }
    }
    // Spot-check all four typed id kinds are represented.
    assert_eq!(
        kernel_step_outputs("branch.new"),
        &[("branch", OutputIdKind::Branch)]
    );
    assert_eq!(
        kernel_step_outputs("clip.insert"),
        &[("item", OutputIdKind::Item)]
    );
    assert_eq!(
        kernel_step_outputs("asset.relink"),
        &[("asset", OutputIdKind::Asset)]
    );
    assert!(
        kernel_step_outputs("analysis.run")
            .iter()
            .any(|&(n, k)| n == "job" && k == OutputIdKind::Job)
    );
    // A server-side command with no typed-id output returns empty.
    assert!(kernel_step_outputs("checkpoint").is_empty());
}

#[test]
fn plugin_output_pointer_must_name_id_kind() {
    // Valid plugin outputs flow into later workflow steps and are type-checked by id kind.
    let v = plugin_with_steps(json!([
        { "run": "plugin:@acme/glue/make-item", "args": {} },
        { "run": "plugin:@acme/glue/make-branch", "args": {} },
        {
            "run": "checkpoint",
            "args": {
                "item": { "$ref": "steps.0.clip" },
                "branch": { "$ref": "steps.1.branch" },
                "sameItem": { "$eq": [{ "$ref": "steps.0.clip" }, { "$ref": "steps.0.clip" }] }
            }
        }
    ]));
    let m = run(&v).unwrap();
    assert_eq!(
        m.contributes.commands[0].outputs.as_deref(),
        Some(
            &[CommandOutput {
                name: "clip".into(),
                id: OutputIdKind::Item,
                pointer: "/clipId".into(),
            }][..]
        )
    );

    // Comparing two different id kinds (`item` vs `branch`) is refused.
    let mismatch = plugin_with_steps(json!([
        { "run": "plugin:@acme/glue/make-item", "args": {} },
        { "run": "plugin:@acme/glue/make-branch", "args": {} },
        {
            "run": "checkpoint",
            "args": {
                "bad": { "$eq": [{ "$ref": "steps.0.clip" }, { "$ref": "steps.1.branch" }] }
            }
        }
    ]));
    assert_eq!(one(&mismatch).reason(), Some("comparisonType"));

    // An output with a non-id kind (e.g. "string", "text") or missing `id` is refused at parse.
    for bad_out in [
        json!({ "name": "msg", "id": "string", "pointer": "/msg" }),
        json!({ "name": "msg", "id": "text", "pointer": "/msg" }),
        json!({ "name": "msg", "pointer": "/msg" }),
        json!({ "name": "msg", "id": "item", "pointer": "/msg", "extra": 1 }),
    ] {
        let v = set(
            plugin_with_steps(json!([{ "run": "checkpoint", "args": {} }])),
            "/contributes/commands/0/outputs",
            json!([bad_out]),
        );
        let errs = run(&v).unwrap_err();
        assert_eq!(errs[0].reason(), Some("schema"), "{bad_out}: {errs:?}");
    }

    // Malformed RFC 6901 JSON pointers (no leading `/`, bad `~` escape) are refused.
    for bad_ptr in ["clipId", "/bad~2escape", "/trailing~", ""] {
        let v = set(
            plugin_with_steps(json!([{ "run": "checkpoint", "args": {} }])),
            "/contributes/commands/0/outputs/0/pointer",
            json!(bad_ptr),
        );
        let e = one(&v);
        assert_eq!(e.reason(), Some("commandOutputPointer"), "{bad_ptr}: {e:?}");
        assert_eq!(
            e.path(),
            Some("/contributes/commands/0/outputs/0/pointer"),
            "{bad_ptr}"
        );
    }

    // Duplicate or invalid output names are refused.
    let dup = set(
        plugin_with_steps(json!([{ "run": "checkpoint", "args": {} }])),
        "/contributes/commands/0/outputs",
        json!([
            { "name": "clip", "id": "item", "pointer": "/a" },
            { "name": "clip", "id": "item", "pointer": "/b" }
        ]),
    );
    let e = one(&dup);
    assert_eq!(e.reason(), Some("duplicateCommandOutput"));
    assert_eq!(e.path(), Some("/contributes/commands/0/outputs/1/name"));

    let bad_name = set(
        plugin_with_steps(json!([{ "run": "checkpoint", "args": {} }])),
        "/contributes/commands/0/outputs/0/name",
        json!("Bad Name"),
    );
    let e = one(&bad_name);
    assert_eq!(e.reason(), Some("commandOutputName"));
    assert_eq!(e.path(), Some("/contributes/commands/0/outputs/0/name"));
}

#[test]
fn outputs_field_needs_requires() {
    assert!(DERIVED_FIELDS.contains(&COMMAND_OUTPUTS));
    assert_eq!(COMMAND_OUTPUTS.id().as_str(), OUTPUTS_FIELD);
    assert!(
        !HOST_FEATURES.contains(&COMMAND_OUTPUTS),
        "field:commands[].outputs must not be in HOST_FEATURES until served"
    );

    // Build a manifest with `commands[].outputs` only (no workflows).
    let base = || {
        let v = set(fixture("code-node"), "/messages", json!("i18n"));
        let v = set(v, "/locales", json!(["en"]));
        let v = set(v, "/hostApi", json!("^1.6"));
        set(
            v,
            "/contributes",
            json!({
                "commands": [
                    {
                        "name": "make-item",
                        "title": "cmd.make.item",
                        "args": { "type": "object", "additionalProperties": false },
                        "outputs": [
                            { "name": "clip", "id": "item", "pointer": "/clipId" }
                        ]
                    }
                ]
            }),
        )
    };

    // Missing `field:commands[].outputs` in `requires` -> featureUndeclared.
    let no_req = set(base(), "/requires", json!(["kind:commands"]));
    let e = one(&no_req);
    assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID");
    assert_eq!(e.reason(), Some("featureUndeclared"));
    assert_eq!(e.path(), Some("/requires"));
    assert_eq!(e.details["features"], json!([OUTPUTS_FIELD]));

    // With `requires: ["kind:commands", "field:commands[].outputs"]` against current host_features()
    // -> refused PLUGIN_HOST_API {missing: ["field:commands[].outputs"]}.
    let with_req = set(base(), "/requires", json!(["kind:commands", OUTPUTS_FIELD]));
    let errs = check_with(&with_req, &step_files(), &ctx(SourceClass::Registry)).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].code, "PLUGIN_HOST_API");
    assert_eq!(errs[0].details["missing"], json!([OUTPUTS_FIELD]));

    // Against a host announcing `field:commands[].outputs` -> accepted.
    assert!(run(&with_req).is_ok());

    // Without `outputs`, only `kind:commands` is needed.
    let plain = remove(no_req, "/contributes/commands/0/outputs");
    assert!(check_with(&plain, &step_files(), &ctx(SourceClass::Registry)).is_ok());
}

#[test]
fn step_table_matches_registry() {
    let raw = include_str!("../../../packages/contracts/registry.json");
    let reg: Value = serde_json::from_str(raw).expect("registry.json parses");
    let commands = reg["commands"].as_array().expect("commands array");

    let mut expected: Vec<&str> = Vec::new();
    for c in commands {
        let id = c["id"].as_str().expect("command id");
        let dynamic = c.get("dynamic").and_then(Value::as_bool).unwrap_or(false);
        let rpcs = c.get("rpcs").and_then(Value::as_array);
        let has_rpc = rpcs.is_some_and(|a| !a.is_empty());
        let has_path_arg = c
            .get("argKinds")
            .and_then(Value::as_object)
            .is_some_and(|m| m.values().any(|v| v.as_str() == Some("path")));
        let is_file_cmd = rpcs.is_some_and(|a| {
            a.iter().any(|r| {
                r.get("method")
                    .and_then(Value::as_str)
                    .is_some_and(|m| m.starts_with("plugin.file."))
            })
        });
        if !dynamic && has_rpc && !has_path_arg && !is_file_cmd {
            expected.push(id);
        }
    }
    expected.sort_unstable();
    expected.dedup();

    assert_eq!(
        SERVER_REGISTRY_COMMANDS,
        expected.as_slice(),
        "SERVER_REGISTRY_COMMANDS drifted from packages/contracts/registry.json; run `pnpm regen`"
    );

    // Every step in KERNEL_STEP_OUTPUTS is in SERVER_REGISTRY_COMMANDS.
    for (cmd, _) in KERNEL_STEP_OUTPUTS {
        assert!(
            expected.binary_search(cmd).is_ok(),
            "KERNEL_STEP_OUTPUTS entry {cmd:?} is not a server-side row of registry.json"
        );
    }
}
