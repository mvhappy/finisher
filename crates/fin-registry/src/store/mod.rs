//! The plugin store under `<server-data>/plugins/` (spec §5.1):
//!
//! ```text
//! store/@<publisher>/<name>/<version>-<treeHash>/     read-only after install
//! staging/<planId>/{plan.json, pkg/}                  verified, unpacked, not yet approved
//! data/@<publisher>/<name>/<projectId|_>/              the plugin's writable data
//! ```
//!
//! The store keeps no index: which version is installed, enabled and granted is `control.db`'s
//! (`finisherd`). A commit re-checks the plan's digest, expiry and acceptances, moves the
//! staged tree into the store, marks its files read-only and checks its tree hash there; on a
//! mismatch the tree is deleted (`PLAN_MISMATCH`). Nothing is executed.
//!
//! Every change is renames inside `store/@<publisher>/<name>/`, so an installed directory is
//! always whole: a commit moves its tree in as `.tmp-<planId>` and renames it into place (a
//! verified copy of the same tree is kept instead; a damaged one at the tree's own name is
//! moved aside as `.tmp-old-<rand>`, see `place.rs`); a removal renames the directory to
//! `.tmp-rm-<rand>` before deleting it. A tree is named and removed by its exact identity,
//! `(version, full tree hash)` (`tree.rs`): two trees of one version never touch each other.
//! `.tmp-*` directories are never installed ([`Store::installed_manifests`]) and
//! [`Store::sweep_store`] deletes those a crash or a failed deletion left behind. Commit,
//! remove and the sweeps of every `Store` on one folder in a process run one at a time; one
//! server owns its store (the server lock).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, SystemTime};

use fin_plugin_api::{LicenceClass, PluginId, PluginKind, classify};
use serde_json::json;

use crate::error::RegistryError;
use crate::package::tree_hash;
use crate::plan::checks;
use crate::plan::{Accept, InstallPlan, InstalledPlugin, PLAN_TTL_MS, is_plan_id, plan_digest};

mod place;
mod tree;

pub use tree::{FoundTree, StoreTree, TreeHashKind};

use tree::{remove_tree, set_read_only, subdirs};

/// A server's plugin directories.
#[derive(Debug, Clone)]
pub struct Store {
    base: PathBuf,
    /// Held by commit, remove and the sweeps.
    busy: Arc<Mutex<()>>,
}

/// A fresh suffix for a temporary name.
fn rand_suffix() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut h = blake3::Hasher::new();
    h.update(&COUNTER.fetch_add(1, Ordering::Relaxed).to_le_bytes());
    h.update(&std::process::id().to_le_bytes());
    let wall = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    h.update(&wall.to_le_bytes());
    h.finalize().to_hex()[..16].to_string()
}

/// The one lock of the store at `base` in this process: every handle [`Store::open`] makes on
/// it shares it, so two handles never place, remove or sweep at once (one server owns its
/// store across processes: the server lock). Keyed by the canonical path; a lock no handle
/// holds any more is dropped.
fn shared_lock(base: &Path) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Weak<Mutex<()>>>>> = OnceLock::new();
    let key = fs::canonicalize(base).unwrap_or_else(|_| base.to_path_buf());
    let mut locks = LOCKS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    locks.retain(|_, w| w.strong_count() > 0);
    if let Some(lock) = locks.get(&key).and_then(Weak::upgrade) {
        return lock;
    }
    let lock = Arc::new(Mutex::new(()));
    locks.insert(key, Arc::downgrade(&lock));
    lock
}

fn mkdirs(p: &Path) -> Result<(), RegistryError> {
    fs::create_dir_all(p).map_err(|e| RegistryError::io("mkdir", p, e))
}

fn plan_missing(plan_id: &str) -> RegistryError {
    RegistryError::new(
        "PLAN_EXPIRED",
        format!("no plan {plan_id:?}: it expired or was never made"),
        json!({ "reason": "missing" }),
    )
    .with_fix("make a new plan")
}

impl Store {
    /// The store at `base` (`<server-data>/plugins`), creating its directories.
    pub fn open(base: &Path) -> Result<Store, RegistryError> {
        let mut store = Store {
            base: base.to_path_buf(),
            busy: Arc::new(Mutex::new(())),
        };
        for d in [store.store_dir(), store.staging_dir(), store.data_root()] {
            mkdirs(&d)?;
        }
        store.busy = shared_lock(base);
        Ok(store)
    }

    pub fn base(&self) -> &Path {
        &self.base
    }

    pub fn staging_dir(&self) -> PathBuf {
        self.base.join("staging")
    }

    /// A fresh path in staging for a fetched package (`.tmp-fetch-<rand>.finpkg`): the caller
    /// removes it after the plan; the staging sweep removes one left behind.
    pub fn fetch_path(&self) -> PathBuf {
        self.staging_dir()
            .join(format!(".tmp-fetch-{}.finpkg", rand_suffix()))
    }

