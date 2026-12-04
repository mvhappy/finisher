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
    KERNEL_STEP_OUTPUTS, KERNEL_STEP_RPCS, KERNEL_STEPS, KernelStepOutput, is_json_pointer,
    is_kernel_step, kernel_step_outputs, kernel_step_rpc,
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
    // Path-argument `fin` commands, client-only commands, client-local-effect commands, and
    // client-side `tx.commit` builders are not workflow steps.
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
        "try",
        "try.keep",
        "try.drop",
        "status",
        "context",
        "asset.refresh",
        "plugin.install",
        "batch",
        "clip.insert",
        "item.split",
        "caption.split",
        "caption.merge",
        "plugin.update",
        "diagnostics.export",
        "agent.spawn",
        "analysis.run",
        "asset.reprobe",
        "eval.audio",
        "eval.frame",
        "fonts.fetch",
        "fonts.ls",
        "library.files",
        "library.scan",
        "library.set",
        "library.show",
        "listen",
        "log",
        "media.pcm",
        "media.proxy",
        "media.thumbs",
        "media.wave",
        "note",
        "plugin.commands",
        "project.acknowledge",
        "project.rebuild",
        "project.takeover",
        "review.decide",
        "review.merge",
        "workspace.gc",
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

    // Allow-listed single-RPC server-side registry commands are accepted.
    for cmd in [
        "branch.new",
        "project.status",
        "checkpoint",
        "asset.hash",
        "asset.relink",
        "media.probe",
        "media.status",
        "job.show",
        "job.cancel",
    ] {
        assert!(is_kernel_step(cmd), "{cmd} should be a kernel step");
        assert!(kernel_step_rpc(cmd).is_some(), "{cmd} must map to an RPC");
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
        for o in *outputs {
            assert!(names.insert(o.name), "{cmd}: duplicate output {}", o.name);
            assert!(
                is_json_pointer(o.pointer),
                "{cmd}.{}: invalid RFC 6901 pointer {:?}",
                o.name,
                o.pointer
            );
            assert!(
                matches!(
                    o.kind,
                    OutputIdKind::Branch
                        | OutputIdKind::Item
                        | OutputIdKind::Asset
                        | OutputIdKind::Job
                ),
                "{cmd}.{}: unexpected kind {:?}",
                o.name,
                o.kind
            );
        }
    }
    // Spot-check kernel step outputs and their RFC 6901 pointers into server RPC results.
    assert_eq!(
        kernel_step_outputs("branch.new"),
        &[KernelStepOutput {
            name: "branch",
            kind: OutputIdKind::Branch,
            pointer: "/branchInfo/id",
        }]
    );
    assert_eq!(
        kernel_step_outputs("asset.relink"),
        &[KernelStepOutput {
            name: "asset",
            kind: OutputIdKind::Asset,
            pointer: "/asset",
        }]
    );
    assert_eq!(
        kernel_step_outputs("asset.hash"),
        &[
            KernelStepOutput {
                name: "asset",
                kind: OutputIdKind::Asset,
                pointer: "/asset",
            },
            KernelStepOutput {
                name: "job",
                kind: OutputIdKind::Job,
                pointer: "/job",
            },
        ]
    );
    assert_eq!(
        kernel_step_outputs("job.show"),
        &[KernelStepOutput {
            name: "job",
            kind: OutputIdKind::Job,
            pointer: "/id",
        }]
    );
    // Client-local commands and server commands with no typed-id outputs return empty.
    assert!(kernel_step_outputs("try").is_empty());
    assert!(kernel_step_outputs("status").is_empty());
    assert!(kernel_step_outputs("project.status").is_empty());
    assert!(kernel_step_outputs("clip.insert").is_empty());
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

    // RFC 6901 root pointer `""` is valid (for a command whose `data` is a bare id).
    let root_ptr = set(
        plugin_with_steps(json!([
            { "run": "plugin:@acme/glue/make-item", "args": {} },
            { "run": "checkpoint", "args": { "item": { "$ref": "steps.0.clip" } } }
        ])),
        "/contributes/commands/0/outputs/0/pointer",
        json!(""),
    );
    assert!(
        run(&root_ptr).is_ok(),
        "RFC 6901 root pointer \"\" must be accepted: {:?}",
        run(&root_ptr)
    );

    // Malformed RFC 6901 JSON pointers (no leading `/`, bad `~` escape) are refused.
    for bad_ptr in ["clipId", "/bad~2escape", "/trailing~"] {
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
    use std::collections::BTreeMap;

    let raw = include_str!("../../../packages/contracts/registry.json");
    let reg: Value = serde_json::from_str(raw).expect("registry.json parses");
    let commands = reg["commands"].as_array().expect("commands array");

    // Verify KERNEL_STEPS is non-empty, strictly sorted, and deduplicated.
    assert!(!KERNEL_STEPS.is_empty(), "KERNEL_STEPS must not be empty");
    let mut sorted_steps = KERNEL_STEPS.to_vec();
    sorted_steps.sort_unstable();
    sorted_steps.dedup();
    assert_eq!(
        KERNEL_STEPS,
        sorted_steps.as_slice(),
        "KERNEL_STEPS must be sorted and unique"
    );

    let mut by_id: BTreeMap<&str, &Value> = BTreeMap::new();
    for c in commands {
        let id = c["id"].as_str().expect("command id");
        by_id.insert(id, c);
    }

    // Verify every allow-listed command exists in registry.json, is server-side with a single
    // non-tx.commit RPC, is not dynamic/composable/file-command, and takes no path arguments.
    let mut expected_rpcs: Vec<(&str, &str)> = Vec::new();
    for cmd in KERNEL_STEPS {
        let row = by_id
            .get(cmd)
            .unwrap_or_else(|| panic!("KERNEL_STEPS entry {cmd:?} is not in registry.json"));
        let dynamic = row.get("dynamic").and_then(Value::as_bool).unwrap_or(false);
        assert!(!dynamic, "KERNEL_STEPS entry {cmd:?} is dynamic");
        let composable = row
            .get("composable")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        assert!(!composable, "KERNEL_STEPS entry {cmd:?} is composable");
        let has_path_arg = row
            .get("argKinds")
            .and_then(Value::as_object)
            .is_some_and(|m| m.values().any(|v| v.as_str() == Some("path")));
        assert!(!has_path_arg, "KERNEL_STEPS entry {cmd:?} has a path arg");
        let rpcs: Vec<&str> = row
            .get("rpcs")
            .and_then(Value::as_array)
            .expect("rpcs array")
            .iter()
            .filter_map(|r| r.get("method").and_then(Value::as_str))
            .collect();
        assert_eq!(
            rpcs.len(),
            1,
            "KERNEL_STEPS entry {cmd:?} must map to a single RPC, got {rpcs:?}"
        );
        let method = rpcs[0];
        assert_ne!(
            method, "tx.commit",
            "KERNEL_STEPS entry {cmd:?} must not be a tx.commit builder"
        );
        assert!(
            !method.starts_with("plugin.file."),
            "KERNEL_STEPS entry {cmd:?} must not be a file command"
        );
        expected_rpcs.push((*cmd, method));
    }

    assert_eq!(
        KERNEL_STEP_RPCS,
        expected_rpcs.as_slice(),
        "KERNEL_STEP_RPCS drifted from KERNEL_STEPS / registry.json; run `pnpm regen`"
    );

    // Load RPC definitions and contract schemas from packages/contracts/src to independently
    // verify that every declared output pointer exists and resolves to a string id field in
    // EVERY variant of the RPC's actual result schema.
    let rpc_sources = [
        include_str!("../../../packages/contracts/src/rpc/agent.ts"),
        include_str!("../../../packages/contracts/src/rpc/analysis.ts"),
        include_str!("../../../packages/contracts/src/rpc/history.ts"),
        include_str!("../../../packages/contracts/src/rpc/jobs.ts"),
        include_str!("../../../packages/contracts/src/rpc/library.ts"),
        include_str!("../../../packages/contracts/src/rpc/media.ts"),
        include_str!("../../../packages/contracts/src/rpc/project.ts"),
    ];
    let schema_sources = [
        include_str!("../../../packages/contracts/src/generated/schemas.ts"),
        include_str!("../../../packages/contracts/src/agent.ts"),
        include_str!("../../../packages/contracts/src/analysis.ts"),
        include_str!("../../../packages/contracts/src/history.ts"),
        include_str!("../../../packages/contracts/src/jobs.ts"),
        include_str!("../../../packages/contracts/src/library.ts"),
        include_str!("../../../packages/contracts/src/media.ts"),
        include_str!("../../../packages/contracts/src/media-results.ts"),
        include_str!("../../../packages/contracts/src/rpc/project.schemas.ts"),
    ];
    let rpc_success = parse_rpc_success_schemas(&rpc_sources);
    let defs = parse_ts_const_defs(&schema_sources);

    // Sanity check that the verifier rejects missing or non-string fields (e.g. project.status).
    assert!(
        !rpc_pointer_is_string("project.status", "/branch", &rpc_success, &defs),
        "project.status has no /branch field"
    );
    assert!(
        !rpc_pointer_is_string("project.status", "/branches", &rpc_success, &defs),
        "project.status /branches is an array, not a string id"
    );
    assert!(
        !rpc_pointer_is_string("branch.create", "/branch", &rpc_success, &defs),
        "branch.create returns /branchInfo/id, not /branch"
    );
    assert!(
        rpc_pointer_is_string("branch.create", "/branchInfo/id", &rpc_success, &defs),
        "branch.create /branchInfo/id must resolve to a string"
    );

    // Union schemas must resolve to string (or string|null) in EVERY variant.
    let mut union_rpcs = std::collections::BTreeMap::new();
    union_rpcs.insert(
        "test.mixedLeaf".to_string(),
        "Schema.Struct({ id: Schema.Union([Schema.String, Schema.Number]) })".to_string(),
    );
    union_rpcs.insert(
        "test.nullableLeaf".to_string(),
        "Schema.Struct({ id: Schema.Union([Schema.String, Schema.Null]) })".to_string(),
    );
    union_rpcs.insert(
        "test.mixedObj".to_string(),
        "Schema.Union([Schema.Struct({ id: Schema.String }), Schema.Struct({ id: Schema.Number })])"
            .to_string(),
    );
    union_rpcs.insert(
        "test.allStringObj".to_string(),
        "Schema.Union([Schema.Struct({ id: Schema.String }), Schema.Struct({ id: Schema.NullOr(Schema.String) })])"
            .to_string(),
    );
    assert!(
        !rpc_pointer_is_string("test.mixedLeaf", "/id", &union_rpcs, &defs),
        "Schema.Union([Schema.String, Schema.Number]) must be refused"
    );
    assert!(
        rpc_pointer_is_string("test.nullableLeaf", "/id", &union_rpcs, &defs),
        "Schema.Union([Schema.String, Schema.Null]) must be accepted"
    );
    assert!(
        !rpc_pointer_is_string("test.mixedObj", "/id", &union_rpcs, &defs),
        "object union with non-string /id variant must be refused"
    );
    assert!(
        rpc_pointer_is_string("test.allStringObj", "/id", &union_rpcs, &defs),
        "object union with string/nullable-string /id in every variant must be accepted"
    );

    // Every step in KERNEL_STEP_OUTPUTS must be in KERNEL_STEPS and every output pointer must
    // resolve to a string id field in every variant of its single RPC's result schema.
    for (cmd, outputs) in KERNEL_STEP_OUTPUTS {
        let method = kernel_step_rpc(cmd).unwrap_or_else(|| {
            panic!("KERNEL_STEP_OUTPUTS entry {cmd:?} is not in KERNEL_STEPS / KERNEL_STEP_RPCS")
        });
        for o in *outputs {
            assert!(
                rpc_pointer_is_string(method, o.pointer, &rpc_success, &defs),
                "KERNEL_STEP_OUTPUTS {cmd}.{} (pointer {:?}) does not resolve to a string id field in every variant of RPC {method:?}'s result schema",
                o.name,
                o.pointer
            );
        }
    }
}

