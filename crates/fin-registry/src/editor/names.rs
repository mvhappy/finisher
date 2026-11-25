//! The publish gate on command names (#727, the owner's decisions (a) and (b) on #550): a new
//! version of a plugin is compared with every version of it this registry has published.
//!
//! - **History**: every published version counts, yanked ones too (a yanked version may still be
//!   installed, and a host's record holds its names): their name sets
//!   ([`fin_plugin_api::command_history::sets_of`], oldest first) and the version before the new
//!   one, the highest published version lower than it, yanked or not.
//! - **First publish**: with no earlier version there is nothing to compare; the manifest's own
//!   validation is the whole check. A version lower than every published one has no version
//!   before it: re-pointing is checked against every set. Any version with a higher published
//!   one (a backport) is also held to the window against the next higher version.
//! - **Refusals**: `PLUGIN_COMMAND_REPOINTED` (a spelling of one set offered for another
//!   command), then `PLUGIN_COMMAND_RENAMED` (the window against the version before, `noAlias`
//!   included; a spelling any earlier version retired is never revived), and a version lower
//!   than a published one (a backport) must also let the next higher one follow it under the
//!   window. The host checks the same at install and update (`plan`, the host's record):
//!   a registry or a local file can skip this gate, the host cannot be skipped.
//! - **Removals** (#747): a command gone with all its names is held to the retire window
//!   (`removedEarly` without a higher major, 0.x: minor), and the publisher may declare the
//!   removal (`removes`, `fin-plugin registry publish --removes <name>`), which then is not a
//!   rename without an alias; the declaration names exactly the commands that went
//!   (`notRemoved` otherwise). A version with no version before it declares nothing
//!   (`INVALID_REQUEST {field: removes, reason: noVersionBefore}`). Only this gate holds
//!   removals: the host's plan keeps them a `commandsRemoved` warning.
//!
//! The earlier manifests are read from the registry's own signed package files.

use std::io::Read;

use std::collections::BTreeSet;

use fin_plugin_api::command_history::{
    Gate, NameRefusal, commands_of_manifest, prev_sets, renamed_refusal, repointed,
    repointed_refusal, revived_since, sets_of, window,
};
use fin_plugin_api::{CommandContribution, MANIFEST_FILE, MAX_MANIFEST_BYTES, Manifest};
use semver::Version;
use serde_json::json;

use super::{EditorError, RepoBuilder};
use crate::tuf::custom;

/// One published version's commands.
struct Published {
    version: Version,
    commands: Vec<CommandContribution>,
}

fn refused(r: NameRefusal) -> EditorError {
    let mut e = EditorError::new(r.code, r.message, r.details);
    e.fix = Some(r.fix.into());
    e
}

/// The manifest's version and commands of the zip `bytes`.
fn commands_in(bytes: &[u8]) -> Option<(Version, Vec<CommandContribution>)> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let mut text = Vec::new();
    zip.by_name(MANIFEST_FILE)
        .ok()?
        .take(MAX_MANIFEST_BYTES as u64 + 1)
        .read_to_end(&mut text)
        .ok()?;
    commands_of_manifest(&text)
}

impl RepoBuilder {
    /// Every version of `m`'s plugin its publisher's role lists, oldest first.
    fn published(&self, m: &Manifest) -> Result<Vec<Published>, EditorError> {
        let publisher = m.id.publisher();
        // `<publisher>/<name>/<version>.finpkg` (`custom::package_target`).
        let prefix = format!("{publisher}/{}/", m.id.name());
        let Some(role) = self.st.roles.get(publisher) else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for (name, t) in &role.signed.targets {
            let name = name.raw();
            let rest = name.strip_prefix(&prefix).unwrap_or_default();
            if rest.contains('/') || !rest.ends_with(".finpkg") {
                continue;
            }
            let sha = hex::encode(t.hashes.sha256.as_ref());
            let p = self
                .targets_dir()
                .join(custom::consistent_target_path(name, &sha));
            let bytes = std::fs::read(&p).map_err(|e| EditorError::io("read", &p, e))?;
            let (version, commands) = commands_in(&bytes).ok_or_else(|| {
                EditorError::new(
                    "REGISTRY_INVALID",
                    format!("the published package {name} has no readable manifest"),
                    json!({ "reason": "package", "target": name }),
                )
            })?;
            out.push(Published { version, commands });
        }
        out.sort_by(|a, b| a.version.cmp(&b.version));
        Ok(out)
    }

    /// The gate: `m`, about to be published, against every published version of its plugin,
    /// with the commands its publisher declared it removes.
    pub(super) fn check_command_names(
        &self,
        m: &Manifest,
        removes: &BTreeSet<String>,
    ) -> Result<(), EditorError> {
        #[cfg(feature = "test-hooks")]
        if self.skip_name_gate {
            return Ok(());
        }
        let history = self.published(m)?;
        let before = history.iter().any(|p| p.version < m.version);
        if !removes.is_empty() && !before {
            return Err(EditorError::new(
                "INVALID_REQUEST",
                format!(
                    "{} {} has no published version before it, so it removes no command",
                    m.id, m.version
                ),
                json!({ "field": "removes", "reason": "noVersionBefore", "names": removes }),
            ));
        }
        if history.is_empty() {
            return Ok(());
        }
        let (id, version) = (m.id.to_string(), m.version.to_string());
        let next = &m.contributes.commands;
        let sets = sets_of(history.iter().map(|p| p.commands.as_slice()));
        let moved = repointed(&sets, next);
        if !moved.is_empty() {
            return Err(refused(repointed_refusal(&id, &version, &moved)));
        }
        // The version before: the window, `noAlias` included, and "never revived" against every
        // earlier version (a name removed with its command and brought back later included).
        let earlier: Vec<&Published> = history.iter().filter(|p| p.version < m.version).collect();
        if let Some(prev) = earlier.last() {
            let mut changes = window(
                &prev.version,
                &prev_sets(&prev.commands),
                &m.version,
                next,
                Some(Gate {
                    history: &sets,
                    removes,
                }),
            );
            for r in revived_since(earlier.iter().map(|p| p.commands.as_slice()), next) {
                if !changes.contains(&r) {
                    changes.push(r);
                }
            }
            if !changes.is_empty() {
                let from = prev.version.to_string();
                return Err(refused(renamed_refusal(&id, &version, &from, &changes)));
            }
        }
        // A backport: the next higher published version must still follow from it, or a host on
        // the backport could never update to that version (its plan holds it to the window).
        // Removals too (#747): a command of the backport the next version lacks must go only
        // where a retire may. `sets` holds that version, so this adds only `removedEarly`.
        if let Some(after) = history.iter().find(|p| p.version > m.version) {
            let none = BTreeSet::new();
            let changes = window(
                &m.version,
                &prev_sets(next),
                &after.version,
                &after.commands,
                Some(Gate {
                    history: &sets,
                    removes: &none,
                }),
            );
            if !changes.is_empty() {
                let from = after.version.to_string();
                return Err(refused(renamed_refusal(&id, &version, &from, &changes)));
            }
        }
        Ok(())
    }
}
