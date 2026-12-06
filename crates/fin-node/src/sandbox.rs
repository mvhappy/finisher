//! `sandboxStatus()` (plan 7C Task 3): every sandbox profile's status on this host, as
//! `fin_sandbox::SandboxStatus` JSON. The one status source `finisherd` reads
//! (`apps/finisherd/src/sandbox/status.ts`); `FIN_TEST_SANDBOX_STATUS` stubs it in test-hooks
//! builds.

// napi registers the export; a `cargo test` build has no caller.
#![cfg_attr(test, allow(dead_code))]

use napi::bindgen_prelude::*;
use napi_derive::napi;

/// Every profile's sandbox status (`SandboxStatus` JSON). Cheap: one Landlock version query.
#[napi]
pub fn sandbox_status() -> Result<String> {
    crate::encode(&fin_sandbox::status::all())
}

/// The session's git configuration text (`data/linux/git-config`, plan 7C Task 11):
/// `finisherd` writes it to `<session>/git/config`, which `GIT_CONFIG_GLOBAL` names.
#[napi]
pub fn sandbox_session_git_config() -> String {
    fin_sandbox::data::session_git_config().to_owned()
}

/// The base toolchain read list of this OS (`data/<os>/toolchain-base.txt`): on Linux and
/// macOS each entry's links resolved, missing and nested entries dropped (the form a policy
/// takes); on Windows `%SystemRoot%` and `%ProgramFiles%` expanded from the environment and
/// missing entries dropped (Task 10 review B1: the broker refuses a path that is not absolute).
#[napi]
pub fn sandbox_toolchain_base() -> Vec<String> {
    let os = fin_sandbox::Os::current();
    #[cfg(unix)]
    let list: Vec<String> = fin_sandbox::data::toolchain_base_resolved(os)
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    #[cfg(not(unix))]
    let list: Vec<String> = {
        let _ = os;
        fin_sandbox::data::toolchain_base_present()
    };
    list
}

/// The OS name `os` (`"linux"`, `"macos"`, `"windows"`; Node's `"darwin"`/`"win32"` too),
/// refused unless it is this host's: the deny list is checked against this host's file system.
fn host_os(os: &str) -> Result<fin_sandbox::Os> {
    let named = match os {
        "linux" => fin_sandbox::Os::Linux,
        "macos" | "darwin" => fin_sandbox::Os::Macos,
        "windows" | "win32" => fin_sandbox::Os::Windows,
        other => {
            return Err(Error::new(
                Status::InvalidArg,
                format!("no sandbox profile for the OS {other:?}"),
            ));
        }
    };
    if named != fin_sandbox::Os::current() {
        return Err(Error::new(
            Status::InvalidArg,
            format!("the deny list of {os:?} is not this host's"),
        ));
    }
    Ok(named)
}

fn agent_input(input: &str) -> Result<fin_sandbox::AgentInput> {
    serde_json::from_str(input)
        .map_err(|e| Error::new(Status::InvalidArg, format!("not an agent input: {e}")))
}

/// The `agent` profile's deny-read list for the session input `input` (`AgentInput` JSON) on this
/// host's `os`, before a CLI process's own home is lifted (`fin_sandbox::profile::agent_deny_read`).
/// Finisher's guard refuses exactly this list while a session is unconfined (owner decision
/// 2026-11-15), so the two cannot drift. Refused (`InvalidArg`): another OS, an input that does not
/// parse, a path this host cannot name (relative, another OS's) or a deny that cannot be resolved.
#[napi]
pub fn sandbox_agent_deny_read(os: String, input: String) -> Result<Vec<String>> {
    let os = host_os(&os)?;
    Ok(
        fin_sandbox::profile::agent_deny_read(os, &agent_input(&input)?)
            .map_err(|e| Error::new(Status::InvalidArg, e.to_string()))?
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
    )
}

#[derive(serde::Serialize)]
struct DenyEntry {
    path: String,
    source: fin_sandbox::profile::DenySource,
}

/// [`sandbox_agent_deny_read`] with each path's kind of entry, as JSON
/// `[{path, source}]` (`fin_sandbox::profile::agent_deny_entries`): the unconfined guard leaves
/// the CLI-home rule only the `cliHome` entries in the CLI's own home. Refused as that is.
#[napi]
pub fn sandbox_agent_deny_entries(os: String, input: String) -> Result<String> {
    let os = host_os(&os)?;
    let entries: Vec<DenyEntry> =
        fin_sandbox::profile::agent_deny_entries(os, &agent_input(&input)?)
            .map_err(|e| Error::new(Status::InvalidArg, e.to_string()))?
            .into_iter()
            .map(|(p, source)| DenyEntry {
                path: p.to_string_lossy().into_owned(),
                source,
            })
            .collect();
    crate::encode(&entries)
}

