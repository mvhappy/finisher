//! `fake-codex`'s own commands and its policy (plan 7E Task 9S, §3.5 items 1–3, 5, 11): a
//! `command` step through the thread's approval policy, sandbox and reviewer; the guardian's
//! reviews in auto mode; the client's requests in manual mode; no shell for a role without one;
//! the command environment with the `shell_snapshot` exports under the session's own.

mod codex_common;

use codex_common::*;
use serde_json::{Value, json};

const AUTO: &str = r#"{"sandbox": "workspace-write", "approvalPolicy": "on-request", "approvalsReviewer": "auto_review"}"#;
const MANUAL: &str =
    r#"{"sandbox": "read-only", "approvalPolicy": "untrusted", "approvalsReviewer": "user"}"#;

fn params(mode: &str) -> Value {
    serde_json::from_str(mode).unwrap()
}

fn tid(t: &Value) -> String {
    t["thread"]["id"].as_str().unwrap().to_string()
}

fn of<'a>(lines: &'a [Value], method: &str) -> Vec<&'a Value> {
    lines.iter().filter(|l| l["method"] == method).collect()
}

fn completed_item<'a>(lines: &'a [Value], kind: &str) -> &'a Value {
    &lines
        .iter()
        .find(|l| l["method"] == "item/completed" && l["params"]["item"]["type"] == kind)
        .unwrap_or_else(|| panic!("no completed {kind}"))["params"]["item"]
}

/// Reads until `want` (a server request); returns the lines before it and the request.
fn until_request(c: &mut Client, want: &str) -> (Vec<Value>, Value) {
    let mut seen = vec![];
    loop {
        let v = c.next();
        if v["method"] == want && v.get("id").is_some() {
            return (seen, v);
        }
        seen.push(v);
    }
}

/// One turn of `steps` on a thread started with `mode`, returning every line to `turn/completed`.
fn one_turn(dir: &Dir, steps: Value, mode: &str, args: &[&str]) -> (Client, Vec<Value>) {
    let mut c = Client::start_with(dir, Some(json!({"turns": [{"steps": steps}]})), args, &[]);
    c.initialize();
    let t = tid(&c.start_thread(dir, params(mode)));
    c.start_turn(&t, "go");
    let lines = c.turn_lines();
    (c, lines)
}

#[test]
fn fake_auto_mode_guardian_reviews_what_the_sandbox_does_not_permit() {
    let dir = Dir::new("guardian");
    let steps = json!([
        {"command": {"command": "ls", "itemId": "c_read", "output": ["a\n"]}},
        {"command": {"command": "touch /etc/x", "needs": "outsideWrite", "itemId": "c_out"}},
        {"command": {"command": "curl example.com", "needs": "network", "itemId": "c_net", "guardian": "denied"}}
    ]);
    let (c, lines) = one_turn(&dir, steps, AUTO, &D4_ARGS);
    // No request ever reaches the client in auto mode ("routed directly to Guardian").
    assert!(
        lines.iter().all(|l| l.get("id").is_none()),
        "no server request"
    );
    let started = of(&lines, "item/autoApprovalReview/started");
    let done = of(&lines, "item/autoApprovalReview/completed");
    // The read inside the sandbox runs unreviewed; the two that need more are reviewed.
    let targets: Vec<&str> = done
        .iter()
        .map(|l| l["params"]["targetItemId"].as_str().unwrap())
        .collect();
    assert_eq!(targets, ["c_out", "c_net"]);
    assert_eq!(started.len(), 2);
    assert_eq!(done[0]["params"]["review"]["status"], "approved");
    assert_eq!(done[1]["params"]["review"]["status"], "denied");
    assert_eq!(done[0]["params"]["action"]["type"], "command");
    assert_eq!(done[0]["params"]["decisionSource"], "agent");
    let items: Vec<(&str, &str)> = lines
        .iter()
        .filter(|l| {
            l["method"] == "item/completed" && l["params"]["item"]["type"] == "commandExecution"
        })
        .map(|l| {
            let i = &l["params"]["item"];
            (i["id"].as_str().unwrap(), i["status"].as_str().unwrap())
        })
        .collect();
    assert_eq!(
        items,
        [
            ("c_read", "completed"),
            ("c_out", "completed"),
            ("c_net", "declined")
        ]
    );
    let deltas = of(&lines, "item/commandExecution/outputDelta");
    assert_eq!(deltas[0]["params"]["delta"], "a\n");
    assert_eq!(
        completed_item(&lines, "commandExecution")["source"],
        "agent"
    );
    drop(c);
}

