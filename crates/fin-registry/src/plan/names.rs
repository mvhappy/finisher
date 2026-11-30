//! The host's check on command names at install and update (#727, the owner's decisions (a) and
//! (b) on #550): a plan is compared with what the host knows, never with what a registry says,
//! since a registry or a local file can skip the publish gate.
//!
//! - **Re-pointing**, every plan (install, update, downgrade, also after an uninstall): the
//!   planned commands against the sets of the host's record (`PlanRequest::command_sets`,
//!   kept after uninstall); `PLUGIN_COMMAND_REPOINTED` when a spelling of one set is offered for
//!   another command. The host's commit checks it again under its lock (`command-names.ts`).
//! - **The window**, a registry update only: the planned version against the installed one, whose
//!   manifest is read from the store; `PLUGIN_COMMAND_RENAMED` for a dropped, early-retired or
//!   revived spelling. Not `noAlias`: the versions between the two are unknown here, so a
//!   command removed and another added stays the plan's `commandsRemoved` warning. A downgrade
//!   is a person going back on purpose and is not held to the window; a first install has no
//!   version before it; a bundled plugin comes with the app, which has no aliases before the
//!   first release (`ALIAS_BEFORE_FIRST_RELEASE`, #541), so its rename is a plain one.

use std::path::Path;

use fin_plugin_api::command_history::{
    NameRefusal, commands_of_manifest, prev_sets, renamed_refusal, repointed, repointed_refusal,
    window,
};
use fin_plugin_api::{MANIFEST_FILE, Manifest};

use super::PlanRequest;
use super::types::{PlanAction, SourceKind};
use crate::error::RegistryError;

fn refused(r: NameRefusal) -> RegistryError {
    RegistryError::new(r.code, r.message, r.details).with_fix(r.fix)
}

/// The check of `m` from `source` for `req` (`action` already decided); `base` is
/// `<server-data>/plugins`, which the installed version's `dir` is relative to.
pub(super) fn check(
    m: &Manifest,
    req: &PlanRequest,
    (action, source): (PlanAction, SourceKind),
    base: &Path,
) -> Result<(), RegistryError> {
    let (id, version) = (m.id.to_string(), m.version.to_string());
    let next = &m.contributes.commands;
    let moved = repointed(&req.command_sets, next);
    if !moved.is_empty() {
        return Err(refused(repointed_refusal(&id, &version, &moved)));
    }
    let windowed = action == PlanAction::Update && crate::provenance::registry_update(source);
    let Some(installed) = req.installed.as_ref().filter(|_| windowed) else {
        return Ok(());
    };
    // An installed manifest the store cannot read leaves only the re-pointing check, said in the
    // server's log (plans run in `finisherd`, whose stderr is its log, as fin-node's warnings).
    let path = base.join(&installed.dir).join(MANIFEST_FILE);
    let Some((from, prev)) = std::fs::read(&path)
        .ok()
        .and_then(|b| commands_of_manifest(&b))
    else {
        eprintln!(
            "finisherd: plugin plan: {id} {version}: the installed {}'s manifest cannot be read, so its command names are not held to the alias window (re-pointing still is)",
            installed.version
        );
        return Ok(());
    };
    let changes = window(&from, &prev_sets(&prev), &m.version, next, None);
    if changes.is_empty() {
        return Ok(());
    }
    Err(refused(renamed_refusal(
        &id,
        &version,
        &from.to_string(),
        &changes,
    )))
}