/// `test-hooks` builds only: another OS's deny entries as written, nothing checked or resolved
/// (a Windows list on a POSIX host), as JSON `[{path, source}]`, for tests that stub that OS.
#[cfg(feature = "test-hooks")]
#[napi]
pub fn sandbox_agent_deny_entries_as_written_for_test(os: String, input: String) -> Result<String> {
    let os = match os.as_str() {
        "linux" => fin_sandbox::Os::Linux,
        "macos" | "darwin" => fin_sandbox::Os::Macos,
        "windows" | "win32" => fin_sandbox::Os::Windows,
        other => return Err(Error::new(Status::InvalidArg, format!("no OS {other:?}"))),
    };
    let entries: Vec<DenyEntry> =
        fin_sandbox::profile::agent_deny_entries_as_written(os, &agent_input(&input)?)
            .into_iter()
            .map(|(p, source)| DenyEntry {
                path: p.to_string_lossy().into_owned(),
                source,
            })
            .collect();
    crate::encode(&entries)
}

/// The read roots the user's own toolchains add to the session input `input` (`AgentInput`
/// JSON) on this OS, from the login `PATH` entries `path` and the home list (owner answer O11,
/// `fin_sandbox::profile::user_toolchains`): links resolved, missing ones dropped, never the
/// home, the project or a denied path. Empty off Linux. An input that does not parse is refused.
#[napi]
pub fn sandbox_user_toolchains(input: String, path: Vec<String>) -> Result<Vec<String>> {
    let input: fin_sandbox::AgentInput = serde_json::from_str(&input)
        .map_err(|e| Error::new(Status::InvalidArg, format!("not an agent input: {e}")))?;
    Ok(
        fin_sandbox::profile::user_toolchains(fin_sandbox::Os::current(), &input, &path)
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
    )
}

/// Checks an `agent` profile input (`AgentInput` JSON) the way the launcher will: `null` when
/// `fin_sandbox::profile::agent` builds a policy from it, else the reason it does not. So a
/// session whose input is wrong fails when its sandbox opens, not at each process it starts.
#[napi]
pub fn sandbox_agent_check(input: String) -> Option<String> {
    match serde_json::from_str::<fin_sandbox::AgentInput>(&input) {
        Err(e) => Some(format!("the agent input does not parse: {e}")),
        Ok(i) => fin_sandbox::profile::agent(&i).err().map(|e| e.to_string()),
    }
}

/// Checks a `hook` profile input (`HookInput` JSON) the way the launcher will: `null` when
/// `fin_sandbox::profile::hook` builds a policy from it, else the reason it does not (7F plan
/// Task 3). So a hook whose input is wrong fails before its process starts.
#[napi]
pub fn sandbox_hook_check(input: String) -> Option<String> {
    match serde_json::from_str::<fin_sandbox::HookInput>(&input) {
        Err(e) => Some(format!("the hook input does not parse: {e}")),
        Ok(i) => fin_sandbox::profile::hook(&i).err().map(|e| e.to_string()),
    }
}

/// Every mount point of this host, for the CLI-home guard's search check (review 7D codexo-16
/// A1: a search crosses every mount in its tree): macOS's table (`crate::mounts`). Elsewhere an
/// error: `finisherd` reads Linux's table itself and Windows needs none.
#[napi]
pub fn mount_points() -> Result<Vec<String>> {
    crate::mounts::mount_points_of_host().map_err(|e| {
        Error::new(
            Status::GenericFailure,
            format!("the mount table cannot be read: {e}"),
        )
    })
}

/// Whether a `@dev` row's folder can be a confined plugin's package (sp8b Task 16, decision G):
/// `null` when `fin_sandbox::profile::plugin` takes `dir` as the package next to `serverData`,
/// else why not (inside server data, holding it or the home directory, or in a personal or
/// sensitive folder of the home directory). `finisherd` refuses such a folder at load where
/// the profile is enforced, instead of failing every start.
#[napi]
pub fn sandbox_plugin_package_check(dir: String, server_data: String) -> Option<String> {
    // As the spawner resolves it (links resolved on Unix), so the two checks agree.
    let Some(home) = fin_sandbox::spawner::home_dir() else {
        // The spawner refuses a confined plugin without one; say so at load.
        return Some("no home directory (HOME or USERPROFILE) to check the folder against".into());
    };
    let sd = std::path::PathBuf::from(server_data);
    let tmp = sd.join("plugins").join("tmp").join("package-check");
    let input = fin_sandbox::PluginInput {
        store_dir: dir.into(),
        runtime: vec![],
        system: vec![],
        onnx_runtime: None,
        models: vec![],
        call_dir: tmp.clone(),
        tmp,
        job_read: vec![],
        job_write: vec![],
        plugin_data: None,
        gpu: vec![],
        memory_bytes: None,
        server_data: sd,
        home,
    };
    let os = fin_sandbox::Os::current();
    fin_sandbox::profile::plugin(&input)
        .and_then(|_| {
            fin_sandbox::profile::dev_package_check(
                os,
                &input.store_dir,
                &input.server_data,
                &input.home,
            )
        })
        .err()
        .map(|e| e.to_string())
}