    fn store_dir(&self) -> PathBuf {
        self.base.join("store")
    }

    /// `pdata/`: `pdata/@pub/name/<project|_>/<holder>/` (sp8 §5.1, arch D53, #310).
    fn data_root(&self) -> PathBuf {
        self.base.join("pdata")
    }

    /// `data/@<publisher>/<name>/`, the layout before #310 (finisherd moves it at start).
    fn legacy_data_dir(&self, id: &PluginId) -> PathBuf {
        self.base
            .join("data")
            .join(format!("@{}", id.publisher()))
            .join(id.name())
    }

    /// `store/@<publisher>/<name>/`.
    fn plugin_root(&self, id: &PluginId) -> PathBuf {
        self.store_dir()
            .join(format!("@{}", id.publisher()))
            .join(id.name())
    }

    /// `pdata/@<publisher>/<name>/`: every project's and every holder's data of the plugin.
    pub fn data_dir(&self, id: &PluginId) -> PathBuf {
        self.data_root()
            .join(format!("@{}", id.publisher()))
            .join(id.name())
    }

    /// The plan `plan_id` as staged.
    pub fn plan(&self, plan_id: &str) -> Result<InstallPlan, RegistryError> {
        if !is_plan_id(plan_id) {
            return Err(plan_missing(plan_id));
        }
        let path = self.staging_dir().join(plan_id).join("plan.json");
        let bytes = fs::read(&path).map_err(|_| plan_missing(plan_id))?;
        serde_json::from_slice(&bytes)
            .map_err(|_| RegistryError::plan_mismatch("plan", "the staged plan does not decode"))
    }

    /// Installs the plan `plan_id` approved with `digest` and `accept` at `now` (Unix ms).
    pub fn commit(
        &self,
        plan_id: &str,
        digest: &str,
        accept: &Accept,
        now: u64,
    ) -> Result<InstalledPlugin, RegistryError> {
        let _busy = self.lock();
        let plan = self.plan(plan_id)?;
        let staged = self.staging_dir().join(plan_id);
        if plan_digest(&plan) != plan.digest || plan.plan_id != plan_id {
            let _ = fs::remove_dir_all(&staged);
            return Err(RegistryError::plan_mismatch(
                "plan",
                "the staged plan was changed",
            ));
        }
        if digest != plan.digest {
            return Err(RegistryError::plan_mismatch(
                "digest",
                "the digest is not this plan's",
            ));
        }
        if now >= plan.expires_at {
            let _ = fs::remove_dir_all(&staged);
            return Err(RegistryError::new(
                "PLAN_EXPIRED",
                format!("plan {plan_id} expired"),
                json!({ "reason": "expired", "expiresAt": plan.expires_at }),
            )
            .with_fix("make a new plan"));
        }
        check_codec_registry(&plan, &self.base)?;
        check_accept(&plan, accept)?;
        let id = PluginId::parse(&plan.plugin.id).map_err(|_| {
            RegistryError::plan_mismatch("plan", "the staged plan names no plugin id")
        })?;
        // Both name the store directory: parsed, never used raw.
        let version = semver::Version::parse(&plan.plugin.version).ok();
        let hex =
            plan.tree_hash.len() == 64 && plan.tree_hash.bytes().all(|b| b.is_ascii_hexdigit());
        let Some(version) = version.filter(|_| hex) else {
            let _ = fs::remove_dir_all(&staged);
            return Err(RegistryError::plan_mismatch(
                "plan",
                "the staged plan is malformed",
            ));
        };
        let root = self.plugin_root(&id);
        mkdirs(&root)?;
        let moving = root.join(format!(".tmp-{plan_id}"));
        let pkg = staged.join("pkg");
        fs::rename(&pkg, &moving).map_err(|e| RegistryError::io("rename", &pkg, e))?;
        let _ = fs::remove_dir_all(&staged);
        set_read_only(&moving, true)?;
        let have = tree_hash(&moving);
        if have.as_ref().ok() != Some(&plan.tree_hash) {
            remove_tree(&moving);
            return Err(RegistryError::plan_mismatch(
                "tree",
                "the staged files changed after the plan was made",
            ));
        }
        let placed = self.place(&root, &version, &moving, &plan.tree_hash)?;
        let name = placed.name;
        Ok(InstalledPlugin {
            id: plan.plugin.id.clone(),
            version: plan.plugin.version.clone(),
            kind: plan.plugin.kind,
            source: plan.source.kind,
            registry_id: plan.source.registry_id.clone(),
            permissions: plan
                .permissions
                .iter()
                .map(|p| p.permission.clone())
                .collect(),
            tree_hash: plan.tree_hash.clone(),
            target_sha256: plan.target_sha256.clone(),
            dir: format!("store/@{}/{}/{name}", id.publisher(), id.name()),
            commands: Vec::new(),
            created: placed.created,
        })
    }

