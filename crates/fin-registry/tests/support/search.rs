//! Registries in search tests: a published legacy package, targets forged beside it with any
//! custom metadata, and the host that searches them.

use std::path::PathBuf;

use fin_plugin_api::{Platform, host_api, host_features};
use fin_registry::editor::SigningKey;
use fin_registry::registry::{Registry, RegistryConfig, RootSource};
use fin_registry::search::{HostCaps, Listing};
use fin_registry::tuf::sha256_hex;
use serde_json::{Value, json};

use super::tuf::Reg;

pub fn this_host() -> HostCaps {
    HostCaps {
        features: host_features(),
        host_api: host_api(),
        // As the plan's validation context (`support::plans::ctx`).
        platform: Some(Platform::LinuxX64),
        // As the plan's: unknown, so nothing is marked for it.
        node: None,
    }
}

/// Adds the registry of `r` as `team` and refreshes it.
pub fn added(r: &Reg) -> Registry {
    let sha = sha256_hex(&r.b.first_root_bytes().unwrap());
    let base: PathBuf = r.tmp.path().join("server/plugins");
    let cfg = RegistryConfig {
        id: "team".into(),
        path: r.repo.clone(),
        root_sha256: sha.clone(),
    };
    let mut reg = Registry::add(&base, cfg, RootSource::Sha256(sha)).unwrap();
    reg.refresh(r.clock.as_ref()).unwrap();
    reg
}

/// Signs, beside `@acme/legacy` 1.0.0 (published first), a target `acme/<name>/<version>.finpkg`
/// whose custom metadata is the legacy one's with `custom` set over it: search reads nothing else.
pub fn forge(r: &mut Reg, key: &SigningKey, name: &str, version: &str, custom: Value) {
    let mut role = r.b.role("acme").unwrap().clone();
    let real = role
        .targets
        .iter()
        .find(|(n, _)| n.raw() == "acme/legacy/1.0.0.finpkg")
        .map(|(_, t)| t.clone())
        .unwrap();
    let mut t = real;
    t.custom.insert("id".into(), json!(format!("@acme/{name}")));
    t.custom.insert("version".into(), json!(version));
    for (k, v) in custom.as_object().unwrap() {
        t.custom.insert(k.clone(), v.clone());
    }
    let target = format!("acme/{name}/{version}.finpkg");
    role.targets
        .insert(tough::TargetName::new(target).unwrap(), t);
    r.b.commit_unchecked_role("acme", role, std::slice::from_ref(key))
        .unwrap();
}

/// A registry with `@acme/legacy` 1.0.0 published and the key of `acme`.
pub fn with_legacy() -> (Reg, SigningKey) {
    let mut r = Reg::new(None);
    let acme = r.publisher("acme");
    r.b.publish(&r.pkg("@acme/legacy", "1.0.0"), &acme).unwrap();
    (r, acme)
}

pub fn by_id<'a>(all: &'a [Listing], id: &str) -> &'a Listing {
    all.iter()
        .find(|l| l.id == id)
        .unwrap_or_else(|| panic!("{id} is not listed"))
}