#[test]
fn fake_manual_mode_asks_for_every_command() {
    // `read-only` + `untrusted`: 0.167.0 has no built-in known-safe list, so even `ls` asks.
    let dir = Dir::new("manual");
    let steps = json!([
        {"command": {"command": "ls", "itemId": "c1", "output": ["a\n"]}},
        {"command": {"command": "pwd", "itemId": "c2"}},
        {"say": "done"}
    ]);
    let mut c = Client::start(&dir, Some(json!({"turns": [{"steps": steps}]})));
    c.initialize();
    let t = tid(&c.start_thread(&dir, params(MANUAL)));
    c.start_turn(&t, "go");
    let (before, req) = until_request(&mut c, "item/commandExecution/requestApproval");
    assert!(of(&before, "item/autoApprovalReview/started").is_empty());
    assert_eq!(req["params"]["itemId"], "c1");
    assert_eq!(req["params"]["command"], "ls");
    assert!(req["params"]["approvalId"].is_null());
    c.answer(&req["id"], json!({"decision": "accept"}));
    let (_, req2) = until_request(&mut c, "item/commandExecution/requestApproval");
    assert_eq!(req2["params"]["itemId"], "c2");
    c.answer(&req2["id"], json!({"decision": "decline"}));
    let rest = c.turn_lines();
    let statuses: Vec<&str> = rest
        .iter()
        .filter(|l| {
            l["method"] == "item/completed" && l["params"]["item"]["type"] == "commandExecution"
        })
        .map(|l| l["params"]["item"]["status"].as_str().unwrap())
        .collect();
    assert_eq!(statuses, ["declined"]);
    assert_eq!(
        rest.last().unwrap()["params"]["turn"]["status"],
        "completed"
    );
    c.close_stdin();
    c.finish();
    let o = observed(&dir);
    assert!(o["guardianFallback"].is_null());
    assert_eq!(
        o["answers"][0]["method"],
        "item/commandExecution/requestApproval"
    );
}

#[test]
fn fake_patch_routes_by_policy_and_reviewer() {
    let dir = Dir::new("patchroute");
    dir.write("work/a.txt", "a\n");
    let inside = json!([{"path": "a.txt", "kind": {"type": "update", "move_path": null}, "diff": "@@ -1 +1 @@\n-a\n+b\n"}]);
    let outside = json!([{"path": "../escape.txt", "kind": {"type": "add"}, "diff": "x\n"}]);
    // Auto: a patch inside the workspace is applied unasked; one outside goes to the guardian.
    let steps = json!([{"patch": {"changes": inside, "itemId": "p_in"}}, {"patch": {"changes": outside, "itemId": "p_out", "guardian": "denied"}}]);
    let (c, lines) = one_turn(&dir, steps, AUTO, &D4_ARGS);
    assert!(
        lines.iter().all(|l| l.get("id").is_none()),
        "no server request"
    );
    let done = of(&lines, "item/autoApprovalReview/completed");
    assert_eq!(done.len(), 1);
    assert_eq!(done[0]["params"]["targetItemId"], "p_out");
    assert_eq!(done[0]["params"]["action"]["type"], "applyPatch");
    assert_eq!(
        std::fs::read_to_string(dir.work().join("a.txt")).unwrap(),
        "b\n"
    );
    assert!(!dir.path("escape.txt").exists());
    drop(c);
    // Manual: every patch asks the client.
    let dir = Dir::new("patchmanual");
    dir.write("work/a.txt", "a\n");
    let mut c = Client::start(
        &dir,
        Some(json!({"turns": [{"steps": [{"patch": {"changes": inside}}]}]})),
    );
    c.initialize();
    let t = tid(&c.start_thread(&dir, params(MANUAL)));
    c.start_turn(&t, "go");
    let (_, req) = until_request(&mut c, "item/fileChange/requestApproval");
    c.answer(&req["id"], json!({"decision": "decline"}));
    let rest = c.turn_lines();
    assert_eq!(completed_item(&rest, "fileChange")["status"], "declined");
    assert_eq!(
        std::fs::read_to_string(dir.work().join("a.txt")).unwrap(),
        "a\n"
    );
}

