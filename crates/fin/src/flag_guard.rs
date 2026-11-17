//! The global `--dry-run` and `--idem-key` flags parse on every command; this guard refuses
//! them, with `USAGE`, wherever the command cannot honour them (owner decision D3, readiness
//! audit CLI-1), so an agent's dry run never really acts and a key never goes unheard.
//!
//! - A project write (`Command::write`) honours both.
//! - A command that changes something else (`Command::mutates`: a job, a session, the server,
//!   a lease, settings) refuses `--dry-run`, unless it plans a dry run itself
//!   ([`PLANS_DRY_RUN`]); a read honours `--dry-run` trivially (it changes nothing).
//! - `--idem-key` is refused by every command that is no project write: nothing else is
//!   deduplicated by the key.

use fin_core::CoreError;
use serde_json::json;

use crate::commands::Globals;
use crate::output::usage;
use crate::registry;

/// Non-write commands that honour `--dry-run` themselves: `fin render` sends it on and answers
/// the server's preflight (nothing fired); `fin branch default` shows the default it would set.
pub const PLANS_DRY_RUN: &[&str] = &["render", "branch.default"];

/// `USAGE` when `globals` carry a flag the command named `name` cannot honour. An unknown
/// name (no command: the map) passes.
pub fn check(globals: &Globals, name: Option<&str>) -> Result<(), CoreError> {
    let Some(cmd) = name.and_then(registry::find) else {
        return Ok(());
    };
    if cmd.write {
        return Ok(());
    }
    let words = cmd.name.replace('.', " ");
    if globals.dry_run && cmd.mutates && !PLANS_DRY_RUN.contains(&cmd.name) {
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
    if globals.idem_key.is_some() {
        return Err(usage(
            format!(
                "fin {words} is not a project write and takes no --idem-key: nothing would deduplicate it"
            ),
            json!({ "command": cmd.name, "flag": "idem-key" }),
            format!("run fin {words} without --idem-key"),
        ));
    }
    Ok(())
}
