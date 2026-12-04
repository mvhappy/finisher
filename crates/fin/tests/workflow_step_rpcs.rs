//! Every kernel workflow step's `fin` command sends exactly its one advertised RPC (plan 8L
//! Task 12, Decision 10; `fin_plugin_api::workflow::steps`). A step runs in the server as that
//! one call with the step's own arguments, so whatever the CLI does around it (a default branch
//! from `fin-config.json` checked with `branch.list`, a `tx.get` replaying an idempotency key, a
//! second call) is a difference the registry metadata cannot show. Each step's CLI runs here
//! against a recording fake server, with a `fin-config.json` default branch present and the
//! arguments a workflow must state (`KERNEL_STEP_REQUIRED_ARGS`) given explicitly: besides the
//! project binding (`project.open`, which a run supplies) it must send that one RPC and nothing
//! else, carrying the stated values and never the configured default.

use crate::support;

use fin_plugin_api::workflow::steps::{
    KERNEL_STEP_REQUIRED_ARGS, KERNEL_STEPS, kernel_step_required_args, kernel_step_rpc,
};
use serde_json::{Value, json};
use support::scripted::{Reply, Scripted, basics};

const PROJECT_ID: &str = "01fakeproject0000000000000";
/// The default branch `fin-config.json` names: no step may send it or look it up.
const CONFIGURED: &str = "configured-default";
/// What the test states for a required branch-like argument.
const EXPLICIT: &str = "explicit-branch";

/// The `fin` line of kernel step `cmd`, with only the arguments its CLI cannot do without
/// (none a workflow must state: [`required_flags`] adds those).
fn argv(cmd: &str) -> Option<&'static [&'static str]> {
    Some(match cmd {
        "agent.interrupt" => &["agent", "interrupt", "s1"],
        "agent.ls" => &["agent", "ls"],
        "agent.resume" => &["agent", "resume", "s1", "go on"],
        "agent.rollback" => &["agent", "rollback", "s1", "--to-run", "1"],
        "agent.send" => &["agent", "send", "s1", "hello"],
        "agent.stop" => &["agent", "stop", "s1"],
        "agent.wait" => &["agent", "wait", "s1"],
        "analysis.marks" => &[
            "analysis",
            "marks",
            "ar:x",
            "--set",
            "words",
            "--from-ms",
            "0",
            "--to-ms",
            "1000",
        ],
        "approval.ls" => &["approval", "ls"],
        "approval.wait" => &["approval", "wait", "ap1"],
        "asset.hash" => &["asset", "hash", "a1"],
        "asset.relink" => &["asset", "relink", "a1"],
        "branch.archive" => &["branch", "archive", "b1"],
        "branch.ls" => &["branch", "ls"],
        "branch.new" => &["branch", "new", "nb"],
        "branch.rename" => &["branch", "rename", "b1", "b2"],
        "cache.gc" => &["cache", "gc"],
        "cache.status" => &["cache", "status"],
        "checkpoint" => &["checkpoint", "c1"],
        "cherry-pick" => &["cherry-pick", "tx1"],
        "diagnostics.consent" => &["diagnostics", "consent", "diagnostics", "off"],
        "diagnostics.project" => &["diagnostics", "project", "never"],
        "diagnostics.purge" => &["diagnostics", "purge"],
        "drop" => &["drop", "tx1", "--from", "b1"],
        "fonts.status" => &["fonts", "status"],
        "guide" => &["guide"],
        "job.cancel" => &["job", "cancel", "j1"],
        "job.ls" => &["job", "ls"],
        "job.pause" => &["job", "pause", "j1"],
        "job.resume" => &["job", "resume", "j1"],
        "job.show" => &["job", "show", "j1"],
        "library.ls" => &["library", "ls"],
        "library.search" => &["library", "search", "hello"],
        "library.status" => &["library", "status", "l1"],
        "media.caps" => &["media", "caps"],
        "media.probe" => &["media", "probe", "a1"],
        "media.status" => &["media", "status", "a1"],
        "merge" => &["merge", "b1"],
        "models.fetch" => &["models", "fetch", "m1"],
        "models.ls" => &["models", "ls"],
        "plugin.agents" => &["plugin", "agents", "@acme/x", "allow"],
        "plugin.disable" => &["plugin", "disable", "@acme/x"],
        "plugin.enable" => &["plugin", "enable", "@acme/x"],
        "plugin.info" => &["plugin", "info", "@acme/x"],
        "plugin.ls" => &["plugin", "ls"],
        "plugin.rm" => &["plugin", "rm", "@acme/x"],
        "plugin.search" => &["plugin", "search"],
        "plugin.suggest" => &["plugin", "suggest", "@acme/x", "--reason", "fits"],
        "project.compact" => &["project", "compact"],
        "project.list" => &["project", "list"],
        "project.status" => &["project", "status"],
        "redo" => &["redo"],
        "registry.forget" => &["registry", "forget", "--root", ROOT_SHA],
        "registry.ls" => &["registry", "ls"],
        "registry.refresh" => &["registry", "refresh"],
        "registry.rm" => &["registry", "rm", "r1"],
        "registry.status" => &["registry", "status", "r1"],
        "revert" => &["revert", "m1"],
        "review.close" => &["review", "close", "i1", "--dismissed"],
        "review.comment" => &["review", "comment", "i1", "looks good"],
        "review.ls" => &["review", "ls"],
        "review.refresh" => &["review", "refresh", "i1"],
        "review.request" => &["review", "request", "--title", "t"],
        "review.show" => &["review", "show", "i1"],
        "search" => &["search", "hello"],
        "undo" => &["undo"],
        "workspace.ls" => &["workspace", "ls"],
        _ => return None,
    })
}

