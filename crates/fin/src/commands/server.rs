//! `fin server reset-id` (sub-project 4 spec §4.9.7 check 4, U2 stage 2): marks this server
//! data's id for renewal at the next open (`fin_store::server_id::mark_reset`), so the next
//! `finisherd` start mints a new id (`renewed_reason` `reset`) and every project sees a new
//! device hash. For a server data restored or copied by hand, where the copy check cannot tell.
//!
//! Offline: it reads and writes the server data directly, never through a server. It refuses
//! `SERVER_RUNNING` while a `finisherd` holds this server data's `finisherd.lock` (the
//! kernel lock `apps/finisherd/src/lock.ts` keeps for the server's lifetime), and holds that
//! lock itself while it marks, so a server cannot start halfway. No id yet: nothing to reset.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;

use clap::Subcommand;
use fin_core::CoreError;
use serde_json::{Value, json};

use crate::endpoint;
use crate::output::usage;

#[derive(Debug, Clone, Subcommand)]
pub enum ServerCmd {
    /// Renew this server data's id at the next start (a new device hash in every project).
    ///
    /// The next finisherd start then marks the environment moved (devices wait). On a clone,
    /// run `finisherd env reset` (a new environment); run on the original machine,
    /// `finisherd env adopt` keeps the environment.
    ResetId,
}

/// The lock a running `finisherd` holds on its server data.
const LOCK_FILE: &str = "finisherd.lock";

pub fn run(cmd: &ServerCmd) -> Result<Value, CoreError> {
    match cmd {
        ServerCmd::ResetId => {
            let Some(sd) = endpoint::server_data() else {
                return Err(usage(
                    "fin server reset-id needs this machine's server data (FIN_SERVER_DATA or the default folder), not a credential",
                    json!({}),
                    "run it as the server's owner, without FIN_CREDENTIAL",
                ));
            };
            reset_id(&sd)
        }
    }
}

fn reset_id(sd: &Path) -> Result<Value, CoreError> {
    if !sd.join(fin_store::server_id::SERVER_ID_FILE).exists() {
        return Ok(json!({ "reset": false }));
    }
    let _lock = server_lock(sd)?;
    match fin_store::server_id::mark_reset(sd).map_err(CoreError::from)? {
        Some(id) => Ok(json!({ "reset": true, "serverId": id })),
        None => Ok(json!({ "reset": false })),
    }
}

/// Takes `finisherd.lock` without waiting, held while the guard lives: `SERVER_RUNNING` when a
/// server holds it.
fn server_lock(sd: &Path) -> Result<File, CoreError> {
    let path = sd.join(LOCK_FILE);
    let io = |e: std::io::Error| {
        CoreError::new("IO_ERROR", format!("cannot lock {}: {e}", path.display()))
            .with_details(json!({ "path": path.display().to_string() }))
    };
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(io)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(CoreError::new(
            "SERVER_RUNNING",
            format!("{} is locked by a running finisherd", path.display()),
        )
        .with_details(json!({ "path": path.display().to_string() }))
        .with_fix("stop finisherd, run fin server reset-id, then start it again")),
        Err(TryLockError::Error(e)) => Err(io(e)),
    }
}

#[path = "server_out.rs"]
pub mod out;
