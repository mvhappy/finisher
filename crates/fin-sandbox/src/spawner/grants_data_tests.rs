//! The plugin data directory a `plugin` request may carry (audit PLUG-2): exactly one of
//! [`PLUGIN_DATA_ROOTS`]' directories, read or read-write, and nothing near it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use fin_jobhost::spawner::{PathGrant, Profile, Program, Qos, Role, SpawnRequest};
use fin_jobs::FileMode;

use super::*;
use crate::inputs::PluginInput;

const SD: &str = "/srv/fin";
const TMP: &str = "/srv/fin/plugins/tmp/0123456789abcdef0123456789abcdef";

fn g(p: &str, mode: FileMode) -> PathGrant {
    PathGrant {
        path: p.into(),
        mode,
    }
}

/// The `plugin` family's request (as in `grants.rs`' tests) plus `extra`.
fn input(extra: &[PathGrant]) -> Result<PluginInput, String> {
    let mut grants = vec![
        g(TMP, FileMode::ReadWrite),
        g(
            "/srv/fin/plugins/store/@acme/tool/1.0.0-abc",
            FileMode::Read,
        ),
        g("/opt/node/bin/node", FileMode::Read),
    ];
    grants.extend(extra.iter().cloned());
    let req = SpawnRequest {
        role: Role::Worker,
        profile: Profile::Plugin,
        family: "plugin".into(),
        program: Program::Bundled("node".into()),
        args: vec![],
        env: vec![(OsString::from("TMPDIR"), OsString::from(TMP))],
        cwd: TMP.into(),
        grants,
        qos: Qos::Normal,
        label: "t".into(),
        limits: Default::default(),
    };
    plugin_input(&req, Path::new(SD), Path::new("/home/u"), &[])
}

#[test]
fn the_plugin_data_root_maps_in_both_modes() {
    // `plugins/pdata/@pub/name/<project|_>/<holder>` (sp8 §5.1, arch D53, #310).
    for dir in [
        "/srv/fin/plugins/pdata/@acme/tool/p1/owner",
        "/srv/fin/plugins/pdata/@acme/tool/_/owner",
        "/srv/fin/plugins/pdata/@acme/tool/p1/session-01ABC",
        "/srv/fin/plugins/pdata/@acme/tool/p1/cred-mcp-01ABC",
    ] {
        for mode in [FileMode::ReadWrite, FileMode::Read] {
            let i = input(&[g(dir, mode)]).unwrap_or_else(|e| panic!("{dir} {mode:?}: {e}"));
            let write = mode == FileMode::ReadWrite;
            assert_eq!(
                i.plugin_data,
                Some(PluginData {
                    dir: dir.into(),
                    write
                }),
                "{dir} {mode:?}"
            );
            // The profile places it: written with readWrite, else read.
            let policy = crate::profile::plugin(&i).unwrap();
            assert_eq!(policy.write.contains(&PathBuf::from(dir)), write, "{dir}");
            let crate::policy::ReadPolicy::Only(read) = &policy.read else {
                panic!("the plugin profile reads only its list");
            };
            assert_eq!(read.contains(&PathBuf::from(dir)), !write, "{dir}");
        }
    }
}

#[test]
fn only_the_exact_plugin_data_directories_are_granted() {
    // Never a data root itself, a level above or below, a non-`@` publisher, a `..`, another
    // place under `plugins/`, a write-only grant or two data directories.
    for bad in [
        vec![g("/srv/fin/plugins/pdata", FileMode::ReadWrite)],
        vec![g("/srv/fin/plugins/pdata/@acme/tool", FileMode::ReadWrite)],
        vec![g(
            "/srv/fin/plugins/pdata/@acme/tool/p1",
            FileMode::ReadWrite,
        )],
        vec![g(
            "/srv/fin/plugins/pdata/acme/tool/p1/owner",
            FileMode::ReadWrite,
        )],
        vec![g(
            "/srv/fin/plugins/pdata/@acme/tool/p1/owner/x",
            FileMode::Read,
        )],
        vec![g(
            "/srv/fin/plugins/pdata/@acme/tool/../p1/owner",
            FileMode::Read,
        )],
        vec![g("/srv/fin/plugins/pdata/@acme/tool/p1/..", FileMode::Read)],
        // Names finisherd never writes (review of #310).
        vec![g(
            "/srv/fin/plugins/pdata/@acme/tool/p1/session bad",
            FileMode::ReadWrite,
        )],
        vec![g(
            "/srv/fin/plugins/pdata/@acme/tool/p1/.x",
            FileMode::ReadWrite,
        )],
        vec![g(
            "/srv/fin/plugins/pdata/@/tool/p1/owner",
            FileMode::ReadWrite,
        )],
        // The layouts before #310 are no data root any more.
        vec![g(
            "/srv/fin/plugins/data/@acme/tool/p1",
            FileMode::ReadWrite,
        )],
        vec![g(
            "/srv/fin/plugins/authdata/@acme/tool/p1/agent.k.3",
            FileMode::ReadWrite,
        )],
        vec![g(
            "/srv/fin/plugins/tmp/@acme/tool/p1/owner",
            FileMode::ReadWrite,
        )],
        vec![g(
            "/srv/fin/plugins/pdata/@acme/tool/p1/owner",
            FileMode::Write,
        )],
        vec![
            g(
                "/srv/fin/plugins/pdata/@acme/tool/p1/owner",
                FileMode::ReadWrite,
            ),
            g(
                "/srv/fin/plugins/pdata/@acme/tool/p1/session-a",
                FileMode::ReadWrite,
            ),
        ],
    ] {
        assert!(input(&bad).is_err(), "{bad:?}");
    }
}

/// The request 8B's `plugin` family sends (sp8b Task 4; `apps/finisherd/src/plugins/host/`,
/// whose test pins the same shape): `cwd` and `TMPDIR` its key's private temp under
/// `<serverData>/plugins/tmp/`, the package as the one store grant, the Node runtime read
/// outside server data, and no data directory without `fs pluginData` (with it, the cases
/// above; audit PLUG-2, #310).
#[test]
fn the_plugin_familys_request_maps_onto_the_plugin_input() {
    let i = input(&[]).unwrap();
    assert_eq!(
        i.store_dir,
        Path::new("/srv/fin/plugins/store/@acme/tool/1.0.0-abc")
    );
    assert_eq!(i.tmp, Path::new(TMP));
    assert_eq!(i.call_dir, Path::new(TMP));
    assert_eq!(i.system, [PathBuf::from("/opt/node/bin/node")]);
    assert_eq!(i.plugin_data, None);
}