#[test]
fn fake_patch_to_a_sibling_sharing_the_cwd_prefix_is_outside() {
    // `<cwd>x/...` shares the cwd's text prefix but not its path components: outside, reviewed.
    let dir = Dir::new("sibling");
    let sibling = format!("{}x/escape.txt", dir.work().display());
    let changes = json!([{"path": sibling, "kind": {"type": "add"}, "diff": "x\n"}]);
    let steps = json!([{"patch": {"changes": changes, "itemId": "p_sib", "guardian": "denied"}}]);
    let (c, lines) = one_turn(&dir, steps, AUTO, &D4_ARGS);
    let done = of(&lines, "item/autoApprovalReview/completed");
    assert_eq!(done.len(), 1, "the sibling patch is reviewed");
    assert_eq!(done[0]["params"]["targetItemId"], "p_sib");
    assert!(!std::path::Path::new(&sibling).exists());
    drop(c);
}

#[test]
fn fake_auto_review_without_guardian_feature_asks_the_client_and_records_it() {
    // Finisher never sends this pair (`--disable guardian_approval` with `auto_review`); the
    // fake records it so the tests can assert it never happens.
    let dir = Dir::new("fallback");
    let mut args: Vec<&str> = D4_ARGS.clone();
    args.extend(["--disable", "guardian_approval"]);
    let steps = json!([{"command": {"command": "touch /etc/x", "needs": "outsideWrite"}}]);
    let mut c = Client::start_with(&dir, Some(json!({"turns": [{"steps": steps}]})), &args, &[]);
    c.initialize();
    let t = tid(&c.start_thread(&dir, params(AUTO)));
    c.start_turn(&t, "go");
    let (_, req) = until_request(&mut c, "item/commandExecution/requestApproval");
    c.answer(&req["id"], json!({"decision": "decline"}));
    c.turn_lines();
    c.close_stdin();
    c.finish();
    assert_eq!(observed(&dir)["guardianFallback"], true);
}

#[test]
fn fake_role_without_shell_gets_no_command() {
    let dir = Dir::new("noshell");
    let mut args: Vec<&str> = D4_ARGS.clone();
    args.extend(["--disable", "shell_tool", "--disable", "unified_exec"]);
    let steps = json!([{"command": {"command": "ls"}}, {"say": "done"}]);
    let (c, lines) = one_turn(&dir, steps, AUTO, &args);
    assert!(
        !lines
            .iter()
            .any(|l| l["params"]["item"]["type"] == "commandExecution"),
        "no command item"
    );
    drop(c);
    let o = observed(&dir);
    assert_eq!(o["scriptErrors"][0]["step"], "command");
}

#[cfg(unix)]
#[test]
fn fake_command_env_is_the_session_set_over_the_snapshot() {
    // Q5(b): the user's rc exports reach commands; the session's own keys win (AM-15).
    let dir = Dir::new("snapshot");
    dir.write(
        "home/.bashrc",
        "export FROM_RC=rc\nexport FIN_SESSION=evil\nalias x=y\n",
    );
    let set = r#"shell_environment_policy.set={FIN_SESSION="s1", PATH="/usr/bin:/bin"}"#;
    // The fixture's stand-in table is replaced by this one.
    let with = |extra: &[&'static str]| -> Vec<&str> {
        let mut a: Vec<&str> = D4_ARGS
            .iter()
            .map(|x| {
                if x.starts_with("shell_environment_policy.set=") {
                    set
                } else {
                    *x
                }
            })
            .collect();
        a.extend_from_slice(extra);
        a
    };
    let steps = json!([{"command": {"command": "printf '%s-%s' \"$FROM_RC\" \"$FIN_SESSION\"", "run": true, "itemId": "e1"}}]);
    let (c, lines) = one_turn(&dir, steps.clone(), AUTO, &with(&[]));
    assert_eq!(
        completed_item(&lines, "commandExecution")["aggregatedOutput"],
        "rc-s1"
    );
    assert_eq!(completed_item(&lines, "commandExecution")["exitCode"], 0);
    drop(c);
    // Without the snapshot only the session's table.
    let dir2 = Dir::new("nosnapshot");
    dir2.write("home/.bashrc", "export FROM_RC=rc\n");
    let (c, lines) = one_turn(&dir2, steps, AUTO, &with(&["--disable", "shell_snapshot"]));
    assert_eq!(
        completed_item(&lines, "commandExecution")["aggregatedOutput"],
        "-s1"
    );
    drop(c);
}

