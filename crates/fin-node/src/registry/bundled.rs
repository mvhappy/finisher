//! `Registry`'s bundled-plugin calls (8A plan Task 10): the compiled-in list, and the check of
//! the app's resources folder against it. A bundled plugin is planned through `plan` with
//! `source: {kind: "bundled", root}`; the hash it must match is the one compiled into this
//! binary, looked up here by id, never one the caller passes. Same worker thread and promise
//! discipline as the other calls.

use std::path::PathBuf;

use napi::bindgen_prelude::*;
use napi_derive::napi;

use super::{Registry, on_worker};
use crate::bundled::{self, Entry};
use crate::encode;
use fin_plugin_api::permission::{Permission, diff};

#[napi]
impl Registry {
    /// The bundled plugins compiled into this binary: `[{ id, version, treeHash }]` JSON.
    #[napi(catch_unwind)]
    pub fn bundled_list(&self) -> Result<String> {
        let list: Vec<Entry> = self.inner.bundled_entries();
        encode(&list)
    }

    /// `verified` when this binary's compiled-in hashes cover the bundled executables (built from
    /// an assembled `FIN_BUNDLED_NATIVE_DIR`, 8C Decision 18), else `unverified` (a dev or test
    /// build).
    #[napi(catch_unwind)]
    pub fn bundled_executables(&self) -> String {
        bundled::executables().into()
    }

    /// What `new_json` asks for beyond `old_json` (each a JSON list of permissions):
    /// fin-plugin-api's `PermissionDiff` JSON. A bundled rebuild of the installed version is
    /// planned as an install, whose plan diffs against nothing; the host diffs it against the
    /// installed grants here for the person's notice (owner decision 2026-11-30, Gitea #877).
    #[napi(catch_unwind)]
    pub fn permission_diff(&self, old_json: String, new_json: String) -> Result<String> {
        let parse = |what: &str, json: &str| {
            serde_json::from_str::<Vec<Permission>>(json).map_err(|e| super::bad_request(what, e))
        };
        let (old, new) = (
            parse("the installed permissions", &old_json)?,
            parse("the new permissions", &new_json)?,
        );
        encode(&diff(&old, &new))
    }

    /// fin-registry's `permissions_digest` of `perms_json` (a JSON list of permissions): the digest
    /// a registry signs for a version's permissions, computed here from what a plugin was granted,
    /// so a refresh compares an update with the grants, not with the index's word for them (#877).
    #[napi(catch_unwind)]
    pub fn permissions_digest(&self, perms_json: String) -> Result<String> {
        let perms = serde_json::from_str::<Vec<Permission>>(&perms_json)
            .map_err(|e| super::bad_request("the permissions", e))?;
        Ok(fin_registry::target::permissions_digest(&perms))
    }

    /// Re-hashes each bundled plugin's tree under `root` and compares it with the compiled-in
    /// hashes: `[{ id, version, treeHash, ok, code?, reason?, omitted? }]` JSON (`code` is
    /// `PLUGIN_BUNDLED_MISMATCH` when `ok` is false; `reason` is `missing`, `unreadable`,
    /// `treeHash` or `executable`; `omitted`: an unverified build's native package with no
    /// executable for this platform). Nothing is installed or changed.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn bundled_verify<'e>(&self, env: &'e Env, root: String) -> Result<Object<'e>> {
        let inner = self.inner.clone();
        on_worker(env, &self.worker, move || {
            encode(&bundled::verify(
                &PathBuf::from(root),
                &inner.bundled_entries(),
            ))
        })
    }
}

#[cfg(feature = "test-hooks")]
#[napi]
impl Registry {
    /// Test builds only: replaces the compiled-in list (`[{ id, version, treeHash }]` JSON)
    /// for this `Registry`, or restores it with `null`.
    #[napi(catch_unwind)]
    pub fn set_bundled_for_test(&self, list_json: Option<String>) -> Result<()> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Row {
            id: String,
            version: String,
            #[serde(default)]
            tree_hash: Option<String>,
            #[serde(default)]
            rest_hash: Option<String>,
        }
        let list = match list_json {
            None => None,
            Some(s) => Some(
                serde_json::from_str::<Vec<Row>>(&s)
                    .map_err(|e| super::bad_request("the bundled list", e))?
                    .into_iter()
                    .map(|r| Entry {
                        id: r.id,
                        version: r.version,
                        tree_hash: r.tree_hash,
                        rest_hash: r.rest_hash,
                    })
                    .collect(),
            ),
        };
        *self
            .inner
            .bundled_override
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = list;
        Ok(())
    }
}