const ROOT_SHA: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// The `fin` flags stating required argument `arg` of `cmd`, and the value the RPC must carry.
fn required_flags(cmd: &str, arg: &str) -> Option<(&'static [&'static str], Value)> {
    Some(match (cmd, arg) {
        (_, "branch") | ("review.request", "source") => (&["--branch", EXPLICIT], json!(EXPLICIT)),
        ("cherry-pick" | "drop" | "merge", "into") => (&["--into", EXPLICIT], json!(EXPLICIT)),
        ("branch.new", "from") => (&["--from", EXPLICIT], json!(EXPLICIT)),
        // `fin branch archive` always states it (`--restore` makes it false).
        ("branch.archive", "archived") => (&[], json!(true)),
        ("diagnostics.purge", "selector") => (&["--all"], json!("all")),
        ("agent.wait" | "approval.wait", "timeoutMs") => (&["--timeout", "1"], json!(1000)),
        ("analysis.marks", "maxMarks") => (&["--max-marks", "150"], json!(150)),
        _ => return None,
    })
}

fn fake() -> Scripted {
    let fake = Scripted::start(|tag, _| basics(tag).unwrap_or_else(|| Reply::Ok(json!({}))));
    std::fs::create_dir_all(&fake.sd).unwrap();
    std::fs::write(
        fake.sd.join("fin-config.json"),
        json!({ "defaultBranch": { PROJECT_ID: CONFIGURED } }).to_string(),
    )
    .unwrap();
    fake
}

/// The requests `fin args` sent, the project binding left out.
fn sent(fake: &Scripted, args: &[&str]) -> Vec<Value> {
    fake.clear();
    let _ = fake.run(args);
    fake.requests()
        .into_iter()
        .filter(|f| f["tag"] != "project.open")
        .collect()
}

#[test]
fn every_kernel_step_cli_sends_exactly_its_one_rpc() {
    let fake = fake();
    let mut problems = Vec::new();
    for &cmd in KERNEL_STEPS {
        let rpc = kernel_step_rpc(cmd).unwrap_or_else(|| panic!("{cmd}: no RPC"));
        let Some(base) = argv(cmd) else {
            problems.push(format!("{cmd}: no CLI line in this test; add one"));
            continue;
        };
        let mut args: Vec<&str> = base.to_vec();
        let mut expect = Vec::new();
        for &arg in kernel_step_required_args(cmd) {
            let Some((flags, value)) = required_flags(cmd, arg) else {
                problems.push(format!("{cmd}: no CLI flag for required argument {arg:?}"));
                continue;
            };
            args.extend_from_slice(flags);
            expect.push((arg, value));
        }
        let requests = sent(&fake, &args);
        let tags: Vec<&str> = requests
            .iter()
            .map(|f| f["tag"].as_str().unwrap_or(""))
            .collect();
        if tags != [rpc] {
            problems.push(format!(
                "fin {}: sent {tags:?}, not [{rpc:?}]",
                args.join(" ")
            ));
            continue;
        }
        let payload = &requests[0]["payload"];
        for (arg, value) in &expect {
            if payload[*arg] != *value {
                problems.push(format!(
                    "fin {}: {rpc} {arg} is {}, not the stated {value}",
                    args.join(" "),
                    payload[*arg]
                ));
            }
        }
        if payload.to_string().contains(CONFIGURED) {
            problems.push(format!(
                "fin {}: {rpc} carries fin-config.json's default branch: {payload}",
                args.join(" ")
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The check above sees what the registry cannot: a step's CLI without its required branch
/// looks the configured default up first, and one given an idempotency key replays it first.
#[test]
fn the_recording_check_sees_hidden_pre_calls() {
    let fake = fake();
    let tags = |args: &[&str]| -> Vec<String> {
        sent(&fake, args)
            .iter()
            .filter_map(|f| f["tag"].as_str().map(str::to_string))
            .collect()
    };
    assert_eq!(tags(&["asset", "hash", "a1"])[0], "branch.list");
    assert_eq!(
        tags(&["review", "request", "--title", "t"])[0],
        "branch.list"
    );
    let replayed = tags(&[
        "branch",
        "new",
        "nb",
        "--from",
        EXPLICIT,
        "--idem-key",
        "k1",
    ]);
    assert_eq!(replayed, ["tx.get", "branch.create"]);
}

#[test]
fn required_args_name_allow_listed_steps_in_order() {
    let names: Vec<&str> = KERNEL_STEP_REQUIRED_ARGS.iter().map(|(c, _)| *c).collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(
        names, sorted,
        "KERNEL_STEP_REQUIRED_ARGS must be sorted and unique"
    );
    for (cmd, args) in KERNEL_STEP_REQUIRED_ARGS {
        assert!(KERNEL_STEPS.contains(cmd), "{cmd} is not a kernel step");
        assert!(!args.is_empty(), "{cmd}: empty required arguments");
        for arg in *args {
            assert!(
                required_flags(cmd, arg).is_some(),
                "{cmd}: no CLI flag for {arg:?}"
            );
        }
    }
}
