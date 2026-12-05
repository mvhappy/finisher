//! The typed inputs of the four profiles (plan 7C Decision 1). They are schemars types,
//! exported to `@finisher/core-types`: `finisherd` fills them with canonical paths (links
//! resolved) and `fin-sandbox` builds the policy, so no policy type is written by hand in
//! TypeScript.

use std::path::PathBuf;

use fin_core::events::payloads::agent::{AgentMode, Harness};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::policy::DeviceRule;

/// How `fin` inside the sandbox reaches `finisherd` (spec §8.2–8.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", tag = "kind", deny_unknown_fields)]
pub enum FinEndpoint {
    /// Linux: the loopback agent listener `tcp:127.0.0.1:<port>` (spec §8.3).
    Tcp { port: u16 },
    /// macOS: `<server-data>/run/fin.sock` (sp5 §4.11).
    UnixSocket { path: PathBuf },
    /// Windows: the named pipe, reached through its DACL; nothing in the policy.
    Pipe,
}

/// A CLI agent session (spec §8.1, §8.5, §8.6; plan 7C Decision 6, 7D Task 19).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AgentInput {
    /// One path component (it names `workspace/<sessionId>/` and `agents/<sessionId>/`).
    pub session_id: String,
    pub mode: AgentMode,
    /// `claudeCode`, `codex` or `fake`; the built-in agent needs no sandbox (spec §8.9).
    pub harness: Harness,
    pub project_dir: PathBuf,
    /// `<projectDir>/workspace/<sessionId>`.
    pub workspace_dir: PathBuf,
    /// `<projectDir>/workspace/shared`; written only outside `plan` mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_dir: Option<PathBuf>,
    /// The roots of the libraries the project references (read-only).
    #[serde(default)]
    pub library_roots: Vec<PathBuf>,
    /// `<serverData>/agents/<sessionId>`.
    pub session_dir: PathBuf,
    /// The CLI's own home (spec §8.6.3, plan 7D Task 19): Claude Code's `~/.claude/` (or
    /// `$CLAUDE_CONFIG_DIR`) and `~/.claude.json`, Codex's `~/.codex/` (or `$CODEX_HOME`), read
    /// and written. Set only on the CLI process's own input (the adapters' CLI spawn and
    /// detection's), never on a process Finisher's shell starts: each root is lifted from
    /// `deny_read` for that process alone. Never on Windows until owner question O10 is answered.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cli_home: Vec<PathBuf>,
    /// Secret files the user's environment names, denied like the sensitive home paths (#189:
    /// `SOPS_AGE_KEY_FILE` from the login shell, read when the session opens). Absolute.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secret_files: Vec<PathBuf>,
    /// Claude Code's CLI temporary directory (`CLAUDE_CODE_TMPDIR`, #189, judge decision
    /// 2026-11-29): `<OS temp>/fin-cli-<hash of server data>/<sessionId>`, outside server data, read
    /// and written by the session; nothing else of its parent. Absolute, never in a denied path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_tmp: Option<PathBuf>,
    /// The program this launch starts, resolved (links followed; Linux and macOS): the launcher
    /// refuses an `argv[0]` that resolves to anything else, and execs this path. Only this file
    /// (and `helper`), a regular file with one link, may be granted inside its harness's own
    /// denied CLI home (`toolchains`; Codex's standalone install in `~/.codex`, #874).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<PathBuf>,
    /// The one program `program` starts itself, resolved (Codex's code-mode host, #831): another
    /// file that may be granted inside the harness's own denied CLI home, on `program`'s terms (in
    /// `toolchains`, a regular file with one link), and only where `program`'s Codex looks for
    /// its host (`profile/codex_install.rs`); anywhere else it is an ordinary toolchain. The
    /// launcher never execs it; finisherd checked its trust and identity first (`codex/host.ts`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helper: Option<PathBuf>,
    /// The launched program's package manifest at its own path, never resolved (Codex's
    /// `codex-package.json`, #831): Codex's resolver tests it to find its package, and so the
    /// `helper` it starts. Only where `program`'s Codex looks for it (`<package>/codex-package.json`,
    /// the package by the program's folder), never a toolchain, always granted as one regular
    /// file (a file root); inside the harness's own denied CLI home also with one link, like
    /// `helper`, and never in any other denied path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_manifest: Option<PathBuf>,
    /// The base toolchain list plus the harness's own (files and directories, read-only).
    #[serde(default)]
    pub toolchains: Vec<PathBuf>,
    pub server_data: PathBuf,
    pub home: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fin: Option<FinEndpoint>,
}

