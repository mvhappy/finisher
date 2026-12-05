//! [`fin_jobhost::resolve_program`] never runs a program from the current directory: a decoy
//! there loses to the one on `PATH`, even with `PATH` entries (empty, `.`) that would name the
//! current directory. Its own test binary, since it changes the process's directory and `PATH`.

use std::path::{Path, PathBuf};

const NAME: &str = if cfg!(windows) {
    "fin-decoy.exe"
} else {
    "fin-decoy"
};

fn tool(dir: &Path) -> PathBuf {
    let p = dir.join(NAME);
    std::fs::write(&p, b"").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    p
}

#[test]
fn a_decoy_in_the_current_directory_is_never_run() {
    let root = std::env::temp_dir().join(format!("fin-resolve-cwd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (cwd, real) = (root.join("cwd"), root.join("real"));
    std::fs::create_dir_all(&cwd).unwrap();
    std::fs::create_dir_all(&real).unwrap();
    tool(&cwd);
    std::env::set_current_dir(&cwd).unwrap();
    let path = std::env::join_paths([PathBuf::new(), PathBuf::from("."), real.clone()]).unwrap();
    // SAFETY: this binary's only test; no other thread reads the environment meanwhile.
    unsafe { std::env::set_var("PATH", &path) };
    let e = fin_jobhost::resolve_program(Path::new("fin-decoy")).unwrap_err();
    assert_eq!(
        e.kind(),
        std::io::ErrorKind::NotFound,
        "only the decoy exists"
    );
    let want = tool(&real);
    assert_eq!(
        fin_jobhost::resolve_program(Path::new("fin-decoy")).unwrap(),
        want
    );
    std::env::set_current_dir(std::env::temp_dir()).unwrap();
    let _ = std::fs::remove_dir_all(&root);
}
