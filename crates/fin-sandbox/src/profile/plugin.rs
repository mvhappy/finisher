//! The `plugin` profile (sp8 §16.1; plan 7C Decisions 9 and 21).
//!
//! Reads: the plugin's store directory, the runtime, system libraries, ONNX Runtime, the
//! manifest's model files and the call's `in/`. Writes: the call's `out/`, the per-project
//! plugin data directory with `fs pluginData readWrite`, a private temp. The whole store is
//! protected (read-only, never linkable). No network, no pathname socket; GPU nodes only with
//! the `gpu` grant and never `/dev/dri/card*`; server data, the sensitive home paths and the
//! user's document folders (macOS: TCC-protected) denied. Limits of sp8 §3.3. A helper's own
//! files of its job (`jobRead`, `jobWrite`): one rule per file, inside the jobs directory, on
//! Linux only (Seatbelt's subpath is wider than a file, and Windows maps no helper; as the
//! worker profile's helper).

use std::path::{Path, PathBuf};

use super::{finish, inside, not_over, not_under, path, paths, personal_folders, sensitive_home};
use crate::error::PolicyError;
use crate::inputs::PluginInput;
use crate::policy::{Limits, Net, Os, Profile, ReadPolicy, SandboxPolicy, under};

pub const PROCESSES: u32 = 8;
pub const OPEN_FILES: u32 = 1024;
pub const DEFAULT_MEMORY: u64 = 2 << 30;
pub const MAX_MEMORY: u64 = 16 << 30;

pub fn plugin(i: &PluginInput) -> Result<SandboxPolicy, PolicyError> {
    plugin_on(Os::current(), i)
}

fn is_card_node(p: &Path) -> bool {
    p.parent().is_some_and(|d| d.ends_with("dev/dri"))
        && p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("card"))
}

pub fn plugin_on(os: Os, i: &PluginInput) -> Result<SandboxPolicy, PolicyError> {
    for (field, p) in [
        ("storeDir", &i.store_dir),
        ("callDir", &i.call_dir),
        ("tmp", &i.tmp),
        ("serverData", &i.server_data),
        ("home", &i.home),
    ] {
        path(field, p)?;
    }
    paths("runtime", &i.runtime)?;
    paths("system", &i.system)?;
    paths("onnxRuntime", &i.onnx_runtime)?;
    paths("models", &i.models)?;
    paths("jobRead", &i.job_read)?;
    paths("jobWrite", &i.job_write)?;
    if !(i.job_read.is_empty() && i.job_write.is_empty()) {
        if os != Os::Linux {
            return Err(PolicyError::input(
                "jobRead",
                "a helper's job files are mapped on Linux only (one rule per file)",
            ));
        }
        let jobs = under(&i.server_data, "jobs");
        for p in &i.job_read {
            inside("jobRead", p, &jobs)?;
        }
        for p in &i.job_write {
            inside("jobWrite", p, &jobs)?;
            let ring = p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                fin_jobs::HelperKind::worker_ring_owner(&format!("out/{n}")).is_some()
            });
            if ring && p.parent().is_some_and(|d| d.ends_with("out")) {
                return Err(PolicyError::input(
                    "jobWrite",
                    format!("{} is a codec request ring (the worker's)", p.display()),
                ));
            }
        }
    }
    paths("pluginData.dir", i.plugin_data.iter().map(|d| &d.dir))?;
    paths("gpu", i.gpu.iter().map(|d| &d.path))?;
    if let Some(d) = i.gpu.iter().find(|d| is_card_node(&d.path)) {
        return Err(PolicyError::input(
            "gpu",
            format!("{} is a display node (only render nodes)", d.path.display()),
        ));
    }
    let memory = i.memory_bytes.unwrap_or(DEFAULT_MEMORY);
    if memory == 0 || memory > MAX_MEMORY {
        return Err(PolicyError::input(
            "memoryBytes",
            format!("{memory} is outside 1 B..16 GiB"),
        ));
    }

    let store = under(&i.server_data, "plugins/store");
    // The package: in the store, or a `@dev` row's own folder (sp8b Task 16, decision G),
    // which is outside server data, holds neither it nor home, and is no personal or sensitive
    // folder (it is read-only to the plugin as the store is).
    if i.store_dir == store {
        return Err(PolicyError::input(
            "storeDir",
            "the whole plugin store is no package",
        ));
    }
    if !i.store_dir.starts_with(&store) {
        if i.store_dir.starts_with(&i.server_data) {
            inside("storeDir", &i.store_dir, &store)?;
        }
        not_over(
            "storeDir",
            [&i.store_dir],
            &[i.home.clone(), i.server_data.clone()],
        )?;
    }
    let mut home_deny = sensitive_home(os, &i.home);
    home_deny.extend(personal_folders(os, &i.home));
    let mut deny = vec![i.server_data.clone()];
    deny.extend(home_deny.iter().cloned());

    // The runtime and system libraries are never in server data; the call's files, the
    // models and the plugin's data may be (holes), but no grant is in a personal folder.
    not_under("runtime", &i.runtime, &deny)?;
    not_under("system", &i.system, &deny)?;
    not_under("onnxRuntime", &i.onnx_runtime, &deny)?;
    // Nor does a read root hold home or server data (a grant of `/` would undo the denials
    // beneath it; plan 7C Task 16, decision A).
    let guarded = [i.home.clone(), i.server_data.clone()];
    not_over("runtime", &i.runtime, &guarded)?;
    not_over("system", &i.system, &guarded)?;
    not_over("onnxRuntime", &i.onnx_runtime, &guarded)?;
    not_under("models", &i.models, &home_deny)?;
    not_under("storeDir", [&i.store_dir], &home_deny)?;
    not_under("callDir", [&i.call_dir], &home_deny)?;
    not_under("tmp", [&i.tmp], &home_deny)?;
    not_under(
        "pluginData.dir",
        i.plugin_data.iter().map(|d| &d.dir),
        &home_deny,
    )?;
    let in_store = |field: &str, p: &PathBuf| -> Result<(), PolicyError> {
        if p.starts_with(&store) {
            Err(PolicyError::input(field, "the plugin store is read-only"))
        } else {
            Ok(())
        }
    };
    in_store("callDir", &i.call_dir)?;
    in_store("tmp", &i.tmp)?;

    let mut read: Vec<PathBuf> = vec![i.store_dir.clone(), i.call_dir.join("in")];
    read.extend(i.runtime.iter().cloned());
    read.extend(i.system.iter().cloned());
    read.extend(i.onnx_runtime.iter().cloned());
    read.extend(i.models.iter().cloned());
    read.extend(i.job_read.iter().cloned());
    let mut write = vec![i.call_dir.join("out"), i.tmp.clone()];
    write.extend(i.job_write.iter().cloned());
    if let Some(d) = &i.plugin_data {
        if d.write {
            write.push(d.dir.clone())
        } else {
            read.push(d.dir.clone())
        }
    }

    finish(SandboxPolicy {
        profile: Profile::Plugin,
        write,
        read: ReadPolicy::Only(read),
        // A helper's job files: one regular file per rule, never a directory beneath; those in
        // `out/` (its rings) with one link each, so no written file is another name of the
        // request ring.
        files: i.job_read.iter().chain(&i.job_write).cloned().collect(),
        one_link: i
            .job_read
            .iter()
            .chain(&i.job_write)
            .filter(|f| f.parent().is_some_and(|d| d.ends_with("out")))
            .cloned()
            .collect(),
        protect: vec![store],
        deny_read: deny,
        unix_sockets: vec![],
        net: Net::None,
        // macOS: the (empty) allow-list denies `tccd` and the Apple Events service (sp8 §3.2).
        mach: crate::data::mach(os, Profile::Plugin),
        devices: i.gpu.clone(),
        limits: Limits {
            processes: Some(PROCESSES),
            memory: Some(memory),
            open_files: Some(OPEN_FILES),
            wall_ms: None,
        },
    })
}