/// A hook command (spec §8.10; plan 7C Decision 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HookInput {
    /// Read-only. Absent for a server-scoped event (no project): the hook reads no project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_dir: Option<PathBuf>,
    /// The hook's own file.
    pub hook_file: PathBuf,
    #[serde(default)]
    pub toolchains: Vec<PathBuf>,
    /// A private temporary directory, the only write root.
    pub tmp: PathBuf,
    pub server_data: PathBuf,
    pub home: PathBuf,
    /// Present only when the hook declares `fin`: its credential file and the endpoint. Without
    /// it the hook has no network and no credential.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fin: Option<HookFin>,
    /// The hook's time limit (`Limits.wall_ms`): the launcher ends the whole tree when it passes
    /// (on Windows also the backstop for a Node process stuck on piped stdio, Decision 25).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HookFin {
    /// The `plan`-scoped credential 7F mints for the call (read-only).
    pub credential: PathBuf,
    pub endpoint: FinEndpoint,
}

/// A media worker (spec §8.10; sp6 §3.5; plan 7C Decisions 8 and 19).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerInput {
    /// A private temporary directory (read and write).
    pub tmp: PathBuf,
    /// The font and media caches (read-only).
    #[serde(default)]
    pub caches: Vec<PathBuf>,
    /// GPU device nodes and driver files (sub-project 6 adds them, 6B-1).
    #[serde(default)]
    pub devices: Vec<DeviceRule>,
    pub server_data: PathBuf,
    pub scope: WorkerScope,
}

/// What one worker serves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", tag = "kind", deny_unknown_fields)]
pub enum WorkerScope {
    /// One job: its `in/` (read), its `out/` (write) and the manifest's source files.
    #[serde(rename_all = "camelCase")]
    Cold {
        /// `<serverData>/jobs/<jobId>`.
        job_dir: PathBuf,
        /// The manifest's sources, per file where the OS allows it (read-only).
        #[serde(default)]
        sources: Vec<PathBuf>,
    },
    /// A warm worker: its own directory (each job it serves is created under
    /// `<workerDir>/jobs/<jobId>/`, Decision 19), never the jobs root, and one project's
    /// sources and library roots (owner decision 2026-11-08: one warm worker per project).
    #[serde(rename_all = "camelCase")]
    Warm {
        /// `<serverData>/jobs/<name>`.
        worker_dir: PathBuf,
        /// The project's `sources/` and the library roots it references (read-only).
        #[serde(default)]
        library_roots: Vec<PathBuf>,
    },
    /// A helper process of one job (sp5 §6.4, plan 7C Task 19): its own `tmp/` and its own
    /// files at their modes, never the job directory wholesale, `in/` or `out/` themselves, or
    /// another helper's directory.
    #[serde(rename_all = "camelCase")]
    Helper {
        /// The job directory: `<serverData>/jobs/<jobId>` (cold) or
        /// `<serverData>/jobs/warm-…/jobs/<jobId>` (a warm worker's visiting job).
        job_dir: PathBuf,
        /// `<jobDir>/helpers/<id>`; the input's `tmp` is its `tmp/`.
        helper_dir: PathBuf,
        /// Its read files (under `<jobDir>/in/`), one rule per file.
        #[serde(default)]
        read: Vec<PathBuf>,
        /// Its write and read-write files (under `<jobDir>/out/`), one rule per file.
        #[serde(default)]
        write: Vec<PathBuf>,
    },
}

/// A code plugin's process (sp8 §16.1, plan 7C Decisions 9 and 21).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginInput {
    /// The plugin's package directory (read-only): inside `<serverData>/plugins/store/`, or a
    /// `@dev` row's own folder outside server data (sp8b Task 16).
    pub store_dir: PathBuf,
    /// The runtime: finisherd's Node or the Electron framework, for `node` plugins.
    #[serde(default)]
    pub runtime: Vec<PathBuf>,
    /// System libraries and frameworks (`/usr/lib`, `/lib`, `/System/Library`, `System32`).
    #[serde(default)]
    pub system: Vec<PathBuf>,
    /// ONNX Runtime's library.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onnx_runtime: Option<PathBuf>,
    /// The model files the manifest names.
    #[serde(default)]
    pub models: Vec<PathBuf>,
    /// The call's or job's directory: `in/` is read-only, `out/` writable.
    pub call_dir: PathBuf,
    /// A helper's files of its job read, one rule per file (a codec helper's source and its
    /// request ring; `spawner/grants/helper.rs`). Linux only, as the worker profile's helper.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub job_read: Vec<PathBuf>,
    /// A helper's files of its job written (a codec helper's reply ring).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub job_write: Vec<PathBuf>,
    /// A private temporary directory.
    pub tmp: PathBuf,
    /// The per-project plugin data directory, when the manifest is granted `fs pluginData`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_data: Option<PluginData>,
    /// GPU device nodes; empty without the `gpu` grant. Never `/dev/dri/card*`.
    #[serde(default)]
    pub gpu: Vec<DeviceRule>,
    /// The manifest's declared memory need (default 2 GiB, at most 16 GiB; sp8 §3.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_bytes: Option<u64>,
    pub server_data: PathBuf,
    pub home: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginData {
    pub dir: PathBuf,
    /// `fs pluginData readWrite` (otherwise read-only).
    pub write: bool,
}
