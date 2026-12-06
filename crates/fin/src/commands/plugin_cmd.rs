//! `fin @<publisher>/<name> <command> --<arg> <value>…`, `fin help @<id>` and `fin plugin
//! commands [<id>]` (sp8b Task 10, spec §3.8). A plugin command's registry name is
//! `plugin:<id>/<command>`, the name 7B's command rules match and `commandOf` returns for
//! `plugin.command.run`.
//!
//! The command list comes from `plugin.commands` and is cached per server under the client's
//! cache directory, rewritten only when its `digest` changes. A run maps its command line with
//! the cached schema (`plugin_args`) and asks the server again only when the cache does not know
//! the command, the command line does not fit it, or the server refuses the name or arguments
//! (`PLUGIN_NOT_FOUND`, `PLUGIN_COMMAND_ARGS`: nothing ran) while the list has changed. Help is
//! asked of the server and falls back to the cache when the server is not reachable
//! (`source: cache`). The cache only shapes the command line and help: the server checks every
//! name and argument itself.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use fin_core::CoreError;
use fin_plugin_api::protocol::rpc::{
    CommandOutcome, PluginCommandInfo, PluginCommandList, PluginCommandRunRequest,
    PluginCommandRunResult,
};
use serde_json::{Value, json};

use super::plugin_args::{map_args, usage_args};
use super::{Globals, target_branch};
use crate::backend::Backend;
use crate::output::{internal, usage};

/// Overrides the client's cache directory.
pub const CACHE_ENV: &str = "FIN_CACHE_DIR";

/// `fin [globals] @<id> [<command> [args…]]`, split from fin's own flags.
///
/// fin's global flags `--project`, `--branch` and `--dry-run` are fin's wherever they stand, as
/// for every fin command (clap's `global` flags); a plugin property spelled like one of them
/// (or `--help`) is passed in `--args-json` (`plugin_args::RESERVED`, shown so by its usage
/// line). `--idem-key`, `--timeline` and `--seen-rev` are refused: a run is never retried, acts
/// on no timeline of fin's choosing and is judged from the person's last read (arch D41). `--help`/`-h` after the id is `fin help @<id>`. Any other flag
/// between the id and the command word is refused: a command's flags follow it.
#[derive(Debug, PartialEq)]
pub struct Invocation {
    pub project: Option<PathBuf>,
    pub branch: Option<String>,
    pub dry_run: bool,
    pub id: String,
    pub command: Option<String>,
    pub args: Vec<String>,
    /// `--help` or `-h` after the id.
    pub help: bool,
}

