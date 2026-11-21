//! The package a `plugin` request names (sp8b Task 16, decision G): `FIN_PLUGIN_PACKAGE` picks
//! the `read` grant that is the package, in the store or (a `@dev` row) outside server data.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use fin_jobhost::spawner::{PathGrant, Profile, Program, Qos, Role, SpawnRequest};
use fin_jobs::FileMode;

use super::*;

const SD: &str = "/srv/fin";
const TMP: &str = "/srv/fin/plugins/tmp/0123456789abcdef0123456789abcdef";
const STORE_PKG: &str = "/srv/fin/plugins/store/@acme/tool/1.0.0-abc";
const DEV: &str = "/work/acme-tool";

fn g(p: &str, mode: FileMode) -> PathGrant {
    PathGrant {
        path: p.into(),
        mode,
    }
}

fn input(package: Option<&str>, grants: &[PathGrant]) -> Result<PluginInput, String> {
    let mut all = vec![
        g(TMP, FileMode::ReadWrite),
        g("/opt/node/bin/node", FileMode::Read),
    ];
    all.extend(grants.iter().cloned());
    let mut env = vec![(OsString::from("TMPDIR"), OsString::from(TMP))];
    env.extend(package.map(|p| (OsString::from(PACKAGE_ENV), OsString::from(p))));
    let req = SpawnRequest {
        role: Role::Worker,
        profile: Profile::Plugin,
        family: "plugin".into(),
        program: Program::Bundled("node".into()),
        args: vec![],
        env,
        cwd: TMP.into(),
        grants: all,
        qos: Qos::Normal,
        label: "t".into(),
        limits: Default::default(),
    };
    plugin_input(&req, Path::new(SD), Path::new("/home/u"), &[])
}

#[test]
fn the_named_store_package_is_the_package() {
    let i = input(Some(STORE_PKG), &[g(STORE_PKG, FileMode::Read)]).unwrap();
    assert_eq!(i.store_dir, PathBuf::from(STORE_PKG));
    // Without the variable, the store grant is the package as before.
    let i = input(None, &[g(STORE_PKG, FileMode::Read)]).unwrap();
    assert_eq!(i.store_dir, PathBuf::from(STORE_PKG));
}

#[test]
fn a_dev_rows_folder_outside_server_data_is_the_package() {
    let i = input(Some(DEV), &[g(DEV, FileMode::Read)]).unwrap();
    assert_eq!(i.store_dir, PathBuf::from(DEV));
    assert!(
        !i.system.contains(&PathBuf::from(DEV)),
        "the package is not a system root"
    );
    // Not named: the same grant is only a system read root, and there is no package.
    assert!(input(None, &[g(DEV, FileMode::Read)]).is_err());
}

#[test]
fn a_named_package_that_is_not_granted_or_is_misplaced_is_refused() {
    for (package, grants) in [
        // Named but not granted, or granted writable.
        (DEV, vec![]),
        (DEV, vec![g(DEV, FileMode::ReadWrite)]),
        // Inside server data but not the store; server data itself; a parent of it or of home.
        (
            "/srv/fin/jobs/x",
            vec![g("/srv/fin/jobs/x", FileMode::Read)],
        ),
        ("/srv/fin", vec![g("/srv/fin", FileMode::Read)]),
        ("/srv", vec![g("/srv", FileMode::Read)]),
        ("/home", vec![g("/home", FileMode::Read)]),
        ("/", vec![g("/", FileMode::Read)]),
        // The whole store, named or not.
        (
            "/srv/fin/plugins/store",
            vec![g("/srv/fin/plugins/store", FileMode::Read)],
        ),
        // A store package other than the one named, beside the named dev folder.
        (
            DEV,
            vec![g(DEV, FileMode::Read), g(STORE_PKG, FileMode::Read)],
        ),
    ] {
        assert!(
            input(Some(package), &grants).is_err(),
            "{package} {grants:?}"
        );
    }
    // The whole store without the variable (the request names no package) too.
    assert!(input(None, &[g("/srv/fin/plugins/store", FileMode::Read)]).is_err());
}
