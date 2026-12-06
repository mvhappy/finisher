//! A scripted fake finisherd: it answers the handshake itself and every other request as a
//! test's script says, and records each request it is sent. For what a real server cannot be
//! made to do on cue (hold an answer, lose a job) and for checking what `fin` sends.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::{Run, fin_cmd, finish};

/// How the fake answers one request.
#[derive(Clone, Debug)]
pub enum Reply {
    Ok(Value),
    /// A `FinError` with `code` and `details`.
    Fail(String, Value),
    /// The reply after a pause.
    After(Duration, Box<Reply>),
    /// Never answered.
    Never,
}

impl Reply {
    pub fn fail(code: &str, details: Value) -> Reply {
        Reply::Fail(code.to_string(), details)
    }

    /// The success value this reply answers with, if it is a success.
    fn success(&self) -> Option<&Value> {
        match self {
            Reply::Ok(v) => Some(v),
            Reply::After(_, then) => then.success(),
            Reply::Fail(..) | Reply::Never => None,
        }
    }
}

type Script = dyn Fn(&str, &Value) -> Reply + Send + Sync;

/// Tags `fin` sends on its own account, left out of [`Scripted::requests`].
const OWN: &[&str] = &[
    "server.hello",
    "auth.prove",
    "cli.command",
    "diagnostics.record",
];

pub struct Scripted {
    _dir: tempfile::TempDir,
    pub socket: PathBuf,
    pub sd: PathBuf,
    /// A project folder (`finisher.project.json`) to run `fin` in.
    pub project: PathBuf,
    requests: Arc<Mutex<Vec<Value>>>,
    /// `{tag, payload, reply?}` of each request the script answered, `reply` its success.
    exchanges: Arc<Mutex<Vec<Value>>>,
}

/// An empty project at rev 1 as `snapshot.get` answers it.
pub fn empty_snapshot() -> Value {
    let rate: fin_core::Rational = "30".parse().unwrap();
    let project =
        fin_core::new_project("01fakeproject0000000000000".into(), "P".into(), rate).unwrap();
    json!({ "rev": 1, "project": project, "generation": { "incarnation": "g1", "n": 0 } })
}

/// The answers every project command needs first: `project.open` (the fake project's id),
/// `snapshot.get` ([`empty_snapshot`]) and `tx.get` (nothing under the key: `{kind: unseen}`, #571). `None` otherwise.
pub fn basics(tag: &str) -> Option<Reply> {
    match tag {
        "project.open" => Some(Reply::Ok(
            json!({ "projectId": "01fakeproject0000000000000", "rev": 1 }),
        )),
        "snapshot.get" => Some(Reply::Ok(empty_snapshot())),
        "tx.get" => Some(Reply::Ok(json!({ "kind": "unseen" }))),
        _ => None,
    }
}

fn exit(id: &Value, reply: &Reply) -> Option<Value> {
    match reply {
        Reply::Ok(v) => Some(
            json!({ "_tag": "Exit", "requestId": id, "exit": { "_tag": "Success", "value": v } }),
        ),
        Reply::Fail(code, details) => {
            let error = json!({ "_tag": "FinError", "code": code, "message": format!("scripted {code}"), "details": details, "fix": "scripted" });
            Some(
                json!({ "_tag": "Exit", "requestId": id, "exit": { "_tag": "Failure", "cause": [{ "_tag": "Fail", "error": error }] } }),
            )
        }
        Reply::After(pause, then) => {
            std::thread::sleep(*pause);
            exit(id, then)
        }
        Reply::Never => None,
    }
}

impl Scripted {
    pub fn start(script: impl Fn(&str, &Value) -> Reply + Send + Sync + 'static) -> Scripted {
        Scripted::start_with(&[], script)
    }

