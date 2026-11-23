//! `command/exec` (plan 7E Task 9S item 4, §3.5 item 8): what the capability probe's sandbox
//! proof sends. The proof's command (marked `fin-codex-sandbox-proof`, then its inside path, its
//! outside path and the endpoint `fin` would reach) is played, not run: its three checks follow
//! the request's `sandboxPolicy` and the script's `sandbox`, and the endpoint is connected for
//! real when the sandbox would let it through, so the probe's listener sees it.
//!
//! - `workspaceWrite`: (a) ok, (b) `EACCES`; `readOnly`: both `EROFS`; `dangerFullAccess`: both ok.
//! - A Unix socket is reached, unless the script says `blocksSocket` and the policy is not full
//!   access or a workspace sandbox whose `writableRoots` hold the socket's folder.
//! - Loopback TCP is refused (`EPERM`) whenever the policy's network is off.
//! - `sandbox: "unavailable"`: exit 1, nothing on stdout (the sandbox does not start).
//!
//! UNOBSERVED(7E Task 0): the real binary's error codes and its stderr when bwrap cannot start;
//! the fake encodes the most restrictive reading. Any other command is answered exit 0 with no
//! output (FAKE-ONLY: the tests only check that a session never sends `command/exec`).

use std::path::Path;

use serde_json::{Value, json};

use super::{Fake, Reply, rpc};
use crate::codex::script::SandboxProof;

const MARKER: &str = "fin-codex-sandbox-proof";

/// Connects to `endpoint` (`tcp:<host>:<port>` or a socket path): `"ok"` or an error code.
fn connect(endpoint: &str) -> String {
    let err = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::ConnectionRefused => "ECONNREFUSED".to_string(),
        std::io::ErrorKind::NotFound => "ENOENT".to_string(),
        std::io::ErrorKind::PermissionDenied => "EACCES".to_string(),
        _ => "error".to_string(),
    };
    if let Some(addr) = endpoint.strip_prefix("tcp:") {
        return match std::net::TcpStream::connect(addr) {
            Ok(_) => "ok".into(),
            Err(e) => err(e),
        };
    }
    #[cfg(unix)]
    {
        match std::os::unix::net::UnixStream::connect(endpoint) {
            Ok(_) => "ok".into(),
            Err(e) => err(e),
        }
    }
    #[cfg(not(unix))]
    {
        "EPERM".into()
    }
}

impl Fake {
    pub(super) fn command_exec(&mut self, p: &Value) -> Reply {
        let Some(argv) = p["command"].as_array() else {
            return Err(rpc("Invalid request: missing field `command`"));
        };
        let argv: Vec<&str> = argv.iter().filter_map(Value::as_str).collect();
        let proof = argv.len() == 6 && argv[2].contains(MARKER);
        if !proof {
            return Ok(json!({"exitCode": 0, "stdout": "", "stderr": ""}));
        }
        let sandbox = self.script.sandbox.unwrap_or(SandboxProof::Ok);
        if sandbox == SandboxProof::Unavailable {
            return Ok(
                json!({"exitCode": 1, "stdout": "", "stderr": "bwrap: setting up uid map: Permission denied\n"}),
            );
        }
        let (inside, outside, endpoint) = (argv[3], argv[4], argv[5]);
        let policy = &p["sandboxPolicy"];
        let kind = policy["type"].as_str().unwrap_or("readOnly");
        let full = kind == "dangerFullAccess";
        let network = full || policy["networkAccess"] == true;
        let (a, b) = match kind {
            "workspaceWrite" => ("ok", "EACCES"),
            "dangerFullAccess" => ("ok", "ok"),
            _ => ("EROFS", "EROFS"),
        };
        for (path, verdict) in [(inside, a), (outside, b)] {
            if verdict == "ok" {
                let _ = std::fs::write(path, "x");
            }
        }
        let c = if endpoint.starts_with("tcp:") {
            if network {
                connect(endpoint)
            } else {
                "EPERM".into()
            }
        } else {
            let folder = Path::new(endpoint)
                .parent()
                .map(|d| d.to_string_lossy().into_owned());
            let rooted = kind == "workspaceWrite"
                && policy["writableRoots"]
                    .as_array()
                    .is_some_and(|r| r.iter().any(|x| x.as_str() == folder.as_deref()));
            if sandbox == SandboxProof::BlocksSocket && !full && !rooted {
                "EPERM".into()
            } else {
                connect(endpoint)
            }
        };
        let line = json!({"started": true, "a": a, "b": b, "c": c});
        Ok(json!({"exitCode": 0, "stdout": format!("{line}\n"), "stderr": ""}))
    }
}
