//! The host's mount points (`src/mounts.rs`, review 7D codexo-16 A1). The crate is a napi
//! `cdylib`, so this includes the napi-free module by path.

#[path = "../src/mounts.rs"]
mod mounts;

#[cfg(target_os = "macos")]
#[test]
fn macos_lists_the_root_and_the_data_volume() {
    let points = mounts::mount_points_of_host().expect("getfsstat");
    assert!(points.iter().any(|p| p == "/"), "{points:?}");
    assert!(
        points.iter().any(|p| p == "/System/Volumes/Data"),
        "{points:?}"
    );
}

#[cfg(not(target_os = "macos"))]
#[test]
fn elsewhere_the_table_is_not_read_here() {
    assert_eq!(
        mounts::mount_points_of_host().unwrap_err().kind(),
        std::io::ErrorKind::Unsupported
    );
}