    /// [`Scripted::start`] whose `server.hello` announces `capabilities` (`tx.seenRev`, …).
    pub fn start_with(
        capabilities: &[&str],
        script: impl Fn(&str, &Value) -> Reply + Send + Sync + 'static,
    ) -> Scripted {
        let capabilities: Arc<Vec<String>> =
            Arc::new(capabilities.iter().map(|c| c.to_string()).collect());
        use interprocess::local_socket::prelude::*;
        use interprocess::local_socket::{GenericFilePath, ListenerOptions};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let socket = super::fake_endpoint(&root, "scripted.sock");
        let sd = root.join("sd");
        let key = super::auth::give_key(&sd);
        let project = root.join("film");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("finisher.project.json"), "{}").unwrap();
        let name = socket.as_path().to_fs_name::<GenericFilePath>().unwrap();
        let listener = ListenerOptions::new().name(name).create_sync().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let exchanges = Arc::new(Mutex::new(Vec::new()));
        let script: Arc<Script> = Arc::new(script);
        let seen = requests.clone();
        let answered = exchanges.clone();
        std::thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                let (key, seen, script) = (key.clone(), seen.clone(), script.clone());
                let answered = answered.clone();
                let capabilities = capabilities.clone();
                std::thread::spawn(move || {
                    let mut io = BufReader::new(conn);
                    let mut line = String::new();
                    while io.read_line(&mut line).map(|n| n > 0).unwrap_or(false) {
                        let frame: Value =
                            serde_json::from_str(line.trim_end()).unwrap_or_default();
                        line.clear();
                        if frame["_tag"] != "Request" {
                            continue;
                        }
                        let caps: Vec<&str> = capabilities.iter().map(String::as_str).collect();
                        let hello = super::auth::handshake_answer_with(&frame, &key, &caps);
                        let answer = hello.or_else(|| {
                            let tag = frame["tag"].as_str().unwrap_or("");
                            seen.lock().unwrap().push(frame.clone());
                            let reply = if OWN.contains(&tag) {
                                Reply::Ok(json!({}))
                            } else {
                                let reply = script(tag, &frame["payload"]);
                                let mut exchange =
                                    json!({ "tag": tag, "payload": frame["payload"] });
                                if let Some(v) = reply.success() {
                                    exchange["reply"] = v.clone();
                                }
                                answered.lock().unwrap().push(exchange);
                                reply
                            };
                            exit(&frame["id"], &reply)
                        });
                        if let Some(a) = answer
                            && io.get_mut().write_all(format!("{a}\n").as_bytes()).is_err()
                        {
                            return;
                        }
                    }
                });
            }
        });
        Scripted {
            _dir: dir,
            socket,
            sd,
            project,
            requests,
            exchanges,
        }
    }

    /// `fin args` in the project folder, connected to this fake.
    pub fn cmd(&self, args: &[&str]) -> Command {
        let mut cmd = fin_cmd(&self.sd, &self.project, args);
        cmd.env("FIN_SERVER", &self.socket);
        cmd
    }

    pub fn run(&self, args: &[&str]) -> Run {
        finish(args, self.cmd(args).output().unwrap())
    }

    /// The requests sent so far (`{tag, payload, …}` frames), `fin`'s own left out.
    pub fn requests(&self) -> Vec<Value> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|f| !OWN.contains(&f["tag"].as_str().unwrap_or("")))
            .cloned()
            .collect()
    }

    /// The tags of [`Scripted::requests`].
    pub fn tags(&self) -> Vec<String> {
        self.requests()
            .iter()
            .filter_map(|f| f["tag"].as_str().map(str::to_string))
            .collect()
    }

    /// `{tag, payload, reply?}` of each request the script answered so far, `fin`'s own left
    /// out; `reply` is the success it answered with (absent for a failure or no answer).
    pub fn exchanges(&self) -> Vec<Value> {
        self.exchanges.lock().unwrap().clone()
    }

    pub fn clear(&self) {
        self.requests.lock().unwrap().clear();
        self.exchanges.lock().unwrap().clear();
    }
}

/// What is wrong with `exchanges` (as [`Scripted::exchanges`] records them) under the contract:
/// each request decoded as finisherd decodes it and each success as `fin`'s client does, by the
/// contract's own codecs (`support/rpc_contract.mjs`), no key beyond the contract's admitted.
/// Needs Node and `pnpm install`: `Err` says what is missing, for [`super::skip_or_fail`].
pub fn contract_problems(exchanges: &[Value]) -> Result<Vec<String>, String> {
    let root = super::repo_root();
    if !root.join("packages/contracts/node_modules").is_dir() {
        return Err("packages/contracts/node_modules is missing (run `pnpm install`)".into());
    }
    let script = root.join("crates/fin/tests/support/rpc_contract.mjs");
    let mut child = Command::new("node")
        .arg(&script)
        .arg(&root)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("`node` cannot run: {e}"))?;
    let input = serde_json::to_vec(exchanges).unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let out = child.wait_with_output().unwrap();
    writer.join().unwrap().unwrap();
    assert!(
        out.status.success(),
        "rpc_contract.mjs failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(serde_json::from_slice(&out.stdout).unwrap())
}
