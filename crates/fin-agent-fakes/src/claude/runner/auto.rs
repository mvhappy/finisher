//! Whether a call the model makes (a script `ask` step) is prompted, run or refused, decided the
//! way Claude Code 2.1.321 decides it (plan 2026-11-18-sub-project-7e-auto-modes §2.2), in order:
//!
//! 1. a settings `deny` rule naming the tool: refused, no prompt (`permission_denials`, an error
//!    `tool_result`); a path rule (`Read(//p/**)`, Finisher's frames and read denies) only for a
//!    call whose file (or, with none, the cwd) it matches, and a `Read` rule covers `Glob` and
//!    `Grep` too, as the CLI applies it;
//! 2. `blockWritesOutsideWorkingDirectories` and a write outside the cwd: refused before any
//!    prompt (`bash.rs`). TODO(7D Task 18): that it holds before the auto branch;
//! 3. a settings `ask` rule naming the tool: `can_use_tool` with `decision_reason_type: "rule"` in
//!    either mode, with no classifier (the `ask_rule` fallback, offsets 296440623, 296441794);
//! 4. **default mode:** `Read`, `Glob`, `Grep` inside the cwd run with no prompt; everything else,
//!    `Bash` included, prompts;
//! 5. **auto mode:** the read-only allowlist (`Read`, `Glob`, `Grep`, anywhere) and `Edit`/`Write`
//!    inside the cwd (the acceptEdits shortcut) run with no prompt and no classifier (offset
//!    312590752; TODO(7D Task 18): the full allowlist); every other call reads the script's
//!    **required** `classifier`: `allow` runs it, `block` writes `system/permission_denied`
//!    (offsets 303263878, 312668419), `ask` escalates with `can_use_tool` carrying
//!    `decision_reason_type`, `decision_reason` and `classifier_approvable` (312594700–312595190),
//!    `unavailable` denies ("Auto mode is unavailable: …", 296440000–296449000);
//! 6. after three consecutive blocks the next classifier call escalates (the denial limit,
//!    `maxConsecutive: 3`, offset 294634693);
//! 7. a slow classifier writes `system/permission_check_status` (offset 285821438).
//!
//! The mode is the init's (`effective_mode`): `--permission-mode auto` reports `auto` unless the
//! script's `autoMode` says it is unavailable at start or the circuit breaker drops it to
//! `default` after a turn (offset 296216175). `sandbox status` (2.1.322's hidden command, the
//! posture of `sandbox.enabled`) is answered here too.

use std::time::Duration;

use serde_json::{Value, json};

use super::Runner;
use super::lines::fresh_uuid;
use crate::claude::script::{Ask, AutoMode, Classifier, SandboxHost};
use crate::claude::settings::Settings;

/// The read-only tools 2.1.321 runs with no prompt (its safe allowlist, a subset).
const READ_ONLY: [&str; 3] = ["Read", "Glob", "Grep"];
/// The tools of the in-cwd acceptEdits shortcut.
const EDITS: [&str; 2] = ["Edit", "Write"];
/// Consecutive classifier blocks before the next call is asked of the host.
const MAX_CONSECUTIVE: u32 = 3;
/// The deny 2.1.321 writes when its classifier cannot run (text from offset 296440000).
const UNAVAILABLE: &str = "Auto mode is unavailable: its safety check does not run for this session, so this call is refused.";

/// What happens to one call before (or instead of) a prompt.
pub(super) enum Gate {
    /// Refused or blocked; its error result and denial are written.
    Refused,
    /// Runs with no prompt.
    Run,
    /// Asked of the host, with these extra `can_use_tool` fields.
    Prompt(Value),
}

/// The input field naming a tool's file or folder.
fn target(ask: &Ask) -> Option<&str> {
    ["file_path", "path", "notebook_path"]
        .iter()
        .find_map(|k| ask.input[*k].as_str())
}

/// Whether `rule` (`Tool` or `Tool(...)`) names `tool`.
fn names(rule: &str, tool: &str) -> bool {
    rule == tool
        || rule
            .strip_prefix(tool)
            .is_some_and(|rest| rest.starts_with('('))
}

