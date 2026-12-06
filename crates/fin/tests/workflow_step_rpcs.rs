//! Every kernel workflow step's `fin` command sends exactly its one advertised RPC, whose payload
//! is the step's arguments (plan 8L Task 12, Decision 10; `fin_plugin_api::workflow::steps`). A
//! step runs in the server as that one call with the step's own arguments, so whatever the CLI
//! does around it (a default branch from `fin-config.json` checked with `branch.list`, a `tx.get`
//! replaying an idempotency key, a second call, a field it adds) is a difference the registry
//! metadata cannot show. Each step's CLI runs here once per argument form (and once with its
//! optional fields) against a recording fake server answering as the contract does, with a
//! `fin-config.json` default branch present. It must exit 0 and send the project binding
//! (`project.open`) only where the step's RPC takes the run's project, then that one RPC, whose
//! payload is exactly the stated arguments plus what the run supplies (`StepArgs::run`). Every
//! request it sends and every reply the fake gives is decoded by the contract's own codecs
//! (`support/rpc_contract.mjs`), so a case cannot pass on a payload the server would refuse or
//! a reply it could never give.

use crate::support;

use fin_plugin_api::workflow::steps::{
    KERNEL_STEP_RPCS, KERNEL_STEPS, kernel_step_arg_problems, kernel_step_args, kernel_step_rpc,
};
use serde_json::{Map, Value, json};
use support::scripted::{Reply, Scripted, basics, contract_problems};