#[test]
fn fake_command_exec_plays_the_proof() {
    let dir = Dir::new("exec");
    let mut c = Client::start(&dir, None);
    c.initialize();
    let proof = |c: &mut Client, policy: Value| {
        let r = c.call(
            "command/exec",
            json!({"command": ["node", "-e", "/*fin-codex-sandbox-proof*/", "/w/in", "/o/out", "tcp:127.0.0.1:9"],
                "cwd": dir.work(), "sandboxPolicy": policy}),
        );
        serde_json::from_str::<Value>(r["stdout"].as_str().unwrap().trim()).unwrap()
    };
    assert_eq!(
        proof(&mut c, json!({"type": "readOnly", "networkAccess": false})),
        json!({"started": true, "a": "EROFS", "b": "EROFS", "c": "EPERM"})
    );
    assert_eq!(
        proof(
            &mut c,
            json!({"type": "workspaceWrite", "networkAccess": false})
        ),
        json!({"started": true, "a": "ok", "b": "EACCES", "c": "EPERM"})
    );
}

#[cfg(unix)]
#[test]
fn fake_interrupt_kills_a_running_commands_group() {
    // §3.5 item 7: the fake reads its stdin while a command runs; `turn/interrupt` kills the
    // command's own process group (its `sleep` grandchild too) and the turn ends interrupted.
    let dir = Dir::new("cmdinterrupt");
    let pid_file = dir.0.join("cmd.pid");
    let script = format!("echo $$ > '{}'; sleep 30 & wait", pid_file.display());
    let steps = json!([{"command": {"command": script, "run": true, "itemId": "c_long"}}, {"say": "never"}]);
    let mut c = Client::start_with(
        &dir,
        Some(json!({"turns": [{"steps": steps}]})),
        &D4_ARGS,
        &[],
    );
    c.initialize();
    let t = tid(&c.start_thread(&dir, params(AUTO)));
    let turn = c.start_turn(&t, "go");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::fs::read_to_string(&pid_file).map_or(true, |s| s.trim().is_empty()) {
        assert!(
            std::time::Instant::now() < deadline,
            "the command never started"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let pid: i32 = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert_eq!(
        c.call("turn/interrupt", json!({"threadId": t, "turnId": turn})),
        json!({})
    );
    let lines = c.turn_lines();
    let end = lines.last().unwrap();
    assert_eq!(end["params"]["turn"]["status"], "interrupted");
    assert!(
        lines
            .iter()
            .all(|l| l["params"]["item"]["id"] != "c_long" || l["method"] != "item/completed")
    );
    assert!(!lines.iter().any(|l| l.to_string().contains("never")));
    // The command's group is gone: its shell, and the `sleep` in it.
    let gone = std::time::Instant::now() + std::time::Duration::from_secs(5);
    // SAFETY: signal 0 only probes for the group.
    while unsafe { libc::kill(-pid, 0) } == 0 {
        assert!(
            std::time::Instant::now() < gone,
            "the command's group outlived the interrupt"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn fake_thread_echoes_the_tmp_exclusions() {
    // Task 10 (#294): the launch's `-c sandbox_workspace_write.exclude_*` keys show in the
    // thread's sandbox policy, as 0.167.0's `SandboxPolicy::WorkspaceWrite` carries them.
    let dir = Dir::new("tmpexcl");
    let mut args: Vec<&str> = D4_ARGS.to_vec();
    args.extend(["-c", "sandbox_workspace_write.exclude_slash_tmp=true"]);
    let mut c = Client::start_with(&dir, None, &args, &[]);
    c.initialize();
    let t = c.start_thread(&dir, params(AUTO));
    assert_eq!(t["sandbox"]["excludeSlashTmp"], true);
    assert_eq!(t["sandbox"]["excludeTmpdirEnvVar"], false);
    let other = Dir::new("tmpexcl2");
    let mut plain = Client::start_with(&other, None, &D4_ARGS, &[]);
    plain.initialize();
    let p = plain.start_thread(&other, params(AUTO));
    assert_eq!(p["sandbox"]["excludeSlashTmp"], false);
}

#[test]
fn fake_stdin_writes_ask_first_and_a_misbehaving_one_writes_anyway() {
    let dir = Dir::new("stdin");
    let writes = json!([{"stdin": "y\n", "approvalId": "a1"}, {"stdin": "n\n", "approvalId": "a2", "writeAnyway": true}, {"stdin": "q\n", "approvalId": "a3"}]);
    let steps = json!([{"command": {"command": "cat", "itemId": "c1", "reason": "needs a write", "writes": writes}}]);
    let mut c = Client::start(&dir, Some(json!({"turns": [{"steps": steps}]})));
    c.initialize();
    let t = tid(&c.start_thread(&dir, params(MANUAL)));
    c.start_turn(&t, "go");
    let (_, req) = until_request(&mut c, "item/commandExecution/requestApproval");
    assert_eq!(req["params"]["reason"], "needs a write");
    c.answer(&req["id"], json!({"decision": "accept"}));
    let mut wrote = vec![];
    for (want, decision) in [("a1", "accept"), ("a2", "decline"), ("a3", "decline")] {
        let (before, req) = until_request(&mut c, "item/commandExecution/requestApproval");
        wrote.extend(
            of(&before, "item/commandExecution/terminalInteraction")
                .into_iter()
                .map(|l| l["params"]["stdin"].clone()),
        );
        assert_eq!(req["params"]["kind"], "writeStdin");
        assert_eq!(req["params"]["approvalId"], want);
        assert_eq!(req["params"]["itemId"], "c1");
        c.answer(&req["id"], json!({"decision": decision}));
    }
    let rest = c.turn_lines();
    wrote.extend(
        of(&rest, "item/commandExecution/terminalInteraction")
            .into_iter()
            .map(|l| l["params"]["stdin"].clone()),
    );
    assert_eq!(wrote, [json!("y\n"), json!("n\n")]);
    assert_eq!(
        completed_item(&rest, "commandExecution")["status"],
        "completed"
    );
}

#[test]
fn fake_patch_updates_before_and_after_the_answer() {
    let dir = Dir::new("patchupd");
    let first = json!([{"path": "a.txt", "kind": {"type": "add"}, "diff": "a\n"}]);
    let more = json!([{"path": "a.txt", "kind": {"type": "add"}, "diff": "a\n"}, {"path": "b.txt", "kind": {"type": "add"}, "diff": "b\n"}]);
    let late = json!([{"path": "c.txt", "kind": {"type": "add"}, "diff": "c\n"}]);
    let steps = json!([{"patch": {"changes": first, "itemId": "p1", "reason": "grow", "updates": [more], "updatesAfterAnswer": [late]}}]);
    let mut c = Client::start(&dir, Some(json!({"turns": [{"steps": steps}]})));
    c.initialize();
    let t = tid(&c.start_thread(&dir, params(MANUAL)));
    c.start_turn(&t, "go");
    let (before, req) = until_request(&mut c, "item/fileChange/requestApproval");
    let upd = of(&before, "item/fileChange/patchUpdated");
    assert_eq!(upd.len(), 1);
    assert_eq!(upd[0]["params"]["itemId"], "p1");
    assert_eq!(upd[0]["params"]["changes"], more);
    assert_eq!(req["params"]["reason"], "grow");
    c.answer(&req["id"], json!({"decision": "accept"}));
    let rest = c.turn_lines();
    let upd = of(&rest, "item/fileChange/patchUpdated");
    assert_eq!(upd.len(), 1);
    assert_eq!(upd[0]["params"]["changes"], late);
    let at = |m: &str| rest.iter().position(|l| l["method"] == m).unwrap();
    assert!(at("item/fileChange/patchUpdated") < at("item/completed"));
}