/// The invocation when the first word after fin's global flags is `@…`; `None` for every other
/// command line (clap parses those).
pub fn split(args: &[OsString]) -> Option<Result<Invocation, CoreError>> {
    let words: Vec<String> = args
        .iter()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let mut inv = Invocation {
        project: None,
        branch: None,
        dry_run: false,
        id: String::new(),
        command: None,
        args: Vec::new(),
        help: false,
    };
    let mut i = 0;
    let mut seen_id = false;
    let mut refused: Option<String> = None;
    let mut misplaced: Option<String> = None;
    while i < words.len() {
        let w = &words[i];
        i += 1;
        let (flag, inline) = match w.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v.to_string())),
            _ => (w.as_str(), None),
        };
        let mut value = || match inline.clone() {
            Some(v) => Some(v),
            None => {
                let v = words.get(i).cloned();
                i += 1;
                v
            }
        };
        match flag {
            "--dry-run" if inline.is_none() => inv.dry_run = true,
            "--project" => match value() {
                Some(v) => inv.project = Some(PathBuf::from(v)),
                None => return seen_id.then(|| Err(needs(flag))),
            },
            "--branch" => match value() {
                Some(v) => inv.branch = Some(v),
                None => return seen_id.then(|| Err(needs(flag))),
            },
            "--idem-key" | "--timeline" | "--seen-rev" => {
                value();
                refused.get_or_insert_with(|| flag.to_string());
            }
            // Help right after the id or as the command's first word; later it is a value.
            "--help" | "-h" if seen_id && inline.is_none() && inv.args.is_empty() => {
                inv.help = true;
            }
            _ if !seen_id => {
                if !w.starts_with('@') {
                    return None;
                }
                inv.id = w.clone();
                seen_id = true;
            }
            _ if inv.command.is_none() && w.starts_with('-') => {
                misplaced.get_or_insert_with(|| w.clone());
            }
            _ if inv.command.is_none() => inv.command = Some(w.clone()),
            _ => inv.args.push(w.clone()),
        }
    }
    if !seen_id {
        return None;
    }
    if let Some(flag) = refused {
        return Some(Err(usage(
            format!("plugin commands take no {flag}"),
            json!({ "flag": flag }),
            "leave it out: a plugin command run is never retried, names no timeline and is judged \
             from your last read (fin view)",
        )));
    }
    if let Some(flag) = misplaced.filter(|_| !inv.help) {
        return Some(Err(usage(
            format!("{flag} comes before the command word: a plugin command's flags follow it"),
            json!({ "flag": flag, "id": inv.id }),
            format!(
                "write fin {} <command> {flag} …; fin help {} lists its commands",
                inv.id, inv.id
            ),
        )));
    }
    Some(Ok(inv))
}

fn needs(flag: &str) -> CoreError {
    usage(
        format!("{flag} needs a value"),
        json!({ "flag": flag }),
        "run fin for the global flags",
    )
}

/// The registry name of a command.
pub fn name_of(id: &str, command: &str) -> String {
    format!("plugin:{id}/{command}")
}

/// The id part of `<id>@<version>`.
fn id_of(plugin: &str) -> &str {
    match plugin.get(1..).and_then(|r| r.rfind('@')) {
        Some(at) => &plugin[..at + 1],
        None => plugin,
    }
}