/// A rule's glob over an absolute path: `**` any run, `*` any run within a segment, `?` one
/// character but `/`, `[c]` the one character `c` (the CLI's literal class); the rest literal,
/// ignoring ASCII case as the CLI's matcher does. Links are not resolved: the fake matches the
/// path as the call names it (the real CLI also folds macOS's data-volume firmlink).
fn glob(pat: &[u8], path: &[u8]) -> bool {
    match pat {
        [] => path.is_empty(),
        [b'*', b'*', rest @ ..] => (0..=path.len()).any(|i| glob(rest, &path[i..])),
        [b'*', rest @ ..] => (0..=path.len())
            .take_while(|&i| i == 0 || path[i - 1] != b'/')
            .any(|i| glob(rest, &path[i..])),
        [b'?', rest @ ..] => path.first().is_some_and(|&c| c != b'/') && glob(rest, &path[1..]),
        [b'[', c, b']', rest @ ..] => {
            path.first().is_some_and(|p| p.eq_ignore_ascii_case(c)) && glob(rest, &path[1..])
        }
        [c, rest @ ..] => {
            path.first().is_some_and(|p| p.eq_ignore_ascii_case(c)) && glob(rest, &path[1..])
        }
    }
}

/// A path as the CLI's rules spell it: on Windows `C:\\a\\b` is `/c/a/b`.
fn rule_form(p: &str) -> String {
    match p.as_bytes() {
        [d, b':', ..] if d.is_ascii_alphabetic() => format!(
            "/{}{}",
            (*d as char).to_ascii_lowercase(),
            p[2..].replace('\\', "/")
        ),
        _ => p.to_owned(),
    }
}

/// An absolute `Glob` pattern's literal root (its folder before the first wildcard): what it
/// searches when the call names no `path`.
fn glob_root(ask: &Ask) -> Option<String> {
    let pattern = ask.input["pattern"]
        .as_str()
        .filter(|p| ask.tool == "Glob" && p.starts_with('/'))?;
    let literal = &pattern[..pattern.find(['*', '?', '[', '{']).unwrap_or(pattern.len())];
    Some(match literal.rfind('/') {
        Some(0) => "/".to_owned(),
        Some(i) if literal.len() < pattern.len() => literal[..i].to_owned(),
        _ => literal.to_owned(),
    })
}

/// Whether `pat` matches `path` ignoring case (beyond ASCII too, as the CLI's matcher does).
fn matches(pat: &str, path: &str) -> bool {
    glob(
        pat.to_lowercase().as_bytes(),
        path.to_lowercase().as_bytes(),
    )
}

/// Whether a settings `deny` rule refuses this call (module docs, step 1).
fn denied(settings: &Settings, ask: &Ask) -> bool {
    let rules = settings
        .values
        .get("permissions")
        .map_or(&Value::Null, |p| &p["deny"])
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>())
        .unwrap_or_default();
    let file = std::env::current_dir().ok().map(|cwd| {
        match target(ask).map(str::to_owned).or_else(|| glob_root(ask)) {
            Some(f) => super::bash::normal(&cwd.join(f)),
            None => super::bash::normal(&cwd),
        }
    });
    rules.iter().any(|r| {
        let reads = r.starts_with("Read(") && READ_ONLY.contains(&ask.tool.as_str());
        if !names(r, &ask.tool) && !reads {
            return false;
        }
        let Some(spec) = r.split_once('(').and_then(|(_, s)| s.strip_suffix(')')) else {
            return true;
        };
        match (spec.strip_prefix("//"), &file) {
            (Some(p), Some(f)) => matches(&format!("/{p}"), &rule_form(&f.to_string_lossy())),
            (Some(_), None) => false,
            (None, _) => names(r, &ask.tool),
        }
    })
}

fn rule_names(settings: &Settings, list: &str, tool: &str) -> bool {
    settings
        .values
        .get("permissions")
        .map_or(&Value::Null, |p| &p[list])
        .as_array()
        .is_some_and(|a| a.iter().filter_map(Value::as_str).any(|r| names(r, tool)))
}

/// Whether the call's file is inside the cwd (lexically; a call naming none is).
fn inside_cwd(ask: &Ask) -> bool {
    let Ok(cwd) = std::env::current_dir() else {
        return false;
    };
    target(ask)
        .is_none_or(|f| super::bash::normal(&cwd.join(f)).starts_with(super::bash::normal(&cwd)))
}

impl Runner {
    /// The mode the init reports and calls are decided in (module docs).
    pub(super) fn effective_mode(&self) -> String {
        if self.mode != "auto" {
            return self.mode.clone();
        }
        match self.script.auto_mode {
            AutoMode::Available => self.mode.clone(),
            AutoMode::Unavailable => "default".into(),
            AutoMode::CircuitBreakAfterTurn(n) if self.turns_started > n => "default".into(),
            AutoMode::CircuitBreakAfterTurn(_) => self.mode.clone(),
        }
    }

