//! #52: a copy opened while the share (or drive) holding the original is unmounted is not a
//! move (spec 4 §3.7 "Project copies"). The unmount is injected: the share's mount point is a
//! folder the test marks as a mount root (`copies_mount_root_for_test`), and unmounting
//! unmarks it, leaving it an empty plain folder, as a Linux `/srv/nas` or a mount point in the
//! home folder stays behind.

use crate::integration_support;

use std::fs;

use fin_store::{OpenOptions, Store, project_file::network_for_test};
use integration_support::*;

#[test]
fn a_copy_opened_while_the_original_share_is_unmounted_is_refused_naming_the_share() {
    let mut e = env();
    let share = e.root.join("nas");
    fs::create_dir(&share).unwrap();
    fin_store::copies_mount_root_for_test(&share);
    network_for_test(Some(std::time::Duration::from_millis(1)));
    e.dir = share.join("My Project");
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/a.mov")]);
    a.close().unwrap();
    network_for_test(None);
    let copy = e.root.join("Copy of My Project");
    copy_dir(&e.dir, &copy);

    // Unmounted: the share's content is gone, its empty mount point stays (not right below a
    // mount base, so the parent rule alone took it for a renamed folder).
    let offline = e.root.join("offline");
    fs::rename(&e.dir, &offline).unwrap();
    fin_store::copies_unmount_for_test(&share);
    let err = e.try_open_at("a", &copy).unwrap_err();
    assert_eq!(err.code, "PROJECT_ORIGINAL_UNREACHABLE", "{err:?}");
    let shown = share.canonicalize().unwrap();
    assert_eq!(
        err.details["originalMount"].as_str(),
        Some(shown.to_str().unwrap())
    );
    assert_eq!(err.details["originalMountNetwork"], true);
    // The share's mount point is still there and readable: the parent rule alone passes, and
    // the detail says so (review D2).
    assert_eq!(err.details["originalParentReachable"], true);
    let fix = err.fix.as_deref().unwrap();
    assert!(fix.contains("mount the share at"), "{fix}");
    assert!(fix.contains(shown.to_str().unwrap()), "{fix}");
    assert!(fix.contains("relocate"), "{fix}");
    assert!(err.message.contains("is not mounted"), "{}", err.message);

    // Mounted again: the original is still the project's folder, and the copy is a copy.
    fs::rename(&offline, &e.dir).unwrap();
    fin_store::copies_mount_root_for_test(&share);
    drop(e.try_open_at("a", &e.dir).unwrap());
    assert_eq!(e.try_open_at("a", &copy).unwrap_err().code, "PROJECT_COPY");
}

/// A local drive (not network storage) is named as a drive.
#[test]
fn an_unmounted_drive_is_named_as_a_drive() {
    let mut e = env();
    let drive = e.root.join("drive");
    fs::create_dir(&drive).unwrap();
    fin_store::copies_mount_root_for_test(&drive);
    e.dir = drive.join("My Project");
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/a.mov")]);
    a.close().unwrap();
    let copy = e.root.join("Copy");
    copy_dir(&e.dir, &copy);
    fs::rename(&e.dir, e.root.join("offline")).unwrap();
    fin_store::copies_unmount_for_test(&drive);
    let err = e.try_open_at("a", &copy).unwrap_err();
    assert_eq!(err.code, "PROJECT_ORIGINAL_UNREACHABLE", "{err:?}");
    assert_eq!(err.details["originalMountNetwork"], false);
    assert!(err.fix.as_deref().unwrap().contains("mount the drive at"));
    // The person says it moved: relocated, and recorded on the copy's own mount.
    let opts = OpenOptions {
        relocate: true,
        ..e.opts()
    };
    drop(Store::open_with(&e.data("a"), &copy, opts).unwrap());
    drop(e.try_open_at("a", &copy).unwrap());
}

/// A folder renamed on a share that stays mounted is a move, as before (below the share's top:
/// a folder missing right at a mount root is unreachable by the parent rule).
#[test]
fn a_folder_renamed_on_a_mounted_share_is_a_move() {
    let mut e = env();
    let share = e.root.join("nas");
    fs::create_dir_all(share.join("work")).unwrap();
    fin_store::copies_mount_root_for_test(&share);
    e.dir = share.join("work").join("My Project");
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/a.mov")]);
    a.close().unwrap();
    let renamed = share.join("work").join("Renamed");
    fs::rename(&e.dir, &renamed).unwrap();
    drop(e.try_open_at("a", &renamed).unwrap());
    // The database now belongs to the renamed folder.
    copy_dir(&renamed, &e.dir);
    assert_eq!(e.try_open_at("a", &e.dir).unwrap_err().code, "PROJECT_COPY");
}

/// The mount is recorded at every open, so a project moved off the share is judged by its new
/// mount: the share being unmounted later says nothing about it.
#[test]
fn the_mount_follows_a_relocated_project() {
    let mut e = env();
    let share = e.root.join("nas");
    fs::create_dir_all(share.join("work")).unwrap();
    fin_store::copies_mount_root_for_test(&share);
    e.dir = share.join("work").join("My Project");
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/a.mov")]);
    a.close().unwrap();
    let local = e.root.join("Local");
    fs::rename(&e.dir, &local).unwrap();
    drop(e.try_open_at("a", &local).unwrap());
    fin_store::copies_unmount_for_test(&share);
    let renamed = e.root.join("Local renamed");
    fs::rename(&local, &renamed).unwrap();
    drop(e.try_open_at("a", &renamed).unwrap());
}