/// The client's cache directory: `FIN_CACHE_DIR`, else macOS `~/Library/Caches/Finisher`,
/// Windows `%LOCALAPPDATA%\Finisher\cache`, else `${XDG_CACHE_HOME:-~/.cache}/finisher`.
fn cache_root() -> Option<PathBuf> {
    let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty());
    if let Some(dir) = var(CACHE_ENV) {
        return Some(PathBuf::from(dir));
    }
    let home = crate::paths::home();
    if cfg!(target_os = "macos") {
        home.map(|h| h.join("Library/Caches/Finisher"))
    } else if cfg!(windows) {
        var("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|d| d.join("Finisher").join("cache"))
    } else {
        var("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| home.map(|h| h.join(".cache")))
            .map(|d| d.join("finisher"))
    }
}

/// The cache file of this server, as this client reaches it: keyed by `FIN_SERVER` (else the
/// server data directory) and the credential file, so a person's list and an agent's never mix.
pub fn cache_file() -> Option<PathBuf> {
    let server = match std::env::var_os("FIN_SERVER").filter(|v| !v.is_empty()) {
        Some(s) => format!("server:{}", s.to_string_lossy()),
        None => format!("data:{}", crate::endpoint::server_data()?.display()),
    };
    let credential = std::env::var_os(crate::auth::CREDENTIAL_ENV).unwrap_or_default();
    let key = format!("{server}\0{}", credential.to_string_lossy());
    let hex = blake3::hash(key.as_bytes()).to_hex();
    Some(
        cache_root()?
            .join("plugin-commands")
            .join(format!("{}.json", &hex[..32])),
    )
}

fn read_cache(file: &Path) -> Option<PluginCommandList> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// Writes the list unless the cache holds the same digest; a cache that cannot be written is
/// left as it is (a sandboxed agent may not write there).
fn write_cache(file: &Path, list: &PluginCommandList) {
    if read_cache(file).is_some_and(|c| c.digest == list.digest) {
        return;
    }
    let Some(dir) = file.parent() else { return };
    let tmp = dir.join(format!(".{}.tmp", std::process::id()));
    let ok = std::fs::create_dir_all(dir).is_ok()
        && serde_json::to_vec(list).is_ok_and(|b| std::fs::write(&tmp, b).is_ok())
        && std::fs::rename(&tmp, file).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// `plugin.commands`, cached.
pub(super) fn fetch(backend: &dyn Backend) -> Result<PluginCommandList, CoreError> {
    let value = backend.server_call("plugin.commands", json!({}))?;
    let list: PluginCommandList = serde_json::from_value(value.clone())
        .map_err(|e| crate::error_bounds::undecodable("plugin.commands", e, &value))?;
    if let Some(file) = cache_file() {
        write_cache(&file, &list);
    }
    Ok(list)
}

fn entry(c: &PluginCommandInfo) -> Value {
    let id = id_of(&c.plugin);
    let args = usage_args(c.args.as_value());
    let line = if args.is_empty() {
        format!("fin {id} {}", c.command)
    } else {
        format!("fin {id} {} {args}", c.command)
    };
    // `plugin` is the bare id, as the answer's own `plugin` and every other output name a
    // plugin; its version is `version` (#571 item 28).
    let version = c.plugin.get(id.len() + 1..).unwrap_or_default();
    json!({
        "name": c.name, "plugin": id, "version": version, "command": c.command, "synopsis": line,
        "title": c.title, "writes": c.writes, "timeoutS": c.timeout_s, "args": c.args,
    })
}

fn not_found(id: &str, command: Option<&str>, list: &PluginCommandList) -> CoreError {
    let of_plugin: Vec<&str> = list
        .commands
        .iter()
        .filter(|c| id_of(&c.plugin) == id)
        .map(|c| c.command.as_str())
        .collect();
    let (message, available) = match command {
        Some(cmd) if !of_plugin.is_empty() => {
            (format!("{id} has no command {cmd:?}"), json!(of_plugin))
        }
        _ => {
            let mut ids: Vec<&str> = list.commands.iter().map(|c| id_of(&c.plugin)).collect();
            ids.sort_unstable();
            ids.dedup();
            (
                format!("no enabled plugin {id} serves commands"),
                json!(ids),
            )
        }
    };
    let mut details = json!({ "id": id, "available": available });
    if let Some(cmd) = command {
        details["name"] = json!(name_of(id, cmd));
    }
    CoreError::new("PLUGIN_NOT_FOUND", message)
        .with_details(details)
        .with_fix("run fin plugin commands for every command you can run")
}

/// `fin plugin commands [<id>]` and `fin help @<id>`: `{digest, source, commands}`, each with
/// its `usage` line. Offline, the cached list (`source: cache`).
pub fn list(backend: &dyn Backend, id: Option<&str>) -> Result<Value, CoreError> {
    let (list, source) = match fetch(backend) {
        Ok(l) => (l, "server"),
        Err(e) if matches!(e.code.as_str(), "SERVER_UNAVAILABLE" | "SERVER_TIMEOUT") => {
            match cache_file().as_deref().and_then(read_cache) {
                Some(l) => (l, "cache"),
                None => return Err(e),
            }
        }
        Err(e) => return Err(e),
    };
    let chosen: Vec<Value> = list
        .commands
        .iter()
        .filter(|c| id.is_none_or(|i| id_of(&c.plugin) == i))
        .map(entry)
        .collect();
    if let Some(i) = id
        && chosen.is_empty()
    {
        return Err(not_found(i, None, &list));
    }
    let mut doc = json!({ "digest": list.digest, "source": source, "commands": chosen });
    if let Some(i) = id {
        doc["plugin"] = json!(i);
    }
    Ok(doc)
}

/// The command `name` spells in `list`: by its name or one of its old names (#727: the server
/// runs a live one with a `deprecated` notice and answers `COMMAND_RETIRED` for a retired one).
fn info_of<'a>(list: &'a PluginCommandList, name: &str) -> Option<&'a PluginCommandInfo> {
    list.commands.iter().find(|c| {
        // `plugin:<id>/`: the name less its command.
        let prefix = c.name.strip_suffix(c.command.as_str()).unwrap_or_default();
        c.name == name
            || name
                .strip_prefix(prefix)
                .is_some_and(|n| c.aliases.iter().any(|a| a.name == n))
    })
}