/// A `@dev` row's package against the home folders the profile denies, with their links
/// resolved (the review of sp8b Task 16): `Documents` linked to a folder on another volume
/// must not let a package there pass the lexical check of [`plugin`]. A package in the store
/// passes. Reads the file system; `prepare` and finisherd's load check both call it.
pub fn dev_package_check(
    os: Os,
    store_dir: &Path,
    server_data: &Path,
    home: &Path,
) -> Result<(), PolicyError> {
    if store_dir.starts_with(under(server_data, "plugins/store")) {
        return Ok(());
    }
    let mut denied = sensitive_home(os, home);
    denied.extend(personal_folders(os, home));
    // A folder that does not exist is skipped; one that cannot be resolved for another reason
    // refuses the package (fail closed), as does a package that cannot be resolved.
    let mut real = Vec::new();
    for d in &denied {
        match resolved(d) {
            Ok(r) => real.push(r),
            // Absent, not merely unresolvable: a dangling link is an entry that exists.
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound
                    && std::fs::symlink_metadata(d).is_err() => {}
            Err(e) => {
                return Err(PolicyError::input(
                    "storeDir",
                    format!("{} cannot be resolved: {e}", d.display()),
                ));
            }
        }
    }
    let pkg = resolved(store_dir).map_err(|e| {
        PolicyError::input(
            "storeDir",
            format!("{} cannot be resolved: {e}", store_dir.display()),
        )
    })?;
    // Neither inside a resolved denied folder nor holding one (a `Documents` linked into the
    // package would be granted with it).
    not_under("storeDir", [&pkg], &real)?;
    not_over("storeDir", [&pkg], &real)
}

/// `p` with its links resolved, in the plain spelling the profile's paths use (Windows'
/// `canonicalize` answers `\\?\C:\…`, which would compare unequal to `C:\…`).
fn resolved(p: &Path) -> std::io::Result<PathBuf> {
    let r = std::fs::canonicalize(p)?;
    let s = r.to_string_lossy();
    Ok(match s.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => r,
    })
}