const PROJECT_ID: &str = "01fakeproject0000000000000";
/// The default branch `fin-config.json` names: no step may send it or look it up.
const CONFIGURED: &str = "configured-default";
/// What the test states for a branch-like argument.
const E: &str = "explicit-branch";
const ROOT_SHA: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// The invocations of kernel step `cmd`: a `fin` line and the arguments a workflow states for the
/// payload it sends. Together they cover every form of the step and each optional field.
fn cases(cmd: &str) -> Option<Vec<(Vec<&'static str>, Value)>> {
    let c = |argv: &[&'static str], args: Value| (argv.to_vec(), args);
    Some(match cmd {
        "agent.interrupt" => vec![c(&["agent", "interrupt", "s1"], json!({"sessionId": "s1"}))],
        "agent.ls" => vec![c(&["agent", "ls"], json!({}))],
        "agent.resume" => vec![
            c(&["agent", "resume", "s1"], json!({"sessionId": "s1"})),
            c(
                &["agent", "resume", "s1", "go on"],
                json!({"sessionId": "s1", "prompt": "go on"}),
            ),
            c(
                &["agent", "resume", "s1", "--resend-returned"],
                json!({"sessionId": "s1", "resendReturned": true}),
            ),
        ],
        "agent.rollback" => vec![c(
            &["agent", "rollback", "s1", "--to-run", "1"],
            json!({"sessionId": "s1", "toRun": 1}),
        )],
        "agent.send" => vec![c(
            &["agent", "send", "s1", "hello"],
            json!({"sessionId": "s1", "text": "hello"}),
        )],
        "agent.stop" => vec![c(&["agent", "stop", "s1"], json!({"sessionId": "s1"}))],
        "agent.wait" => vec![
            c(
                &["agent", "wait", "s1", "--timeout", "5"],
                json!({"ids": ["s1"], "timeoutMs": 5000}),
            ),
            c(
                &["agent", "wait", "s1", "s2", "--timeout", "5", "--any"],
                json!({"ids": ["s1", "s2"], "timeoutMs": 5000, "any": true}),
            ),
        ],
        "analysis.marks" => vec![c(
            &[
                "analysis",
                "marks",
                "ar:x",
                "--set",
                "words",
                "--from-ms",
                "0",
                "--to-ms",
                "1000",
                "--max-marks",
                "150",
            ],
            json!({"ref": "ar:x", "set": "words", "fromMs": 0, "toMs": 1000, "maxMarks": 150}),
        )],
        "approval.ls" => vec![
            c(&["approval", "ls"], json!({})),
            c(
                &["approval", "ls", "--status", "open", "--session", "s1"],
                json!({"status": "open", "sessionId": "s1"}),
            ),
        ],
        "approval.wait" => vec![c(
            &["approval", "wait", "ap1", "--timeout", "5"],
            json!({"id": "ap1", "timeoutMs": 5000}),
        )],
        "asset.hash" => vec![
            c(
                &["asset", "hash", "a1", "--branch", E],
                json!({"asset": "a1", "branch": E}),
            ),
            // fin's own wait budget, which a step states (the server's default is shorter).
            c(
                &["asset", "hash", "a1", "--branch", E, "--wait"],
                json!({"asset": "a1", "branch": E, "wait": true, "timeoutMs": 90_000}),
            ),
        ],
        "asset.relink" => vec![c(
            &["asset", "relink", "a1", "--branch", E],
            json!({"asset": "a1", "branch": E}),
        )],
        "branch.archive" => vec![
            c(
                &["branch", "archive", "b1"],
                json!({"branch": "b1", "archived": true}),
            ),
            c(
                &["branch", "archive", "b1", "--restore"],
                json!({"branch": "b1", "archived": false}),
            ),
        ],
        "branch.ls" => vec![
            c(&["branch", "ls"], json!({"all": false})),
            c(&["branch", "ls", "--all"], json!({"all": true})),
        ],
        "branch.new" => vec![
            c(
                &["branch", "new", "nb", "--from", E],
                json!({"name": "nb", "from": E}),
            ),
            c(
                &["branch", "new", "nb", "--from", "b1@3"],
                json!({"name": "nb", "from": "b1", "at": {"seq": 3}}),
            ),
        ],
        "branch.rename" => vec![c(
            &["branch", "rename", "b1", "b2"],
            json!({"branch": "b1", "name": "b2"}),
        )],
        "cache.gc" => vec![
            c(&["cache", "gc"], json!({})),
            c(&["cache", "gc", "--to", "1.5"], json!({"toGiB": 1.5})),
        ],
        "cache.status" => vec![c(&["cache", "status"], json!({}))],
        "checkpoint" => vec![c(
            &["checkpoint", "c1", "--branch", E],
            json!({"name": "c1", "branch": E}),
        )],
        "cherry-pick" => vec![c(
            &["cherry-pick", "tx1", "--into", E],
            json!({"origin": "tx1", "into": E}),
        )],
        "diagnostics.consent" => vec![c(
            &["diagnostics", "consent", "diagnostics", "off"],
            json!({"purpose": "diagnostics", "value": "off"}),
        )],
        "diagnostics.project" => vec![c(
            &["diagnostics", "project", "never"],
            json!({"collect": "never"}),
        )],
        "diagnostics.purge" => vec![c(
            &["diagnostics", "purge", "--all"],
            json!({"selector": "all"}),
        )],
        "drop" => vec![
            c(
                &["drop", "tx1", "--from", "b1", "--into", E],
                json!({"drops": ["tx1"], "from": "b1", "into": E}),
            ),
            c(
                &["drop", "tx1", "--from", "b1", "--into", E, "--undo"],
                json!({"undrops": ["tx1"], "from": "b1", "into": E}),
            ),
        ],
        "fonts.status" => vec![c(&["fonts", "status"], json!({}))],
        "guide" => vec![
            c(&["guide"], json!({})),
            c(&["guide", "workflows"], json!({"topic": "workflows"})),
        ],
        "job.cancel" => vec![c(&["job", "cancel", "j1"], json!({"job": "j1"}))],
        "job.ls" => vec![
            c(&["job", "ls"], json!({})),
            c(
                &[
                    "job",
                    "ls",
                    "--state",
                    "running",
                    "--kind",
                    "media.hash",
                    "--mine",
                    "--limit",
                    "5",
                    "--cursor",
                    "c1",
                ],
                json!({"state": ["running"], "kind": "media.hash", "mine": true, "limit": 5, "cursor": "c1"}),
            ),
        ],
        "job.pause" => vec![
            c(&["job", "pause", "j1"], json!({"job": "j1"})),
            c(&["job", "pause", "--all"], json!({"all": true})),
        ],
        "job.resume" => vec![
            c(&["job", "resume", "j1"], json!({"job": "j1"})),
            c(&["job", "resume", "--all"], json!({"all": true})),
        ],
        "job.show" => vec![c(&["job", "show", "j1"], json!({"job": "j1"}))],
        "library.ls" => vec![c(&["library", "ls"], json!({}))],
        "library.search" => search_cases(&["library", "search"]),
        "library.status" => vec![c(&["library", "status", "l1"], json!({"id": "l1"}))],
        "media.caps" => vec![
            c(&["media", "caps"], json!({})),
            c(
                &["media", "caps", "--requalify"],
                json!({"requalify": true}),
            ),
        ],
        "media.probe" => vec![c(
            &["media", "probe", "a1", "--branch", E],
            json!({"asset": "a1", "branch": E}),
        )],
        "media.status" => vec![c(
            &["media", "status", "a1", "--branch", E],
            json!({"asset": "a1", "branch": E}),
        )],
        "merge" => vec![
            c(
                &["merge", "b1", "--into", E],
                json!({"from": "b1", "into": E}),
            ),
            c(
                &[
                    "merge",
                    "b1",
                    "--into",
                    E,
                    "--skip-conflicting",
                    "--include",
                    "t1,t2",
                    "--up-to",
                    "3",
                ],
                json!({"from": "b1", "into": E, "skipConflicting": true, "include": ["t1", "t2"], "sourceUpTo": 3}),
            ),
        ],
        "models.fetch" => vec![c(&["models", "fetch", "m1"], json!({"models": ["m1"]}))],
        "models.ls" => vec![c(&["models", "ls"], json!({}))],
        "plugin.agents" => vec![c(
            &["plugin", "agents", "@acme/tool", "allow"],
            json!({"id": "@acme/tool", "unasked": true}),
        )],
        "plugin.disable" => vec![c(
            &["plugin", "disable", "@acme/tool"],
            json!({"id": "@acme/tool"}),
        )],
        "plugin.enable" => vec![c(
            &["plugin", "enable", "@acme/tool"],
            json!({"id": "@acme/tool"}),
        )],
        "plugin.info" => vec![c(
            &["plugin", "info", "@acme/tool"],
            json!({"id": "@acme/tool"}),
        )],
        "plugin.ls" => vec![c(&["plugin", "ls"], json!({}))],
        "plugin.rm" => vec![
            c(&["plugin", "rm", "@acme/tool"], json!({"id": "@acme/tool"})),
            c(
                &["plugin", "rm", "@acme/tool", "--purge-data"],
                json!({"id": "@acme/tool", "purgeData": true}),
            ),
        ],
        "plugin.search" => vec![
            c(&["plugin", "search"], json!({})),
            c(
                &[
                    "plugin",
                    "search",
                    "cut",
                    "--kind",
                    "content",
                    "--registry",
                    "r1",
                ],
                json!({"text": "cut", "kind": "content", "registry": "r1"}),
            ),
        ],
        "plugin.suggest" => vec![c(
            &["plugin", "suggest", "@acme/tool", "--reason", "fits"],
            json!({"id": "@acme/tool", "reason": "fits"}),
        )],
        "project.compact" => vec![c(&["project", "compact"], json!({}))],
        "project.list" => vec![c(&["project", "list"], json!({}))],
        "project.status" => vec![c(&["project", "status"], json!({}))],
        "redo" => vec![c(&["redo", "--branch", E], json!({"branch": E}))],
        "registry.forget" => vec![c(
            &["registry", "forget", "--root", ROOT_SHA],
            json!({"rootSha256": ROOT_SHA}),
        )],
        "registry.ls" => vec![c(&["registry", "ls"], json!({}))],
        "registry.refresh" => vec![
            c(&["registry", "refresh"], json!({})),
            c(&["registry", "refresh", "r1"], json!({"id": "r1"})),
        ],
        "registry.rm" => vec![c(&["registry", "rm", "r1"], json!({"id": "r1"}))],
        "registry.status" => vec![c(&["registry", "status", "r1"], json!({"id": "r1"}))],
        "revert" => vec![c(
            &["revert", "m1", "--branch", E],
            json!({"mergeId": "m1", "branch": E}),
        )],
        "review.close" => vec![c(
            &["review", "close", "i1", "--dismissed"],
            json!({"itemId": "i1", "state": "dismissed"}),
        )],
        "review.comment" => vec![
            c(
                &["review", "comment", "i1", "looks good"],
                json!({"itemId": "i1", "body": "looks good"}),
            ),
            c(
                &[
                    "review",
                    "comment",
                    "i1",
                    "looks good",
                    "--tx",
                    "tx1",
                    "--at",
                    "3/2",
                ],
                json!({"itemId": "i1", "body": "looks good", "txId": "tx1", "at": "3/2"}),
            ),
        ],
        "review.ls" => vec![
            c(&["review", "ls"], json!({})),
            c(
                &["review", "ls", "--state", "open", "--kind", "mergeConflict"],
                json!({"state": "open", "kind": "mergeConflict"}),
            ),
        ],
        "review.refresh" => vec![c(&["review", "refresh", "i1"], json!({"itemId": "i1"}))],
        "review.request" => vec![
            c(
                &["review", "request", "--title", "t", "--branch", E],
                json!({"source": E, "title": "t"}),
            ),
            c(
                &[
                    "review",
                    "request",
                    "--title",
                    "t",
                    "--branch",
                    E,
                    "--into",
                    "main",
                    "--summary",
                    "s",
                ],
                json!({"source": E, "title": "t", "into": "main", "summary": "s"}),
            ),
        ],
        "review.show" => vec![c(&["review", "show", "i1"], json!({"itemId": "i1"}))],
        "search" => search_cases(&["search"]),
        "undo" => vec![
            c(&["undo", "--branch", E], json!({"branch": E})),
            c(
                &["undo", "--branch", E, "--to", "c1"],
                json!({"branch": E, "to": "c1"}),
            ),
        ],
        "workspace.ls" => vec![
            c(&["workspace", "ls"], json!({})),
            c(
                &["workspace", "ls", "--session", "s1"],
                json!({"session": "s1"}),
            ),
            c(
                &["workspace", "ls", "--all", "--registered"],
                json!({"all": true, "registered": true}),
            ),
        ],
        _ => return None,
    })
}

/// `library search` and `search` send the same payload.
fn search_cases(head: &[&'static str]) -> Vec<(Vec<&'static str>, Value)> {
    let line = |tail: &[&'static str]| head.iter().chain(tail).copied().collect::<Vec<_>>();
    vec![
        (line(&[]), json!({})),
        (
            line(&[
                "hello",
                "--lib",
                "l1",
                "--kind",
                "video",
                "--min-duration",
                "1s",
                "--max-duration",
                "2s",
                "--min-width",
                "640",
                "--min-height",
                "480",
                "--since",
                "5",
                "--state",
                "present",
                "--limit",
                "10",
                "--cursor",
                "c1",
            ]),
            json!({
                "query": "hello", "libraries": ["l1"], "kind": "video", "duration": {"min": 1000, "max": 2000},
                "width": {"min": 640}, "height": {"min": 480}, "since": 5, "state": "present", "limit": 10,
                "cursor": "c1",
            }),
        ),
    ]
}

/// The declared outputs of every `fin` command (`fin schema --outputs`).
fn outputs() -> &'static Value {
    static OUT: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    OUT.get_or_init(|| {
        serde_json::from_str(include_str!("../../../packages/contracts/fin-outputs.json")).unwrap()
    })
}

/// The smallest value `schema` admits: required fields only, the first type, enum value or
/// union branch, `null` where allowed, `minItems` items, `minLength` characters.
fn minimal(schema: &Value, defs: &Value, depth: usize) -> Value {
    assert!(depth < 48, "schema too deep: {schema}");
    if let Some(r) = schema["$ref"].as_str() {
        let name = r.rsplit('/').next().unwrap();
        return minimal(&defs[name], defs, depth + 1);
    }
    if let Some(c) = schema.get("const") {
        return c.clone();
    }
    if let Some(e) = schema["enum"].as_array() {
        return e[0].clone();
    }
    for key in ["anyOf", "oneOf", "allOf"] {
        if let Some(branches) = schema[key].as_array() {
            if key != "allOf" && branches.iter().any(|b| b["type"] == "null") {
                return Value::Null;
            }
            return minimal(&branches[0], defs, depth + 1);
        }
    }
    let ty = match &schema["type"] {
        Value::Array(types) if types.iter().any(|t| t == "null") => return Value::Null,
        Value::Array(types) => types[0].as_str().unwrap_or("null"),
        other => other.as_str().unwrap_or("null"),
    };
    let min = |k: &str| schema[k].as_u64().unwrap_or(0);
    match ty {
        "object" => {
            let mut o = Map::new();
            for k in schema["required"].as_array().into_iter().flatten() {
                let k = k.as_str().unwrap();
                o.insert(k.into(), minimal(&schema["properties"][k], defs, depth + 1));
            }
            Value::Object(o)
        }
        "array" => {
            let n = min("minItems") as usize;
            Value::Array(vec![minimal(&schema["items"], defs, depth + 1); n])
        }
        "string" => json!("x".repeat(min("minLength").max(1) as usize)),
        "integer" | "number" => json!(min("minimum")),
        "boolean" => json!(false),
        _ => Value::Null,
    }
}

/// A committed history record as `branch.set` and the history writes answer it (the contract's
/// `CommittedTx`, whose `rev` and `tx.txId` the commands print).
fn committed() -> Value {
    json!({ "rev": 2, "tx": { "txId": "tx-run", "branch": E, "author": "fin", "ops": [] } })
}

/// An agent session as the contract's `sessionInfo` carries it.
fn session() -> Value {
    json!({
        "id": "s1", "projectId": PROJECT_ID, "harness": "h", "provider": "openrouter", "model": "m",
        "weights": "open", "role": "worker", "mode": "plan", "base": { "branch": "main", "seq": 0 },
        "status": "starting", "credentialId": "c1", "budget": {},
        "usage": { "input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0, "reasoning": 0, "moneyMicros": 0 },
        "creator": { "principal": { "kind": "anonymous", "id": "p1" } }, "createdAt": 0
    })
}

/// A success answer of `rpc`, from the contract. Where the step's command prints the answer as
/// it is (most do; the steps sharing an RPC declare the same output), its declared output's
/// smallest value; where it reshapes the answer, the RPC's own result with what it reads.
fn reply(rpc: &str) -> Value {
    match rpc {
        "branch.set" | "history.checkpoint" | "history.drop" => return committed(),
        "branch.create" => {
            return json!({
                "branchInfo": {
                    "author": "fin", "display": "nb", "forkSeq": 0, "head": 2, "id": "nb", "name": "nb",
                    "state": "active"
                },
                "dryRun": false,
                "record": committed()
            });
        }
        "history.undo" | "history.redo" | "history.revert" | "history.cherryPick" => {
            return json!({ "committed": [committed()], "dryRun": false, "undone": [] });
        }
        "history.merge" => {
            return json!({
                "committed": [committed()], "dryRun": false, "excluded": [], "mergeId": "m1",
                "merged": [], "skipped": [], "sourceState": "active"
            });
        }
        "agent.session.interrupt" | "agent.session.end" | "agent.session.resume" => {
            return json!({ "sessionInfo": session() });
        }
        "agent.session.rollback" => {
            return json!({
                "sessionInfo": session(), "undone": [], "branches": [], "conversation": "rolledBack"
            });
        }
        "agent.session.wait" => return json!({ "children": [] }),
        "media.capabilities" => {
            return json!({
                "audioCodecs": [], "codecs": [], "encoders": [],
                "gpu": null,
                "workerInfo": { "renderVersion": 0, "sandbox": "none", "version": "1" }
            });
        }
        _ => {}
    }
    let Some((cmd, _)) = KERNEL_STEP_RPCS.iter().find(|(_, r)| *r == rpc) else {
        return json!({});
    };
    let declared = &outputs()["outputs"][*cmd];
    let mut out = minimal(declared, &declared["$defs"], 0);
    // `fin` declares a review item's kind and state as strings; the contract's are enums.
    if let Some(item) = out.get_mut("review").and_then(Value::as_object_mut) {
        item.insert("kind".into(), json!("branchReview"));
        item.insert("state".into(), json!("open"));
    }
    match rpc {
        // `fin` wraps these answers.
        "project.status" => out["projectStatus"].clone(),
        "project.compact" => out["report"].clone(),
        "plugin.search" => out["plugins"].clone(),
        _ => out,
    }
}

fn fake() -> Scripted {
    let fake = Scripted::start(|tag, _| basics(tag).unwrap_or_else(|| Reply::Ok(reply(tag))));
    std::fs::create_dir_all(&fake.sd).unwrap();
    std::fs::write(
        fake.sd.join("fin-config.json"),
        json!({ "defaultBranch": { PROJECT_ID: CONFIGURED } }).to_string(),
    )
    .unwrap();
    fake
}

/// What is wrong with `fin argv` as an invocation of `cmd` stating `args`.
fn check(fake: &Scripted, cmd: &str, argv: &[&str], args: &Value) -> Vec<String> {
    let rpc = kernel_step_rpc(cmd).unwrap();
    let set = kernel_step_args(cmd).unwrap();
    let line = format!("fin {}", argv.join(" "));
    let mut problems = Vec::new();
    let stated: Vec<&str> = args
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let refused = kernel_step_arg_problems(cmd, stated.iter().copied());
    if !refused.is_empty() {
        problems.push(format!(
            "{line}: a workflow cannot state {args}: {refused:?}"
        ));
    }
    fake.clear();
    let ran = fake.run(argv);
    if ran.code != 0 {
        problems.push(format!("{line}: exit {}: {}", ran.code, ran.stdout.trim()));
    }
    let requests = fake.requests();
    let tags: Vec<&str> = requests
        .iter()
        .map(|f| f["tag"].as_str().unwrap_or(""))
        .collect();
    // The project binding is the run's, and only where the RPC takes the run's project.
    let binds = set.run.contains(&"projectId");
    let want: &[&str] = if binds {
        &["project.open", rpc]
    } else {
        &[rpc]
    };
    if tags != want {
        problems.push(format!("{line}: sent {tags:?}, not {want:?}"));
        return problems;
    }
    let mut expect: Map<String, Value> = args.as_object().unwrap().clone();
    let payload = requests.last().unwrap()["payload"].clone();
    for field in set.run {
        match *field {
            "projectId" => {
                expect.insert("projectId".into(), json!(PROJECT_ID));
            }
            // Not a dry run.
            "dryRun" => {}
            // The run's own record: tx id, author and argument hash, whatever their values.
            other => match payload.get(other) {
                Some(v @ Value::String(_)) => {
                    expect.insert(other.into(), v.clone());
                }
                _ => problems.push(format!("{line}: {rpc} has no {other} of the run's")),
            },
        }
    }
    if payload != Value::Object(expect.clone()) {
        problems.push(format!(
            "{line}: {rpc} sent {payload}, not {}",
            Value::Object(expect)
        ));
    }
    if payload.to_string().contains(CONFIGURED) {
        problems.push(format!(
            "{line}: {rpc} carries fin-config.json's default branch"
        ));
    }
    problems
}

#[test]
fn every_kernel_step_cli_sends_exactly_its_arguments() {
    let fake = fake();
    let mut problems = Vec::new();
    let mut exchanges = Vec::new();
    for &cmd in KERNEL_STEPS {
        let set = kernel_step_args(cmd).unwrap_or_else(|| panic!("{cmd}: no argument set"));
        let Some(cases) = cases(cmd) else {
            problems.push(format!("{cmd}: no CLI line in this test; add one"));
            continue;
        };
        let mut forms = Vec::new();
        let mut optional = Vec::new();
        for (argv, args) in &cases {
            problems.extend(check(&fake, cmd, argv, args));
            exchanges.extend(fake.exchanges());
            let mut core: Vec<&str> = Vec::new();
            for k in args.as_object().unwrap().keys() {
                if set.optional.contains(&k.as_str()) {
                    optional.push(k.clone());
                } else {
                    core.push(k);
                }
            }
            core.sort_unstable();
            forms.push(core.join(","));
        }
        // Every form is proven, and every optional field.
        for form in set.forms {
            if !forms.contains(&form.join(",")) {
                problems.push(format!("{cmd}: no case sends the form {form:?}"));
            }
        }
        for f in set.optional {
            if !optional.iter().any(|o| o == f) {
                problems.push(format!("{cmd}: no case sends the optional {f:?}"));
            }
        }
    }
    match contract_problems(&exchanges) {
        Ok(found) => problems.extend(found),
        Err(why) => support::skip_or_fail(&format!("the contract check cannot run: {why}")),
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The contract check refuses a request the server would refuse and a reply it could never give:
/// `review.list` takes the item kinds (`mergeConflict`), not `merge`, and `project.open` always
/// answers the project's `rev`.
#[test]
fn the_contract_check_refuses_what_the_contract_does() {
    let fake = fake();
    fake.clear();
    let ran = fake.run(&["review", "ls", "--kind", "merge"]);
    assert_eq!(ran.code, 0, "the fake answers anything: {}", ran.stdout);
    let mut exchanges = fake.exchanges();
    exchanges.push(json!({
        "tag": "project.open",
        "payload": { "dir": "film" },
        "reply": { "projectId": PROJECT_ID },
    }));
    let found = match contract_problems(&exchanges) {
        Ok(found) => found,
        Err(why) => return support::skip_or_fail(&format!("the contract check cannot run: {why}")),
    };
    assert_eq!(found.len(), 2, "{found:#?}");
    assert!(found[0].starts_with("review.list request"), "{found:#?}");
    assert!(found[1].starts_with("project.open reply"), "{found:#?}");
}

/// The check above sees what the registry cannot: a step's CLI without its branch looks the
/// configured default up first, and one given an idempotency key replays it first.
#[test]
fn the_recording_check_sees_hidden_pre_calls() {
    let fake = fake();
    let tags = |args: &[&str]| -> Vec<String> {
        fake.clear();
        let _ = fake.run(args);
        fake.tags()
            .into_iter()
            .filter(|t| t != "project.open")
            .collect()
    };
    assert_eq!(tags(&["asset", "hash", "a1"])[0], "branch.list");
    assert_eq!(
        tags(&["review", "request", "--title", "t"])[0],
        "branch.list"
    );
    let replayed = tags(&["branch", "new", "nb", "--from", E, "--idem-key", "k1"]);
    assert_eq!(replayed, ["tx.get", "branch.create"]);
    // And a case whose arguments leave out a field its CLI sends is refused.
    let problems = check(
        &fake,
        "branch.rename",
        &["branch", "rename", "b1", "b2"],
        &json!({"branch": "b1"}),
    );
    assert!(problems.iter().any(|p| p.contains("not {")), "{problems:?}");
}
