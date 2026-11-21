//! The `plugin` input of a request (sp8 §16.1; sp8b Task 16): which grant is the package, the
//! data directory, the models, the GPU nodes and the system roots.

use std::path::{Path, PathBuf};

use fin_jobhost::spawner::SpawnRequest;
use fin_jobs::FileMode;

use super::{MODELS_DIR, covered, is_plugin_data, is_render_node, refuse, tmp};
use crate::inputs::{PluginData, PluginInput};
use crate::policy::{DeviceAccess, DeviceRule, under};

/// The `plugin` input of a request (sp8 §16.1; sp8b Task 16's grants): `cwd` is the call's or
/// job's directory, the one `read` grant inside `<serverData>/plugins/store/` the package, and
/// at most one plugin data directory (one of [`PLUGIN_DATA_ROOTS`], read or read-write).
/// `system` is the profile's own system read roots ([`crate::data::plugin_system_resolved`],
/// passed in so the mapping stays pure): finisherd grants no system library (plan 7C Task 16,
/// decision A); the request's other `read` grants outside server data are added to it.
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
    for g in &req.grants {
        if g.path == tmp || covered(call_dir, g) {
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
            FileMode::Read if g.path.starts_with(&store) => {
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
    Ok(PluginInput {
        store_dir: store_dir.ok_or("no package directory in the plugin store is granted")?,
        runtime: vec![],
        system,
        onnx_runtime: None,
        models,
        call_dir: call_dir.clone(),
        tmp,
        plugin_data,
        gpu,
        memory_bytes: None,
        server_data: server_data.to_owned(),
        home: home.to_owned(),
    })
}
