//! Where `fin` gets project state from and sends transactions to.
//!
//! `Offline` reads the `FIN_OFFLINE_SNAPSHOT=<file>` test hook (`{ "rev", "project" }`); every
//! write against it is a dry run. `Online` talks to `finisherd` over its local socket.

use std::cell::{OnceCell, RefCell};
use std::path::{Path, PathBuf};

use fin_core::{CommittedTx, CoreError, Op, Project, Rational, Tx};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::client::Client;
use crate::output::{internal, unavailable};
pub use crate::probed::Probed;
use crate::{endpoint, paths};

pub const SNAPSHOT_ENV: &str = "FIN_OFFLINE_SNAPSHOT";

/// A test hook's value (`FIN_OFFLINE_SNAPSHOT`, `FIN_TEST_COMMIT_GATE`): read only in builds
/// with the `test-hooks` feature (fin's own tests), never in a release build (5A Decision 37).
pub fn test_hook(name: &str) -> Option<std::ffi::OsString> {
    read_hook(cfg!(feature = "test-hooks"), name)
}

fn read_hook(enabled: bool, name: &str) -> Option<std::ffi::OsString> {
    if !enabled {
        return None;
    }
    std::env::var_os(name).filter(|v| !v.is_empty())
}
const PROJECT_FILE: &str = "finisher.project.json";

/// A project at a revision. `generation` (`{incarnation, n}`, read together with `rev`) is
/// sent back with the commit, so a branch rewound or a database rebuilt in between refuses it
/// with `HISTORY_REWOUND` instead of rebasing it over a history this command never saw.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub rev: u64,
    pub project: Project,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<Value>,
}

/// How a commit is sent, beyond the tx: `expect_rev`, the branch head the edits were written
/// against (`tx.commit`'s `expectRev`; `fin apply`'s `expect.rev`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CommitOpts {
    pub expect_rev: Option<u64>,
}

/// What became of a tx id (`tx.get`).
#[derive(Debug, Clone, PartialEq)]
pub enum TxLookup {
    Committed(Box<CommittedTx>),
    /// Set aside in quarantine: `{txId, branch, reason, origin}`.
    SetAside(Value),
    Unknown,
}

/// What `fonts.plan` answers (plan 4C Decision 35): `font.pin` ops for the faces and scripts a
/// tx needs that the project has no pin for, and notes (`FONT_NOT_IN_CATALOG`, …).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct FontPlan {
    #[serde(default)]
    pub ops: Vec<Op>,
    #[serde(default)]
    pub notes: Vec<Value>,
}