fn strip_ts_comments(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    let mut in_str: Option<u8> = None;
    let mut esc = false;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_str {
            out.push(b as char);
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == q {
                in_str = None;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' || b == b'`' {
            in_str = Some(b);
            out.push(b as char);
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        out.push(b as char);
        i += 1;
    }
    out
}

fn find_matching_delim(s: &str, open_idx: usize, open: u8, close: u8) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut in_str: Option<u8> = None;
    let mut esc = false;
    for (i, &b) in bytes.iter().enumerate().skip(open_idx) {
        if let Some(q) = in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == q {
                in_str = None;
            }
            continue;
        }
        if b == b'"' || b == b'\'' || b == b'`' {
            in_str = Some(b);
            continue;
        }
        if b == open {
            depth += 1;
        } else if b == close {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

fn split_top_level(s: &str, sep: u8) -> Vec<&str> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut dp = 0usize;
    let mut db = 0usize;
    let mut dc = 0usize;
    let mut in_str: Option<u8> = None;
    let mut esc = false;
    let mut start = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        if let Some(q) = in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == q {
                in_str = None;
            }
            continue;
        }
        if b == b'"' || b == b'\'' || b == b'`' {
            in_str = Some(b);
            continue;
        }
        match b {
            b'(' => dp += 1,
            b')' => dp = dp.saturating_sub(1),
            b'[' => db += 1,
            b']' => db = db.saturating_sub(1),
            b'{' => dc += 1,
            b'}' => dc = dc.saturating_sub(1),
            _ if b == sep && dp == 0 && db == 0 && dc == 0 => {
                let piece = s[start..i].trim();
                if !piece.is_empty() {
                    out.push(piece);
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    let tail = s[start..].trim();
    if !tail.is_empty() {
        out.push(tail);
    }
    out
}

fn parse_rpc_success_schemas(sources: &[&str]) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    for raw in sources {
        let s = strip_ts_comments(raw);
        let mut pos = 0;
        while let Some(idx) = s[pos..].find("Rpc.make(") {
            let call_open = pos + idx + "Rpc.make".len();
            let Some(call_close) = find_matching_delim(&s, call_open, b'(', b')') else {
                break;
            };
            let inner = &s[call_open + 1..call_close];
            let args = split_top_level(inner, b',');
            if args.len() >= 2 {
                let method = args[0].trim().trim_matches('"').trim_matches('\'');
                let cfg = args[1].trim();
                if let Some(body) = cfg.strip_prefix('{').and_then(|x| x.strip_suffix('}')) {
                    for entry in split_top_level(body, b',') {
                        if let Some((k, v)) = entry.split_once(':')
                            && k.trim() == "success"
                        {
                            out.insert(method.to_string(), v.trim().to_string());
                        }
                    }
                }
            }
            pos = call_close + 1;
        }
    }
    out
}

fn parse_ts_const_defs(sources: &[&str]) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    for raw in sources {
        let s = strip_ts_comments(raw);
        let bytes = s.as_bytes();
        let mut pos = 0;
        while pos < bytes.len() {
            let rest = &s[pos..];
            let Some(rel) = rest.find("const ") else {
                break;
            };
            let start = pos + rel;
            let at_stmt = start == 0
                || matches!(bytes[start - 1], b'\n' | b' ' | b'\t' | b';')
                    && (start == 0 || !bytes[start - 1].is_ascii_alphanumeric());
            pos = start + "const ".len();
            if !at_stmt {
                continue;
            }
            let after = s[pos..].trim_start();
            let name_len = after
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .count();
            if name_len == 0 {
                continue;
            }
            let name = &after[..name_len];
            let tail = after[name_len..].trim_start();
            // Skip optional `: Type` annotation up to `=`.
            let Some(eq_idx) = find_top_level_char(tail, b'=') else {
                continue;
            };
            if tail.as_bytes().get(eq_idx + 1) == Some(&b'>') {
                continue;
            }
            let rhs_start = &tail[eq_idx + 1..];
            let Some(semi) = find_top_level_char(rhs_start, b';') else {
                continue;
            };
            let rhs = rhs_start[..semi].trim();
            if !rhs.is_empty() && !out.contains_key(name) {
                out.insert(name.to_string(), rhs.to_string());
            }
        }
    }
    out
}

fn find_top_level_char(s: &str, target: u8) -> Option<usize> {
    let mut dp = 0usize;
    let mut db = 0usize;
    let mut dc = 0usize;
    let mut in_str: Option<u8> = None;
    let mut esc = false;
    for (i, &b) in s.as_bytes().iter().enumerate() {
        if let Some(q) = in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == q {
                in_str = None;
            }
            continue;
        }
        if b == b'"' || b == b'\'' || b == b'`' {
            in_str = Some(b);
            continue;
        }
        match b {
            b'(' => dp += 1,
            b')' => dp = dp.saturating_sub(1),
            b'[' => db += 1,
            b']' => db = db.saturating_sub(1),
            b'{' => dc += 1,
            b'}' => dc = dc.saturating_sub(1),
            _ if b == target && dp == 0 && db == 0 && dc == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

fn split_pipe(expr: &str) -> (&str, Option<&str>) {
    let s = expr.trim();
    let mut dp = 0usize;
    let mut db = 0usize;
    let mut dc = 0usize;
    let bytes = s.as_bytes();
    for i in 0..bytes.len() {
        match bytes[i] {
            b'(' => dp += 1,
            b')' => dp = dp.saturating_sub(1),
            b'[' => db += 1,
            b']' => db = db.saturating_sub(1),
            b'{' => dc += 1,
            b'}' => dc = dc.saturating_sub(1),
            b'.' if dp == 0 && db == 0 && dc == 0 && s[i..].starts_with(".pipe(") => {
                return (s[..i].trim(), Some(&s[i..]));
            }
            _ => {}
        }
    }
    (s, None)
}

fn strip_pipe(expr: &str) -> &str {
    split_pipe(expr).0
}

fn decode_encoded_key(pipe_tail: &str, wire_key: &str) -> Option<String> {
    let idx = pipe_tail.find("Schema.encodeKeys(")?;
    let open = idx + "Schema.encodeKeys".len();
    let close = find_matching_delim(pipe_tail, open, b'(', b')')?;
    let inner = pipe_tail[open + 1..close].trim();
    let body = inner.strip_prefix('{')?.strip_suffix('}')?;
    for entry in split_top_level(body, b',') {
        if let Some((k, v)) = entry.split_once(':') {
            let struct_key = k.trim().trim_matches('"').trim_matches('\'');
            let mapped = v.trim().trim_matches('"').trim_matches('\'');
            if mapped == wire_key {
                return Some(struct_key.to_string());
            }
        }
    }
    None
}

fn unwrap_call<'a>(expr: &'a str, name: &str) -> Option<&'a str> {
    let s = strip_pipe(expr);
    let prefix = format!("{name}(");
    let rest = s.strip_prefix(&prefix)?;
    let close = find_matching_delim(s, name.len(), b'(', b')')?;
    (close == s.len() - 1).then(|| rest[..rest.len() - 1].trim().trim_end_matches(',').trim())
}

fn ts_expr_is_null(
    expr: &str,
    defs: &std::collections::BTreeMap<String, String>,
    depth: usize,
) -> bool {
    if depth > 12 {
        return false;
    }
    let s = strip_pipe(expr).trim();
    if s == "Schema.Null" || s == "Schema.Literal(null)" {
        return true;
    }
    let ident = s.strip_prefix("G.").unwrap_or(s);
    if ident
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && let Some(rhs) = defs.get(ident)
    {
        return ts_expr_is_null(rhs, defs, depth + 1);
    }
    false
}

fn ts_expr_is_string(
    expr: &str,
    defs: &std::collections::BTreeMap<String, String>,
    depth: usize,
) -> bool {
    if depth > 12 {
        return false;
    }
    let s = strip_pipe(expr).trim();
    if s == "Schema.String" || s.starts_with("Schema.String.check(") {
        return true;
    }
    for wrap in [
        "Schema.optional",
        "Schema.optionalKey",
        "Schema.NullOr",
        "opt",
    ] {
        if let Some(inner) = unwrap_call(s, wrap) {
            return ts_expr_is_string(inner, defs, depth + 1);
        }
    }
    if let Some(inner) = unwrap_call(s, "Schema.Union") {
        let args = split_top_level(inner, b',');
        if let Some(arr) = args.first()
            && let Some(body) = arr
                .trim()
                .strip_prefix('[')
                .and_then(|x| x.strip_suffix(']'))
        {
            let branches = split_top_level(body, b',');
            if branches.is_empty() {
                return false;
            }
            let mut has_string = false;
            for branch in branches {
                if ts_expr_is_string(branch, defs, depth + 1) {
                    has_string = true;
                } else if !ts_expr_is_null(branch, defs, depth + 1) {
                    return false;
                }
            }
            return has_string;
        }
    }
    let ident = s.strip_prefix("G.").unwrap_or(s);
    if ident
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && let Some(rhs) = defs.get(ident)
    {
        return ts_expr_is_string(rhs, defs, depth + 1);
    }
    false
}

fn resolve_ts_pointer(
    expr: &str,
    tokens: &[String],
    defs: &std::collections::BTreeMap<String, String>,
    depth: usize,
) -> bool {
    if depth > 16 {
        return false;
    }
    if tokens.is_empty() {
        return ts_expr_is_string(expr, defs, depth + 1);
    }
    let (s, pipe_tail) = split_pipe(expr);
    let remapped: Vec<String>;
    let tokens = if let Some(tail) = pipe_tail
        && let Some(struct_key) = decode_encoded_key(tail, &tokens[0])
    {
        remapped = std::iter::once(struct_key)
            .chain(tokens[1..].iter().cloned())
            .collect();
        remapped.as_slice()
    } else {
        tokens
    };
    for wrap in [
        "answer",
        "kept",
        "Schema.optional",
        "Schema.optionalKey",
        "opt",
    ] {
        if let Some(inner) = unwrap_call(s, wrap) {
            return resolve_ts_pointer(inner, tokens, defs, depth + 1);
        }
    }
    if let Some(inner) = unwrap_call(s, "Schema.Union") {
        let args = split_top_level(inner, b',');
        if let Some(arr) = args.first()
            && let Some(body) = arr
                .trim()
                .strip_prefix('[')
                .and_then(|x| x.strip_suffix(']'))
        {
            let branches = split_top_level(body, b',');
            return !branches.is_empty()
                && branches
                    .into_iter()
                    .all(|branch| resolve_ts_pointer(branch, tokens, defs, depth + 1));
        }
    }
    if let Some(inner) = unwrap_call(s, "wire") {
        let args = split_top_level(inner, b',');
        if let Some(overrides) = args.get(1)
            && resolve_ts_object_fields(overrides, tokens, defs, depth + 1)
        {
            return true;
        }
        if let Some(base) = args.first() {
            return resolve_ts_pointer(base, tokens, defs, depth + 1);
        }
    }
    if let Some(inner) = unwrap_call(s, "Schema.Struct") {
        return resolve_ts_object_fields(inner, tokens, defs, depth + 1);
    }
    if s.starts_with('{') && s.ends_with('}') {
        return resolve_ts_object_fields(s, tokens, defs, depth + 1);
    }
    let ident = s.strip_prefix("G.").unwrap_or(s);
    if ident
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && let Some(rhs) = defs.get(ident)
    {
        return resolve_ts_pointer(rhs, tokens, defs, depth + 1);
    }
    false
}

fn resolve_ts_object_fields(
    obj: &str,
    tokens: &[String],
    defs: &std::collections::BTreeMap<String, String>,
    depth: usize,
) -> bool {
    let Some(body) = obj
        .trim()
        .strip_prefix('{')
        .and_then(|x| x.strip_suffix('}'))
    else {
        return false;
    };
    let head = &tokens[0];
    let rest = &tokens[1..];
    for entry in split_top_level(body, b',') {
        let entry = entry.trim();
        if let Some(spread) = entry.strip_prefix("...") {
            let spread = spread.trim().trim_end_matches(".fields");
            if resolve_ts_pointer(spread, tokens, defs, depth + 1) {
                return true;
            }
            continue;
        }
        if let Some((k, v)) = entry.split_once(':') {
            let key = k.trim().trim_matches('"').trim_matches('\'');
            if key == head {
                return resolve_ts_pointer(v.trim(), rest, defs, depth + 1);
            }
        }
    }
    false
}

fn rpc_pointer_is_string(
    method: &str,
    pointer: &str,
    rpc_success: &std::collections::BTreeMap<String, String>,
    defs: &std::collections::BTreeMap<String, String>,
) -> bool {
    let Some(schema_expr) = rpc_success.get(method) else {
        return false;
    };
    let tokens: Vec<String> = if pointer.is_empty() {
        Vec::new()
    } else if let Some(rest) = pointer.strip_prefix('/') {
        rest.split('/')
            .map(|t| t.replace("~1", "/").replace("~0", "~"))
            .collect()
    } else {
        return false;
    };
    resolve_ts_pointer(schema_expr, &tokens, defs, 0)
}
