//! The `plugin` input of a request (sp8 §16.1; sp8b Task 16): which grant is the package, the
//! data directory, the models, the GPU nodes and the system roots.

use std::path::{Path, PathBuf};

use fin_jobhost::spawner::{Role, SpawnRequest};
use fin_jobs::FileMode;

use super::helper::{JobFile, helper_job_dir, job_file};
use super::{MODELS_DIR, covered, env, is_plugin_data, is_render_node, refuse, tmp};
use crate::inputs::{PluginData, PluginInput};
use crate::policy::{DeviceAccess, DeviceRule, under};

/// The environment variable that names a plugin request's package (sp8b Task 16, decision G):
/// finisherd sets it on every plugin spawn, the mapping takes the `read` grant equal to it as
/// the package, and `prepare` removes it from the child's environment. A `@dev` row's package
/// is its own folder outside server data.
pub const PACKAGE_ENV: &str = "FIN_PLUGIN_PACKAGE";

/// The `plugin` input of a request (sp8 §16.1; sp8b Task 16's grants): `cwd` is the call's or
/// job's directory, the one `read` grant inside `<serverData>/plugins/store/` the package, and
/// at most one plugin data directory (one of [`PLUGIN_DATA_ROOTS`], read or read-write).
/// `system` is the profile's own system read roots ([`crate::data::plugin_system_resolved`],
/// passed in so the mapping stays pure): finisherd grants no system library (plan 7C Task 16,
/// decision A); the request's other `read` grants outside server data are added to it. A
/// helper's (`cwd` `<job>/helpers/<id>`) grants of its job's files are mapped one by one as the
/// worker profile maps them ([`job_file`]: a codec helper reads its request ring, writes its
/// reply ring and reads its source) into `jobRead` and `jobWrite`.
pub fn plugin_input(
    req: &SpawnRequest,
    server_data: &Path,
    home: &Path,
    system: &[PathBuf],
) -> Result<PluginInput, String> {
    let call_dir = &req.cwd;
    let jobs = under(server_data, "jobs");
    if !call_dir.starts_with(server_data) || call_dir == server_data || call_dir == &jobs {
        return Err(format!(
            "the call's directory {} is not one directory of server data",
            call_dir.display()
        ));
    }
    let tmp = tmp(req)?;
    let store = under(server_data, "plugins/store");
    let models_dir = under(server_data, MODELS_DIR);
    let mut store_dir = None;
    let mut models = Vec::new();
    let mut system = system.to_vec();
    let mut gpu = Vec::new();
    let mut plugin_data = None;
    let (mut job_read, mut job_write, mut job_dir) = (Vec::new(), Vec::new(), None);
    let package = env(req, PACKAGE_ENV).map(PathBuf::from);
    for g in &req.grants {
        if g.path == tmp || covered(call_dir, g) {
            continue;
        }
        if let Role::Helper { kind, id } = &req.role
            && g.path.starts_with(&jobs)
        {
            let dir = match &job_dir {
                Some(d) => d,
                None => job_dir.insert(helper_job_dir(call_dir, id, server_data)?),
            };
            match job_file(dir, *kind, id, g)? {
                JobFile::Read => job_read.push(g.path.clone()),
                JobFile::Write => job_write.push(g.path.clone()),
            }
            continue;
        }
        // A `@dev` row's folder (outside the store): only where the request names it. The
        // profile refuses it in a personal or sensitive folder.
        if package.as_ref() == Some(&g.path) && !g.path.starts_with(&store) {
            if g.mode != FileMode::Read {
                return Err(refuse(g, "the package is granted read-only"));
            }
            if g.path.starts_with(server_data)
                || server_data.starts_with(&g.path)
                || home.starts_with(&g.path)
            {
                return Err(refuse(
                    g,
                    "a developer folder is outside server data and holds neither it nor home",
                ));
            }
            if store_dir.replace(g.path.clone()).is_some() {
                return Err(refuse(g, "a second package directory"));
            }
            continue;
        }
        match g.mode {
            // `fs pluginData` (read or readWrite): finisherd's directory in server data.
            FileMode::Read | FileMode::ReadWrite if is_plugin_data(&g.path, server_data) => {
                let d = PluginData {
                    dir: g.path.clone(),
                    write: g.mode == FileMode::ReadWrite,
                };
                if plugin_data.replace(d).is_some() {
                    return Err(refuse(g, "a second plugin data directory"));
                }
            }
            FileMode::Read if g.path == store => {
                return Err(refuse(g, "the whole plugin store is no package"));
            }
            FileMode::Read if g.path.starts_with(&store) => {
                if package.as_ref().is_some_and(|p| p != &g.path) {
                    return Err(refuse(g, "not the package the request names"));
                }
                if store_dir.replace(g.path.clone()).is_some() {
                    return Err(refuse(g, "a second package directory in the store"));
                }
            }
            FileMode::Read if g.path.starts_with(call_dir) => {
                return Err(refuse(g, "only in/ of the call's directory is read"));
            }
            FileMode::Read if g.path.starts_with(&models_dir) => models.push(g.path.clone()),
            FileMode::Read if g.path.starts_with(server_data) => {
                return Err(refuse(
                    g,
                    "inside server data but not the plugin's package or a model",
                ));
            }
            FileMode::Read => system.push(g.path.clone()),
            FileMode::ReadWrite if is_render_node(&g.path) => gpu.push(DeviceRule {
                path: g.path.clone(),
                access: DeviceAccess::ReadWrite,
            }),
            _ => return Err(refuse(g, "not a place the plugin profile grants")),
        }
    }
    if let Some(p) = package.as_ref().filter(|p| store_dir.as_ref() != Some(*p)) {
        return Err(format!("{PACKAGE_ENV} {} is not granted read", p.display()));
    }
    Ok(PluginInput {
        store_dir: store_dir.ok_or("no package directory in the plugin store is granted")?,
        runtime: vec![],
        system,
        onnx_runtime: None,
        models,
        call_dir: call_dir.clone(),
        job_read,
        job_write,
        tmp,
        plugin_data,
        gpu,
        memory_bytes: None,
        server_data: server_data.to_owned(),
        home: home.to_owned(),
    })
}

#[cfg(all(test, unix))]
#[path = "package_tests.rs"]
mod package_tests;