pub trait Backend {
    /// The current project state on `branch` (a branch reference; the offline hook has one
    /// branch and ignores it).
    fn snapshot(&self, branch: &str) -> Result<Snapshot, CoreError>;
    /// `(server-data, project id)`: where `fin-config.json` lives and which project's entry
    /// is ours. `Ok(None)` offline; a project the server cannot be asked about is an error,
    /// never a silent `main`.
    fn config_scope(&self) -> Result<Option<(PathBuf, String)>, CoreError> {
        Ok(None)
    }
    /// Commits `tx`; the server rebases it over anything newer than `tx.base_rev`, unless
    /// `opts.expect_rev` names another head (`CONFLICT {reason: headMoved}`, plan 7G
    /// Decision 6). `generation`: the snapshot's (see [`Snapshot`]).
    fn commit(
        &self,
        tx: &Tx,
        generation: Option<&Value>,
        opts: &CommitOpts,
    ) -> Result<CommittedTx, CoreError>;
    /// What became of `tx_id`.
    fn tx_get(&self, tx_id: &str) -> Result<TxLookup, CoreError>;
    /// The server's plan of `tx` (`tx.commit {dryRun: true}`, spec 4 §4.9.7 question 10): the
    /// commit it would make, with the ids it would mint. `None` when no server plans (offline,
    /// or one that does not announce `tx.commit.dryRun`): the caller plans locally.
    fn plan_commit(
        &self,
        _tx: &Tx,
        _generation: Option<&Value>,
    ) -> Result<Option<CommittedTx>, CoreError> {
        Ok(None)
    }
    /// A project-scoped RPC (`project.status`, …): `payload` gains the project's id.
    fn project_call(&self, tag: &str, payload: Value) -> Result<Value, CoreError>;
    /// [`Backend::project_call`] for a write keyed by `tx_id`: a reply lost after the request
    /// was sent carries `details.txId` (as `tx.commit`'s does, [`Client::call_tx`]).
    fn project_tx(&self, tag: &str, payload: Value, _tx_id: &str) -> Result<Value, CoreError> {
        self.project_call(tag, payload)
    }
    /// Rebuilds the project database: through the server when one runs (it holds the
    /// database), else in this process. `Ok((report, offline))`.
    fn rebuild(&self) -> Result<(Value, bool), CoreError>;
    /// Probes a media file for `asset add`.
    fn probe(&self, path: &Path) -> Result<Probed, CoreError>;
    /// Probes a video file as a `matte` asset for `asset add --matte` (`asset.probe {as:
    /// matte}`, plan 6D Decision 22). Only the server probes mattes.
    fn probe_matte(&self, _path: &Path) -> Result<Probed, CoreError> {
        Err(offline_only("probe"))
    }
    /// [`probe`](Backend::probe) (or with `matte` [`probe_matte`](Backend::probe_matte)) for
    /// an add on `branch`: the server checks an SVG's font families against that branch's pins
    /// (6D Task 14). Backends without a server ignore the branch.
    fn probe_on(&self, path: &Path, matte: bool, branch: &str) -> Result<Probed, CoreError> {
        let _ = branch;
        if matte {
            self.probe_matte(path)
        } else {
            self.probe(path)
        }
    }
    /// Creates a project folder; returns the server's description of it. `idem`: a retry
    /// with the same key returns the project that create made.
    fn create_project(
        &self,
        dir: &Path,
        name: &str,
        rate: Rational,
        idem: Option<&str>,
    ) -> Result<Value, CoreError>;
    /// Opens (registers) an existing project folder; `relocate`: see `fin project open`.
    fn open_project(&self, dir: &Path, relocate: bool) -> Result<Value, CoreError>;
    /// True when writes can only be dry runs (no server to commit to).
    fn dry_run_only(&self) -> bool {
        false
    }
    /// The font pins the server plans for `ops` on `branch` (`fonts.plan`). It never alters
    /// the tx: the client prepends what it answers.
    fn fonts_plan(&self, _branch: &str, _ops: &[Op]) -> Result<FontPlan, CoreError> {
        Ok(FontPlan::default())
    }
    /// A server-level RPC (`fonts.catalog`, `fonts.status`): no project needed. Offline it is
    /// `SERVER_UNAVAILABLE` (plan 4C Decision 40: eval and fonts run on the server).
    fn server_call(&self, tag: &str, _payload: Value) -> Result<Value, CoreError> {
        Err(offline_only(tag))
    }
    /// The author the server stamps on this caller's records (`auth.whoami`'s `author`, D3,
    /// #339), asked once per run; `None` when it names none (an older server).
    fn stamped_author(&self) -> Result<Option<String>, CoreError> {
        Ok(None)
    }
    /// The project's id on the server (`fonts.fetch {pinned}`).
    fn project_id(&self) -> Result<String, CoreError> {
        Err(offline_only("project.open"))
    }
    /// `fonts.fetch`: blocks until done, with progress on stderr (`client_fonts`).
    fn fonts_fetch(&self, _payload: Value) -> Result<Value, CoreError> {
        Err(offline_only("fonts.fetch"))
    }
}

/// Reads a snapshot file; every write is a dry run, nothing reaches a server.
pub struct Offline {
    snapshot: Snapshot,
}