/// The command and its mapped arguments from `list`, or why not.
fn resolve(list: &PluginCommandList, inv: &Invocation, command: &str) -> Result<Value, CoreError> {
    let name = name_of(&inv.id, command);
    let Some(c) = info_of(list, &name) else {
        return Err(not_found(&inv.id, Some(command), list));
    };
    map_args(&name, c.args.as_value(), &inv.args)
}

/// How long fin waits for a run beyond the command's own timeout (the server cancels the job
/// at that timeout, counted from its submit).
pub(super) const RUN_SLACK_S: u64 = 15;

/// A run's failure, and whether its request was sent: a connection that never opened (or never
/// proved itself) ran nothing, whatever the code says.
pub(super) struct RunFailure {
    /// Boxed: a `CoreError` and the flag beside it pass clippy's `result_large_err` size.
    pub(super) error: Box<CoreError>,
    pub(super) sent: bool,
}

/// `plugin.command.run` on a connection of its own that waits `wait`, outside the run's overall
/// deadline (as `fin wait`): an ordinary call gives up after 30 s, a command may take 60.
fn long_call(backend: &dyn Backend, payload: Value, wait: Duration) -> Result<Value, RunFailure> {
    long_call_of(backend, "plugin.command.run", payload, wait)
}

/// [`long_call`] of any run RPC (`plugin.file.run`, whose file command may take an hour).
pub(super) fn long_call_of(
    backend: &dyn Backend,
    method: &str,
    payload: Value,
    wait: Duration,
) -> Result<Value, RunFailure> {
    let sent = |error| RunFailure {
        error: Box::new(error),
        sent: true,
    };
    let unsent = |error| RunFailure {
        error: Box::new(error),
        sent: false,
    };
    if backend.dry_run_only() {
        return backend.server_call(method, payload).map_err(sent);
    }
    let endpoint = crate::endpoint::resolve().map_err(unsent)?;
    crate::client::Client::connect(&endpoint, wait)
        .map_err(unsent)?
        .without_deadline()
        .call(method, payload)
        .map_err(sent)
}

/// What fin answers when the run's answer was lost: a writing run whose request was sent may
/// have committed.
pub(super) fn lost(failure: RunFailure, name: &str, writes: bool, dry_run: bool) -> CoreError {
    let RunFailure { error, sent } = failure;
    let mut e = *error;
    if !sent || !writes || dry_run || !crate::client::IN_FLIGHT_CODES.contains(&e.code.as_str()) {
        return crate::seen::write::plugin_refused(e);
    }
    if let Some(map) = e.details.as_object_mut() {
        map.insert("name".into(), json!(name));
        map.insert("mayHaveRun".into(), json!(true));
    }
    if e.code == "SERVER_UNAVAILABLE" {
        e.message =
            "the connection to the Finisher server was lost before the command answered".into();
    }
    e.with_fix(format!(
        "{name} may have run and committed: check fin view (or fin branch ls for the head) on the branch before running it again"
    ))
}

