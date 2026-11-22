//! Codex's own commands (plan 7E Task 9S, §3.5 items 1–3, 5, 11): a `command` step plays one
//! `commandExecution` item through the thread's policy (`codex::policy`): it runs with no request
//! where the policy does not ask, else the guardian reviews it (`item/autoApprovalReview/*`,
//! auto mode) or the client is asked (`item/commandExecution/requestApproval`, manual mode).
//!
//! - **No shell** (`--disable shell_tool --disable unified_exec`): the model has no command tool,
//!   so the step is a script error (`scriptErrors`) and no item is written.
//! - **`run: true`** runs `sh -c <command>` in the cwd, in its own process group, with the
//!   thread's command environment: the user's shell rc exports (`$HOME/.bashrc`, `.zshrc`:
//!   `export K=V` lines only) when `shell_snapshot` is on, then `shell_environment_policy.set` on
//!   top (the most restrictive reading of their order: UNOBSERVED(7E Task 0)), and nothing else.
//!   Otherwise the step's `exit` and `output` are played.
//! - **An interrupt while it runs** (§3.5 item 7): the fake keeps reading its stdin while the
//!   child runs; `turn/interrupt` kills the child's process group and the turn ends interrupted
//!   with the item left open (UNOBSERVED(7E Task 0): what 0.167.0 writes for an interrupted
//!   command's item). The child's pid is recorded as `commandPids`.
//!
//! UNOBSERVED(7E Task 0): all of it signed in: the item's order against its review or request,
//! `commandActions`, and the guardian's notification fields beyond the schema's.

use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::{Map, Value, json};

use super::Fake;
use super::requests::Answer;
use super::turn::End;
use crate::codex::policy::{self, Route};
use crate::codex::script::{CommandStep, GuardianVerdict};
use crate::codex::threads;

/// The `export K=V` lines of the user's shell rc files (the fake's `shell_snapshot`).
fn rc_exports(home: &Path) -> Vec<(String, String)> {
    let mut out = vec![];
    for rc in [".bashrc", ".zshrc"] {
        let Ok(text) = std::fs::read_to_string(home.join(rc)) else {
            continue;
        };
        for line in text.lines() {
            let Some(rest) = line.trim().strip_prefix("export ") else {
                continue;
            };
            let Some((k, v)) = rest.split_once('=') else {
                continue;
            };
            let v = v.trim();
            let v = v
                .strip_prefix('"')
                .and_then(|x| x.strip_suffix('"'))
                .or_else(|| v.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))
                .unwrap_or(v);
            if !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                out.push((k.to_string(), v.to_string()));
            }
        }
    }
    out
}

impl Fake {
    /// The loaded thread's field (`approvalPolicy`, `sandboxMode`, `approvalsReviewer`, `cwd`).
    pub(super) fn thread_field(&self, thread: &str, key: &str) -> Value {
        self.loaded
            .get(thread)
            .map_or(Value::Null, |r| r[key].clone())
    }

    /// Who answers an action that `asks` on the playing thread (records a guardian fallback).
    pub(super) fn route_for(&mut self, asks: bool) -> Route {
        let (t, _) = self.ids();
        let reviewer = self.thread_field(&t, "approvalsReviewer");
        let r = policy::route(
            asks,
            reviewer.as_str().unwrap_or("user"),
            self.eff.feature("guardian_approval"),
        );
        if r == Route::UserFallback {
            self.obs.set("guardianFallback", json!(true));
        }
        r
    }