    /// Deletes the plan `plan_id` and its staged files (a plan nobody will approve); `false`
    /// when there was none.
    pub fn discard(&self, plan_id: &str) -> bool {
        let _busy = self.lock();
        if !is_plan_id(plan_id) {
            return false;
        }
        let staged = self.staging_dir().join(plan_id);
        staged.exists() && fs::remove_dir_all(&staged).is_ok()
    }

    /// Deletes expired or unreadable plans (and half-built ones older than a plan's life);
    /// returns how many.
    pub fn sweep_staging(&self, now: u64) -> u32 {
        let _busy = self.lock();
        let mut n = 0;
        let Ok(entries) = fs::read_dir(self.staging_dir()) else {
            return 0;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let path = e.path();
            let gone = if name.starts_with(".tmp-") {
                let age = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| SystemTime::now().duration_since(t).ok());
                age.is_some_and(|a| a > Duration::from_millis(PLAN_TTL_MS))
            } else {
                self.plan(&name).map_or(true, |p| now >= p.expires_at)
            };
            if !gone {
                continue;
            }
            let removed = if path.is_dir() {
                fs::remove_dir_all(&path)
            } else {
                fs::remove_file(&path)
            };
            if removed.is_ok() {
                n += 1;
            }
        }
        n
    }

    /// Deletes every `.tmp-*` directory under `store/@<publisher>/<name>/` (a removal that
    /// failed half way, a tree moved aside, a commit interrupted between its renames) and the
    /// name and publisher directories left empty; returns how many temporary directories.
    pub fn sweep_store(&self) -> u32 {
        let _busy = self.lock();
        let mut n = 0;
        for publisher in subdirs(&self.store_dir()) {
            for name in subdirs(&publisher) {
                for dir in subdirs(&name) {
                    let temp = dir
                        .file_name()
                        .is_some_and(|f| f.to_string_lossy().starts_with(".tmp-"));
                    if temp {
                        remove_tree(&dir);
                        n += u32::from(!dir.exists());
                    }
                }
                let _ = fs::remove_dir(&name);
            }
            let _ = fs::remove_dir(&publisher);
        }
        n
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        self.busy.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// The plan's codec backends as `(id, licence)`, in manifest order.
fn backends(plan: &InstallPlan) -> Vec<(&str, &str)> {
    plan.licence
        .backends
        .iter()
        .map(|b| (b.id.as_str(), b.spdx.as_str()))
        .collect()
}

/// A plan with a copyleft codec backend installs only while the registry it was planned from is
/// still added under its id with the same pinned root (plan 8H Task 27): not after a removal, and
/// not from another registry added under the id since.
fn check_codec_registry(plan: &InstallPlan, base: &Path) -> Result<(), RegistryError> {
    let backends = backends(plan);
    let Some((i, (id, spdx))) = checks::first_copyleft(&backends) else {
        return Ok(());
    };
    let registry_id = plan.source.registry_id.as_deref().unwrap_or("");
    let now = crate::registry::Registry::added_root(base, registry_id);
    match (&plan.source.registry_root_sha256, now) {
        (Some(planned), Some(now)) if planned.eq_ignore_ascii_case(&now) => Ok(()),
        _ => Err(checks::codec_source_refused(i, id, spdx, registry_id)),
    }
}

fn check_accept(plan: &InstallPlan, accept: &Accept) -> Result<(), RegistryError> {
    if plan.licence.class == LicenceClass::Copyleft && !accept.copyleft {
        // The licence that makes it copyleft: the manifest's own, else the first codec backend's
        // held to the copyleft rules (named with its id).
        let backends = backends(plan);
        let (spdx, backend) = match checks::first_copyleft(&backends) {
            Some((_, (id, spdx))) if classify(&plan.licence.spdx) != LicenceClass::Copyleft => {
                (spdx, Some(id))
            }
            _ => (plan.licence.spdx.as_str(), None),
        };
        let mut details = json!({ "spdx": spdx });
        let what = match backend {
            Some(id) => {
                details["backend"] = json!(id);
                format!("its codec backend {id} is under {spdx}")
            }
            None => format!("it is under {spdx}"),
        };
        return Err(RegistryError::new(
            "COPYLEFT_NOT_ACCEPTED",
            format!("{}: {what}, a copyleft licence", plan.plugin.id),
            details,
        )
        .with_fix("accept the copyleft licence"));
    }
    let third_party = plan.plugin.kind == PluginKind::Code
        && crate::provenance::third_party_code(plan.source.kind);
    if third_party && !accept.third_party_code {
        return Err(RegistryError::new(
            "THIRD_PARTY_CODE_NOT_ACCEPTED",
            format!("{} is third-party code and runs unconfined", plan.plugin.id),
            json!({ "confined": false }),
        )
        .with_fix("accept third-party code after reading the warning"));
    }
    Ok(())
}