/// A run's answer: `conflict` is fin's `CONFLICT` (exit 4) as for every write; anything else as
/// the server sent it (decoded when it can be: an answer after a commit is never thrown away).
fn answer(v: Value, name: &str) -> Result<Value, CoreError> {
    let Ok(result) = serde_json::from_value::<PluginCommandRunResult>(v.clone()) else {
        return Ok(v);
    };
    if result.outcome == CommandOutcome::Conflict {
        // The store's `CONFLICT` details (a refusal by `seenRev` names who changed what, D41).
        let mut details = result
            .details
            .clone()
            .filter(Value::is_object)
            .unwrap_or(json!({}));
        details["name"] = json!(name);
        (details["rev"], details["ops"]) = (json!(result.rev), json!(result.ops));
        let e = CoreError::new(
            "CONFLICT",
            format!("{name}'s change conflicts with a commit made since: nothing was committed"),
        );
        let e = e.with_details(details);
        let fix = "run the command again: it starts from the branch's head";
        return Err(crate::seen::write::plugin_refused(e.with_fix(fix)));
    }
    Ok(serde_json::to_value(result).unwrap_or(v))
}

/// `fin @<id> <command> …`: `plugin.command.run` on the project and branch, its result as the
/// server answers it. `fin @<id>` alone (or with `--help`) lists the plugin's commands.
pub fn run(backend: &dyn Backend, inv: &Invocation) -> Result<Value, CoreError> {
    let command = match inv.command.as_deref() {
        Some(c) if !inv.help => c,
        _ => return list(backend, Some(&inv.id)),
    };
    let name = name_of(&inv.id, command);
    let cached = cache_file().as_deref().and_then(read_cache);
    let (mut list, mut fresh) = match cached {
        Some(l) => (l, false),
        None => (fetch(backend)?, true),
    };
    let mut args = match resolve(&list, inv, command) {
        Ok(a) => a,
        Err(_) if !fresh => {
            list = fetch(backend)?;
            fresh = true;
            resolve(&list, inv, command)?
        }
        Err(e) => return Err(e),
    };
    let project_id = backend.project_id()?;
    let globals = Globals {
        project: inv.project.clone(),
        idem_key: None,
        dry_run: inv.dry_run,
        branch: inv.branch.clone(),
        timeline: None,
    };
    let branch = target_branch(backend, &globals)?;
    // A writing command's `seenRev` and generation, asked once (a read-only one commits none).
    let mut seen = None;
    loop {
        let info = info_of(&list, &name);
        let writes = info.is_none_or(|c| c.writes);
        if writes && seen.is_none() {
            seen = Some(crate::seen::write::for_plugin(backend, &branch)?);
        }
        let (seen_rev, seen_generation) = seen.clone().filter(|_| writes).unwrap_or_default();
        let timeout_s = info.map_or(60, |c| u64::from(c.timeout_s));
        let req = PluginCommandRunRequest {
            project_id: project_id.clone(),
            branch: Some(branch.clone()),
            name: name.clone(),
            args: args.clone(),
            dry_run: inv.dry_run.then_some(true),
            seen_rev,
            seen_generation,
            client_context: None,
        };
        let payload = serde_json::to_value(&req)
            .map_err(|e| internal(format!("cannot encode the run: {e}"), json!({})))?;
        // The command may take its whole timeout: a connection of its own, waiting that long.
        let wait = Duration::from_secs(timeout_s + RUN_SLACK_S);
        match long_call(backend, payload, wait) {
            Ok(v) => return answer(v, &name),
            // Nothing ran: a stale cache may have mapped the line; ask again once.
            Err(f)
                if !fresh
                    && matches!(
                        f.error.code.as_str(),
                        "PLUGIN_NOT_FOUND" | "PLUGIN_COMMAND_ARGS"
                    ) =>
            {
                let before = list.digest.clone();
                list = fetch(backend)?;
                fresh = true;
                if list.digest == before {
                    return Err(*f.error);
                }
                args = resolve(&list, inv, command)?;
            }
            Err(f) => return Err(lost(f, &name, writes, inv.dry_run)),
        }
    }
}

#[cfg(test)]
#[path = "plugin_cmd_tests.rs"]
mod tests;