    /// The guardian's review of `action` for `target`: `item/autoApprovalReview/started` and
    /// `/completed`; `true` when it approved.
    pub(super) fn guardian_review(
        &mut self,
        target: &str,
        action: Value,
        verdict: GuardianVerdict,
    ) -> bool {
        let (t, u) = self.ids();
        self.next_call += 1;
        let review_id = format!("rev_{}", self.next_call);
        let started = threads::now_ms();
        self.notify(
            "item/autoApprovalReview/started",
            json!({"threadId": t, "turnId": u, "reviewId": review_id, "targetItemId": target,
                "startedAtMs": started, "action": action,
                "review": {"status": "inProgress", "riskLevel": null, "userAuthorization": null, "rationale": null}}),
        );
        let approved = verdict == GuardianVerdict::Approved;
        self.notify(
            "item/autoApprovalReview/completed",
            json!({"threadId": t, "turnId": u, "reviewId": review_id, "targetItemId": target,
                "startedAtMs": started, "completedAtMs": threads::now_ms(), "decisionSource": "agent",
                "action": action, "review": {"status": verdict.status(),
                "riskLevel": if approved { "low" } else { "high" }, "userAuthorization": "unknown",
                "rationale": if approved { "within the task" } else { "outside the task" }}}),
        );
        self.obs.push(
            "guardianReviews",
            json!({"target": target, "status": verdict.status()}),
        );
        approved
    }

    /// The command environment: rc exports (snapshot on), then `shell_environment_policy.set`.
    fn command_env(&self) -> Map<String, Value> {
        let mut env = Map::new();
        if self.eff.feature("shell_snapshot") {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default();
            for (k, v) in rc_exports(&home) {
                env.insert(k, json!(v));
            }
        }
        if let Some(set) = self.eff.config["shell_environment_policy"]["set"].as_object() {
            for (k, v) in set {
                env.insert(k.clone(), v.clone());
            }
        }
        env
    }