    /// The decision for `ask` (module docs). Exits with a script error for a `Bash` step the
    /// instance's tool set lacks or an auto-mode call with no `classifier`.
    pub(super) fn gate(&mut self, ask: &Ask, tool_use_id: &str) -> Gate {
        if ask.tool == "Bash" && ask.bash && !self.init_tools().iter().any(|t| t == "Bash") {
            script_error("a Bash step, but --tools does not name Bash");
        }
        if denied(&self.settings, ask) {
            let text = format!(
                "Permission to use {} has been denied by a settings deny rule.",
                ask.tool
            );
            self.refuse(ask, tool_use_id, &text);
            return Gate::Refused;
        }
        if self.refuse_outside_write(ask, tool_use_id) {
            return Gate::Refused;
        }
        if rule_names(&self.settings, "ask", &ask.tool) {
            return Gate::Prompt(
                json!({"decision_reason_type": "rule", "decision_reason_rule_source": "flagSettings"}),
            );
        }
        let mode = self.effective_mode();
        if mode != "auto" {
            if READ_ONLY.contains(&ask.tool.as_str()) && inside_cwd(ask) {
                return Gate::Run;
            }
            return Gate::Prompt(json!({}));
        }
        if READ_ONLY.contains(&ask.tool.as_str())
            || (EDITS.contains(&ask.tool.as_str()) && inside_cwd(ask))
        {
            return Gate::Run;
        }
        if let Some(ms) = ask.slow_ms {
            self.check_status(tool_use_id, "checking");
            self.pause(Duration::from_millis(ms));
            self.check_status(tool_use_id, "done");
        }
        if self.blocks >= MAX_CONSECUTIVE {
            self.blocks = 0;
            // TODO(7D Task 18): the fallback's real `decision_reason_type`.
            return Gate::Prompt(
                json!({"decision_reason_type": "denialLimit", "decision_reason": "auto mode refused three calls in a row", "classifier_approvable": false}),
            );
        }
        let Some(verdict) = ask.classifier else {
            script_error(&format!(
                "an auto-mode call of {} without a classifier verdict",
                ask.tool
            ));
        };
        match verdict {
            Classifier::Allow => {
                self.blocks = 0;
                Gate::Run
            }
            Classifier::Block => {
                self.blocks += 1;
                let reason = ask
                    .reason
                    .clone()
                    .unwrap_or_else(|| "the classifier judged this call unsafe".into());
                self.permission_denied(ask, tool_use_id, "classifier", &reason);
                Gate::Refused
            }
            Classifier::Ask => Gate::Prompt(json!({
                // TODO(7D Task 18): the real `decision_reason_type` values of an escalation.
                "decision_reason_type": ask.reason_type.clone().unwrap_or_else(|| "classifier".into()),
                "decision_reason": ask.reason.clone().unwrap_or_else(|| "the classifier asks a person".into()),
                "decision_reason_code": "needs_review",
                "classifier_approvable": true,
            })),
            Classifier::Unavailable => {
                // TODO(7D Task 18): this deny's real `decision_reason_type`.
                self.permission_denied(ask, tool_use_id, "autoModeUnavailable", UNAVAILABLE);
                Gate::Refused
            }
        }
    }

    /// A call that runs with no prompt waits like a model call unless the step says otherwise.
    pub(super) fn run_unprompted(&mut self, ask: &Ask) {
        if !ask.commit_before_result_ack {
            self.pause(Duration::from_millis(100));
        }
    }

    /// `system/permission_denied` (a CLI-side refusal), its error `tool_result` and denial.
    fn permission_denied(&mut self, ask: &Ask, tool_use_id: &str, kind: &str, reason: &str) {
        let message = format!("Permission to use {} was denied: {reason}", ask.tool);
        self.emit(&json!({
            "type": "system", "subtype": "permission_denied", "session_id": self.session_id,
            "uuid": fresh_uuid(), "tool_name": ask.tool, "tool_use_id": tool_use_id,
            "decision_reason_type": kind, "decision_reason": reason,
            "decision_reason_code": "blocked", "message": message,
        }));
        self.refuse(ask, tool_use_id, &message);
    }

