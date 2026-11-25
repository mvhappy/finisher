//! The global `--dry-run` and `--idem-key` flags parse on every command; this guard refuses
//! them, with `USAGE`, wherever the command cannot honour them (owner decision D3, readiness
//! audit CLI-1), so an agent's dry run never really acts and a key never goes unheard.
//!
//! - A project write (`Command::write`) honours both.
//! - A command that changes something else (`Command::mutates`: a job, a session, the server,
//!   a lease, settings) refuses `--dry-run`, unless it plans a dry run itself
//!   ([`Mark::PlansDryRun`]); a read honours `--dry-run` trivially (it changes nothing).
//! - `--idem-key` is honoured only where the key reaches the server's dedupe end to end
//!   ([`honours_idem_key`]): a project write, except the review writes whose RPCs take no key
//!   ([`Mark::NoIdemKey`]). Everything else refuses it: nothing would deduplicate a repeat.

use fin_core::CoreError;
use serde_json::json;

use crate::commands::Globals;
use crate::output::usage;
use crate::registry::{self, Mark};

// Non-write commands that honour `--dry-run` themselves carry `Mark::PlansDryRun`: `fin render`
// sends it on and answers the server's preflight (nothing fired); `fin branch default` shows the
// default it would set; `fin workspace gc` lists what it would delete (plan 7G Decision 2).
//
// Project writes whose server RPC takes no idempotency key carry `Mark::NoIdemKey`
// (`review.request|refresh|comment|decide|close`: only `review.merge` carries one, as its
// `idemKey`), so a key would go unheard and a repeat would act twice (two comments). They refuse
// `--idem-key` (D3, CLI-1).

/// Whether `cmd` sends `--idem-key` (or `FIN_CALL`'s default) on to a server that
/// deduplicates by it.
pub fn honours_idem_key(cmd: &registry::Command) -> bool {
    cmd.write && !cmd.has(Mark::NoIdemKey)
}

/// `USAGE` when `globals` carry a flag the command named `name` cannot honour. An unknown
/// name (no command: the map) passes.
pub fn check(globals: &Globals, name: Option<&str>) -> Result<(), CoreError> {
    let Some(cmd) = name.and_then(registry::find) else {
        return Ok(());
    };
    let words = cmd.name.replace('.', " ");
    if globals.dry_run && !cmd.write && cmd.mutates && !cmd.has(Mark::PlansDryRun) {
        return Err(usage(
            format!(
                "fin {words} is not a project write and takes no --dry-run: it would act for real"
            ),
            json!({ "command": cmd.name, "flag": "dry-run" }),
            format!(
                "run fin {words} without --dry-run only if it should act now; it has no plan to show"
            ),
        ));
    }
    if globals.idem_key.is_some() && !honours_idem_key(cmd) {
        let what = if cmd.write {
            "its server call takes no idempotency key"
        } else {
            "it is not a project write"
        };
        return Err(usage(
            format!("fin {words} takes no --idem-key ({what}): nothing would deduplicate it"),
            json!({ "command": cmd.name, "flag": "idem-key" }),
            format!("run fin {words} without --idem-key"),
        ));
    }
    Ok(())
}