impl Offline {
    pub fn load(path: &Path) -> Result<Offline, CoreError> {
        let bad = |why: String| {
            internal(
                format!("cannot use {SNAPSHOT_ENV}: {why}"),
                json!({ "path": path.display().to_string() }),
            )
            .with_fix(format!(
                "point {SNAPSHOT_ENV} at a JSON file holding {{ \"rev\": N, \"project\": {{...}} }}"
            ))
        };
        let text = std::fs::read_to_string(path).map_err(|e| bad(e.to_string()))?;
        // The project may be of an older schema: it is read as the store reads snapshots.
        let mut v: Value = serde_json::from_str(&text).map_err(|e| bad(e.to_string()))?;
        if let Some(project) = v.get_mut("project") {
            let up = fin_core::upcast_snapshot(project.take()).map_err(|e| bad(e.message))?;
            *project = serde_json::to_value(up).map_err(|e| bad(e.to_string()))?;
        }
        let snapshot = serde_json::from_value(v).map_err(|e| bad(e.to_string()))?;
        Ok(Offline { snapshot })
    }
}

fn offline_only(what: &str) -> CoreError {
    unavailable(json!({ "mode": "offline", "operation": what }))
}

impl Backend for Offline {
    fn snapshot(&self, _branch: &str) -> Result<Snapshot, CoreError> {
        Ok(self.snapshot.clone())
    }

    fn commit(&self, _: &Tx, _: Option<&Value>, _: &CommitOpts) -> Result<CommittedTx, CoreError> {
        Err(offline_only("commit"))
    }

    fn tx_get(&self, _tx_id: &str) -> Result<TxLookup, CoreError> {
        Err(offline_only("tx.get"))
    }

    fn project_call(&self, tag: &str, _payload: Value) -> Result<Value, CoreError> {
        Err(offline_only(tag))
    }

    fn rebuild(&self) -> Result<(Value, bool), CoreError> {
        Err(offline_only("project.rebuild"))
    }

    fn probe(&self, _path: &Path) -> Result<Probed, CoreError> {
        Err(offline_only("probe"))
    }

    fn create_project(
        &self,
        _dir: &Path,
        _name: &str,
        _rate: Rational,
        _idem: Option<&str>,
    ) -> Result<Value, CoreError> {
        Err(offline_only("project.create"))
    }

    fn open_project(&self, _dir: &Path, _relocate: bool) -> Result<Value, CoreError> {
        Err(offline_only("project.open"))
    }

    fn dry_run_only(&self) -> bool {
        true
    }
}

/// The `server.hello` feature of a server that plans `tx.commit {dryRun: true}`
/// (`@finisher/contracts` `TX_COMMIT_DRY_RUN_CAPABILITY`).
pub const DRY_RUN_CAPABILITY: &str = "tx.commit.dryRun";

fn no_project() -> CoreError {
    let cwd = std::env::current_dir()
        .map(|d| d.display().to_string())
        .unwrap_or_default();
    CoreError::new(
        "PROJECT_NOT_FOUND",
        format!("no {PROJECT_FILE} in the working directory or any parent"),
    )
    .with_details(json!({ "cwd": cwd }))
    .with_fix(
        "run `fin project create <dir> --name <s>` to make a project, or pass --project <dir>",
    )
}

fn unexpected(tag: &str, e: impl std::fmt::Display, value: &Value) -> CoreError {
    crate::error_bounds::undecodable(tag, e, value)
}

/// Test hook: `FIN_TEST_COMMIT_GATE=<file>` makes `commit` create `<file>.ready.<pid>` and wait
/// until `<file>` exists, so a test can line up concurrent writers on the same snapshot.
pub const COMMIT_GATE_ENV: &str = "FIN_TEST_COMMIT_GATE";