    fn refuse(&mut self, ask: &Ask, tool_use_id: &str, text: &str) {
        // Marked as not run, as the recorded CLI-side refusal is (2.1.321 s2a).
        let meta = json!([{"id": tool_use_id, "non_execution_kind": "permission-rule",
            "permission_decision": {"decision": "reject", "source": "config", "reason_type": "other"}}]);
        self.tool_result_meta(tool_use_id, text, true, Some(meta));
        self.deny(ask, tool_use_id);
        self.observed.push(
            "cliRefused",
            json!({"tool": ask.tool, "toolUseId": tool_use_id}),
        );
    }

    fn check_status(&self, tool_use_id: &str, status: &str) {
        self.emit(
            &json!({"type": "system", "subtype": "permission_check_status",
            "tool_use_id": tool_use_id, "status": status,
            "session_id": self.session_id, "uuid": fresh_uuid()}),
        );
    }
}

fn script_error(what: &str) -> ! {
    eprintln!("fake-claude: script error: {what}");
    std::process::exit(2);
}

/// `sandbox status`: the posture of `--settings`' `sandbox` keys as one JSON line, in the shape
/// 2.1.322 prints (`statusVersion: 3`; run unsigned on the Linux VM, 2026-11-19). TODO(7D Task
/// 18): whether 2.1.321 has the command and the same shape.
pub(super) fn sandbox_status(settings: &Settings, host: SandboxHost) -> Value {
    let sb = settings.values.get("sandbox").unwrap_or(&Value::Null);
    let wanted = sb["enabled"] == true;
    let missing = host == SandboxHost::MissingDeps;
    let reason = (wanted && missing).then_some(
        "sandbox is enabled but dependencies are missing: socat not installed · install missing tools (e.g. apt install bubblewrap socat) or see https://code.claude.com/docs/en/sandboxing",
    );
    let strict = sb["allowUnsandboxedCommands"] == false;
    let auto_allow = sb["autoAllowBashIfSandboxed"] != false;
    let source = |set: bool| if set { "policy" } else { "off" };
    json!({
        "statusVersion": 3, "available": false, "installed": false, "policyLocked": false,
        "reasons": ["Windows sandbox install is only available on native Windows."],
        "supported": true, "enabled": wanted && !missing, "enabledSource": source(wanted),
        "unavailableReason": reason, "strictMode": strict, "strictModeSource": source(strict),
        "filesystemPolicy": "strict", "autoAllowBashIfSandboxed": auto_allow,
        "autoAllowBashIfSandboxedSource": if sb["autoAllowBashIfSandboxed"].is_boolean() { "policy" } else { "default" },
    })
}

#[cfg(test)]
mod tests {
    use super::{glob, glob_root, matches, rule_form};

    #[test]
    fn path_rules_match_as_the_cli_spells_them() {
        let m = |p: &str, f: &str| glob(p.as_bytes(), f.as_bytes());
        assert!(m("/srv/data/**", "/srv/data/auth/local.key"));
        assert!(m("/srv/data", "/srv/data"));
        assert!(!m("/srv/data/**", "/srv/database/x"));
        assert!(!m("/srv/data", "/srv/data/x"));
        assert!(m("/p/workspace/**/*.png", "/p/workspace/S/a/b.png"));
        assert!(!m("/p/workspace/**/*.png", "/p/workspace/S/a/b.txt"));
        assert!(m("/u [(]x[)]/d/**", "/u (x)/d/f"));
        // Case is ignored, as the CLI's matcher ignores it.
        assert!(m("/Users/U/.SSH/**", "/users/u/.ssh/id"));
        assert!(matches("/Users/Ä/**", "/users/ä/x"));
        assert_eq!(rule_form(r"C:\Users\u\.ssh"), "/c/Users/u/.ssh");
        assert_eq!(rule_form("/home/u"), "/home/u");
    }

    #[test]
    fn an_absolute_glob_is_checked_at_its_root() {
        let ask = |pattern: &str| -> crate::claude::script::Ask {
            serde_json::from_value(
                serde_json::json!({ "tool": "Glob", "input": { "pattern": pattern } }),
            )
            .unwrap()
        };
        assert_eq!(
            glob_root(&ask("/Users/u/.ssh/*")).as_deref(),
            Some("/Users/u/.ssh")
        );
        assert_eq!(
            glob_root(&ask("/srv/data/**/*.key")).as_deref(),
            Some("/srv/data")
        );
        assert_eq!(glob_root(&ask("/etc/hosts")).as_deref(), Some("/etc/hosts"));
        assert_eq!(glob_root(&ask("/*")).as_deref(), Some("/"));
        assert_eq!(glob_root(&ask("src/**/*.rs")), None);
    }
}