    /// Runs `sh -c command` for real: (exit code, output), or `None` when an interrupt killed it.
    fn run_child(&mut self, command: &str, cwd: &str) -> Option<(i32, String)> {
        let env = self.command_env();
        let mut cmd = std::process::Command::new("sh");
        cmd.arg("-c").arg(command).current_dir(cwd).env_clear();
        for (k, v) in &env {
            cmd.env(k, v.as_str().unwrap_or(""));
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        self.obs.push(
            "commandEnvs",
            json!({"command": command, "names": env.keys().collect::<Vec<_>>()}),
        );
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => return Some((127, format!("sh: {e}\n"))),
        };
        self.obs.push("commandPids", json!(child.id()));
        let read = |r: Option<Box<dyn std::io::Read + Send>>| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                if let Some(mut r) = r {
                    let _ = r.read_to_end(&mut buf);
                }
                buf
            })
        };
        let out = read(
            child
                .stdout
                .take()
                .map(|o| Box::new(o) as Box<dyn std::io::Read + Send>),
        );
        let err = read(
            child
                .stderr
                .take()
                .map(|o| Box::new(o) as Box<dyn std::io::Read + Send>),
        );
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let mut text =
                        String::from_utf8_lossy(&out.join().unwrap_or_default()).into_owned();
                    text.push_str(&String::from_utf8_lossy(&err.join().unwrap_or_default()));
                    return Some((status.code().unwrap_or(-1), text));
                }
                Ok(None) => {}
                Err(e) => return Some((127, format!("sh: {e}\n"))),
            }
            // Requests keep being answered while the command runs; an interrupt kills its group.
            self.pump(Some(std::time::Duration::from_millis(20)));
            if self.interrupted() {
                #[cfg(unix)]
                // SAFETY: a plain `kill(2)` of the child's own process group.
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                #[cfg(not(unix))]
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }

    pub(super) fn command(&mut self, c: &CommandStep) -> Option<End> {
        if !self.eff.feature("shell_tool") && !self.eff.feature("unified_exec") {
            self.obs.push(
                "scriptErrors",
                json!({"step": "command", "command": c.command,
                    "reason": "the model has no shell: shell_tool and unified_exec are disabled"}),
            );
            return None;
        }
        let (t, u) = self.ids();
        self.next_call += 1;
        let id = c
            .item_id
            .clone()
            .unwrap_or_else(|| format!("call_{}", self.next_call));
        let cwd = c.cwd.clone().unwrap_or_else(|| {
            self.thread_field(&t, "cwd")
                .as_str()
                .unwrap_or("")
                .to_string()
        });
        let began = Instant::now();
        let mut item = json!({"type": "commandExecution", "id": id, "command": c.command,
            "commandActions": [{"type": "unknown", "command": c.command}], "cwd": cwd,
            "processId": null, "source": "agent", "status": "inProgress", "aggregatedOutput": null,
            "exitCode": null, "durationMs": null});
        self.item_started(&item);
        let approval = self.thread_field(&t, "approvalPolicy");
        let sandbox = self.thread_field(&t, "sandboxMode");
        let asks =
            policy::command_asks(&approval, sandbox.as_str().unwrap_or("read-only"), c.needs);
        let mut cancel = false;
        let mut withdrawn = false;
        let run = match self.route_for(asks) {
            Route::Run => true,
            Route::Guardian => {
                let action =
                    json!({"type": "command", "command": c.command, "cwd": cwd, "source": "shell"});
                self.guardian_review(&id, action, c.guardian.unwrap_or_default())
            }
            Route::User | Route::UserFallback => {
                let req = self.server_request(
                    "item/commandExecution/requestApproval",
                    json!({"threadId": t, "turnId": u, "itemId": id, "startedAtMs": threads::now_ms(),
                        "approvalId": null, "command": c.command, "cwd": cwd, "reason": c.reason}),
                );
                match self.await_answer(
                    &req,
                    "item/commandExecution/requestApproval",
                    super::requests::approval_problem,
                ) {
                    Answer::Result(r) => {
                        let d = r["decision"].as_str().unwrap_or("decline");
                        cancel = d == "cancel";
                        d == "accept" || d == "acceptForSession"
                    }
                    Answer::Error => false,
                    Answer::Withdrawn => {
                        withdrawn = true;
                        false
                    }
                }
            }
        };
        if run {
            let (exit, output) = if c.run {
                match self.run_child(&c.command, &cwd) {
                    Some(r) => r,
                    None => return Some(End::Interrupted),
                }
            } else {
                (c.exit, c.output.concat())
            };
            let chunks: Vec<String> = if c.run {
                vec![output.clone()]
            } else {
                c.output.clone()
            };
            for delta in chunks.into_iter().filter(|d| !d.is_empty()) {
                self.notify(
                    "item/commandExecution/outputDelta",
                    json!({"threadId": t, "turnId": u, "itemId": id, "delta": delta}),
                );
            }
            self.stdin_writes(&id, c, &cwd);
            item["status"] = json!(if exit == 0 { "completed" } else { "failed" });
            item["exitCode"] = json!(exit);
            item["aggregatedOutput"] = json!(output);
        } else {
            item["status"] = json!("declined");
        }
        item["durationMs"] = json!(began.elapsed().as_millis() as i64);
        self.item_completed(item);
        if withdrawn || cancel {
            self.active.as_mut().expect("an active turn").interrupted = true;
            return Some(End::Interrupted);
        }
        None
    }

    /// The step's stdin writes (`StdinWrite`): asked first with `write_stdin_approval` on.
    fn stdin_writes(&mut self, id: &str, c: &CommandStep, cwd: &str) {
        let (t, u) = self.ids();
        for w in &c.writes {
            let allowed = if self.eff.feature("write_stdin_approval") {
                let req = self.server_request(
                    "item/commandExecution/requestApproval",
                    json!({"threadId": t, "turnId": u, "itemId": id, "startedAtMs": threads::now_ms(),
                        "approvalId": w.approval_id, "kind": "writeStdin", "command": c.command,
                        "cwd": cwd, "reason": null}),
                );
                match self.await_answer(
                    &req,
                    "item/commandExecution/requestApproval",
                    super::requests::approval_problem,
                ) {
                    Answer::Result(r) => r["decision"] == "accept",
                    _ => false,
                }
            } else {
                true
            };
            if allowed || w.write_anyway {
                self.notify(
                    "item/commandExecution/terminalInteraction",
                    json!({"threadId": t, "turnId": u, "itemId": id, "processId": "1", "stdin": w.stdin}),
                );
            }
        }
    }
}