fn commit_gate(gate: &Path) -> Result<(), CoreError> {
    let ready = format!("{}.ready.{}", gate.display(), std::process::id());
    std::fs::write(&ready, b"")
        .map_err(|e| internal(format!("{COMMIT_GATE_ENV}: {e}"), json!({ "path": ready })))?;
    let deadline = std::time::Instant::now() + crate::client::TIMEOUT;
    while !gate.exists() {
        if std::time::Instant::now() > deadline {
            return Err(internal(
                format!("{COMMIT_GATE_ENV} never opened"),
                json!({ "path": gate.display().to_string() }),
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    Ok(())
}

/// The running `finisherd`, reached over its local socket. Connects on first use (so local-only
/// paths such as `project create --dry-run` never need a server) and registers the project
/// folder with `project.open` to learn its id.
pub struct Online {
    project: Option<PathBuf>,
    client: RefCell<Option<Client>>,
    project_id: OnceCell<String>,
    author: OnceCell<Option<String>>,
}

impl Online {
    pub fn new(project: Option<PathBuf>) -> Online {
        Online {
            project,
            client: RefCell::new(None),
            project_id: OnceCell::new(),
            author: OnceCell::new(),
        }
    }

    fn with_client<T>(
        &self,
        f: impl FnOnce(&mut Client) -> Result<T, CoreError>,
    ) -> Result<T, CoreError> {
        let mut slot = self.client.borrow_mut();
        let client = match &mut *slot {
            Some(c) => c,
            None => slot.insert(Client::connect(
                &endpoint::resolve()?,
                crate::client::call_timeout(),
            )?),
        };
        let result = f(client);
        // A transport failure leaves the connection unusable: the next call reconnects.
        if let Err(e) = &result
            && crate::client::IN_FLIGHT_CODES.contains(&e.code.as_str())
        {
            *slot = None;
        }
        result
    }

    /// A read-only call retries a brief `ENGINE_BUSY` (`crate::busy_retry`); a write never.
    fn call(&self, tag: &str, payload: Value) -> Result<Value, CoreError> {
        crate::busy_retry::retry_busy(tag, || self.with_client(|c| c.call(tag, payload.clone())))
    }

    fn call_as<T: DeserializeOwned>(&self, tag: &str, payload: Value) -> Result<T, CoreError> {
        let value = self.call(tag, payload)?;
        serde_json::from_value(value.clone()).map_err(|e| unexpected(tag, e, &value))
    }

    fn project_ref(&self) -> Result<String, CoreError> {
        if let Some(id) = self.project_id.get() {
            return Ok(id.clone());
        }
        // An agent session works on its own project (`project.open` is refused to it).
        if let Some(session) = crate::agent_session::session_state(self)? {
            crate::agent_session::check_folder(self.project.as_deref(), &session)?;
            crate::diag::note_project(&session.project_id);
            return Ok(self.project_id.get_or_init(|| session.project_id).clone());
        }
        let dir = self.project.as_ref().ok_or_else(no_project)?;
        let opened: ProjectRef = self.call_as("project.open", json!({ "dir": dir }))?;
        crate::diag::note_project(&opened.project_id);
        Ok(self.project_id.get_or_init(|| opened.project_id).clone())
    }

    /// `asset.probe` of `path`, `as` a kind (`matte`) when given, for an add on `branch` when
    /// given.
    fn probe_as(
        &self,
        path: &Path,
        as_kind: Option<&str>,
        branch: Option<&str>,
    ) -> Result<Probed, CoreError> {
        let Some(text) = path.to_str() else {
            return Err(
                CoreError::new("ASSET_UNREADABLE", "media path is not valid UTF-8")
                    .with_details(json!({ "path": path.to_string_lossy() }))
                    .with_fix("rename the file to a UTF-8 name"),
            );
        };
        // `asset.probe` answers without a path: the path is the one fin sent. Protocol 2: the
        // probe is for this project (a principal with roots probes only inside its folder).
        let project_id = self.project_ref()?;
        let payload = crate::probed::probe_payload(&project_id, text, as_kind, branch);
        let p: Probed = self.call_as("asset.probe", payload)?;
        Ok(Probed {
            path: text.to_string(),
            ..p
        })
    }
}

impl Drop for Online {
    /// The run's connection goes to `diag`, which sends the run's `cli.command` on it.
    fn drop(&mut self) {
        if let Some(client) = self.client.get_mut().take() {
            crate::diag::park(client);
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectRef {
    project_id: String,
}

impl Backend for Online {
    fn snapshot(&self, branch: &str) -> Result<Snapshot, CoreError> {
        let project_id = self.project_ref()?;
        self.call_as(
            "snapshot.get",
            json!({ "projectId": project_id, "branch": branch }),
        )
    }

    fn config_scope(&self) -> Result<Option<(PathBuf, String)>, CoreError> {
        // Under an agent credential `fin-config.json` is neither read nor written (14a).
        if crate::agent_session::active() {
            return Ok(None);
        }
        let project_id = self.project_ref()?;
        Ok(endpoint::server_data().map(|sd| (sd, project_id)))
    }

    fn commit(
        &self,
        tx: &Tx,
        generation: Option<&Value>,
        opts: &CommitOpts,
    ) -> Result<CommittedTx, CoreError> {
        let project_id = self.project_ref()?;
        if let Some(gate) = test_hook(COMMIT_GATE_ENV) {
            commit_gate(Path::new(&gate))?;
        }
        crate::diag::note_tx(&tx.tx_id);
        let mut payload = json!({ "projectId": project_id, "tx": tx });
        if let Some(g) = generation {
            payload["generation"] = g.clone();
        }
        if let Some(rev) = opts.expect_rev {
            payload["expectRev"] = json!(rev);
        }
        let value = self.with_client(|c| c.commit(payload, &tx.tx_id))?;
        serde_json::from_value(value.clone()).map_err(|e| unexpected("tx.commit", e, &value))
    }

    fn plan_commit(
        &self,
        tx: &Tx,
        generation: Option<&Value>,
    ) -> Result<Option<CommittedTx>, CoreError> {
        let project_id = self.project_ref()?;
        let mut payload = json!({ "projectId": project_id, "tx": tx, "dryRun": true });
        if let Some(g) = generation {
            payload["generation"] = g.clone();
        }
        // Sent only to a server that announces it: an older one would commit for real.
        let value = self.with_client(|c| {
            (c.has_capability(DRY_RUN_CAPABILITY))
                .then(|| c.call("tx.commit", payload))
                .transpose()
        })?;
        value
            .map(|v| serde_json::from_value(v.clone()).map_err(|e| unexpected("tx.commit", e, &v)))
            .transpose()
    }

    fn tx_get(&self, tx_id: &str) -> Result<TxLookup, CoreError> {
        let value = self.project_call("tx.get", json!({ "txId": tx_id }))?;
        if value.is_null() {
            return Ok(TxLookup::Unknown);
        }
        if let Some(aside) = value.get("setAside") {
            return Ok(TxLookup::SetAside(aside.clone()));
        }
        serde_json::from_value(value.clone())
            .map(|c| TxLookup::Committed(Box::new(c)))
            .map_err(|e| unexpected("tx.get", e, &value))
    }

    fn project_call(&self, tag: &str, mut payload: Value) -> Result<Value, CoreError> {
        let project_id = self.project_ref()?;
        payload["projectId"] = json!(project_id);
        self.call(tag, payload)
    }

    fn project_tx(&self, tag: &str, mut payload: Value, tx_id: &str) -> Result<Value, CoreError> {
        let project_id = self.project_ref()?;
        payload["projectId"] = json!(project_id);
        self.with_client(|c| c.call_tx(tag, payload, tx_id))
    }

    fn rebuild(&self) -> Result<(Value, bool), CoreError> {
        // Only "nobody listens" means no server holds the database; any other failure to
        // reach one is reported, never answered with a rebuild behind its back.
        match self.with_client(|_| Ok(())) {
            Ok(()) => Ok((self.project_call("project.rebuild", json!({}))?, false)),
            Err(e) if e.code == "SERVER_UNAVAILABLE" => {
                let dir = self.project.as_ref().ok_or_else(no_project)?;
                let sd = endpoint::server_data().ok_or(e)?;
                let report = rebuild_here(&sd, dir)?;
                let report = serde_json::to_value(report).map_err(|e| {
                    internal(format!("cannot encode the rebuild report: {e}"), json!({}))
                })?;
                Ok((report, true))
            }
            Err(e) => Err(e),
        }
    }

    fn probe(&self, path: &Path) -> Result<Probed, CoreError> {
        self.probe_as(path, None, None)
    }

    fn probe_matte(&self, path: &Path) -> Result<Probed, CoreError> {
        self.probe_as(path, Some("matte"), None)
    }

    fn probe_on(&self, path: &Path, matte: bool, branch: &str) -> Result<Probed, CoreError> {
        self.probe_as(path, matte.then_some("matte"), Some(branch))
    }

    fn create_project(
        &self,
        dir: &Path,
        name: &str,
        rate: Rational,
        idem: Option<&str>,
    ) -> Result<Value, CoreError> {
        let mut payload = json!({ "dir": dir, "name": name, "rate": rate });
        if let Some(key) = idem {
            payload["idemKey"] = json!(key);
        }
        self.call("project.create", payload)
    }

    fn open_project(&self, dir: &Path, relocate: bool) -> Result<Value, CoreError> {
        let mut payload = json!({ "dir": dir });
        if relocate {
            payload["relocate"] = json!(true);
        }
        self.call("project.open", payload)
    }

    fn fonts_plan(&self, branch: &str, ops: &[Op]) -> Result<FontPlan, CoreError> {
        let value = self.project_call("fonts.plan", json!({ "branch": branch, "ops": ops }))?;
        serde_json::from_value(value.clone()).map_err(|e| unexpected("fonts.plan", e, &value))
    }

    fn server_call(&self, tag: &str, payload: Value) -> Result<Value, CoreError> {
        self.call(tag, payload)
    }

    fn stamped_author(&self) -> Result<Option<String>, CoreError> {
        crate::commands::stamped_author_once(&self.author, || self.call("auth.whoami", json!({})))
    }

    fn project_id(&self) -> Result<String, CoreError> {
        self.project_ref()
    }

    fn fonts_fetch(&self, payload: Value) -> Result<Value, CoreError> {
        crate::client_fonts::fetch(&endpoint::resolve()?, payload)
    }
}

/// `fin project rebuild` with no server: opened in-process as a server would, so commits the
/// database holds but never exported are exported first (`Store::rebuild`) rather than set
/// aside. Only a database that cannot be opened is rebuilt from the folder alone
/// (`rebuild_project`, which salvages what it can read of the old one).
fn rebuild_here(sd: &Path, dir: &Path) -> Result<fin_store::RebuildReport, CoreError> {
    match fin_store::Store::open(sd, dir) {
        Ok(mut store) => {
            let report = store.rebuild();
            let closed = store.close();
            let report = report?;
            closed?;
            Ok(report)
        }
        Err(e) if matches!(e.code(), "DB_ERROR" | "DB_CORRUPT" | "REPLAY_FAILED") => {
            Ok(fin_store::rebuild_project(sd, dir)?)
        }
        Err(e) => Err(e.into()),
    }
}

/// `--project <dir>` (with `~` expanded), else the nearest ancestor of the working directory
/// that holds `finisher.project.json`.
/// Under an agent credential: the runtime's `FIN_PROJECT_DIR` only (a `--project` must name it).
pub fn project_dir(explicit: Option<&Path>) -> Result<Option<PathBuf>, CoreError> {
    if crate::agent_session::active() {
        crate::agent_paths::check_project(explicit)?;
        return Ok(crate::agent_paths::session_project_dir());
    }
    if let Some(dir) = explicit {
        return paths::resolve_checked(dir).map(Some);
    }
    let Ok(cwd) = std::env::current_dir() else {
        return Ok(None);
    };
    Ok(cwd
        .ancestors()
        .find(|d| d.join(PROJECT_FILE).is_file())
        .map(Path::to_path_buf))
}

/// The snapshot hook when set (test builds only), otherwise the server.
pub fn select(project: Option<&Path>) -> Result<Box<dyn Backend>, CoreError> {
    match test_hook(SNAPSHOT_ENV) {
        Some(file) => Ok(Box::new(Offline::load(Path::new(&file))?)),
        None => Ok(Box::new(Online::new(project_dir(project)?))),
    }
}

#[cfg(test)]
#[path = "backend_tests.rs"]
mod tests;
