use std::collections::BTreeMap;
use std::path::PathBuf;

use fin_core::{AssetLocation, AssetRoot};

use super::super::locate::locate;
use super::{Roots, resolve};

const LIB: &str = "01jd0000000000000000000001";
const FOLDER: &str = "01jd0000000000000000000002";

fn loc(root: AssetRoot, path: &str) -> AssetLocation {
    AssetLocation {
        root,
        path: path.to_owned(),
    }
}

fn roots(base: &std::path::Path) -> Roots {
    Roots {
        project: base.join("project"),
        libraries: BTreeMap::from([(LIB.to_owned(), base.join("lib"))]),
        folders: BTreeMap::from([(FOLDER.to_owned(), base.join("shoot"))]),
    }
}

#[test]
fn every_root_kind_names_its_folder_and_the_chain_below_it() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path();
    for (dir, rel) in [
        ("project", "media/a.mov"),
        ("lib", "day1/a.mov"),
        ("shoot", "sub/a.mov"),
    ] {
        std::fs::create_dir_all(base.join(dir).join(rel).parent().unwrap()).unwrap();
        std::fs::write(base.join(dir).join(rel), b"x").unwrap();
    }
    let r = roots(base);
    for (root, path, dir) in [
        (AssetRoot::Project, "media/a.mov", "project"),
        (AssetRoot::Library { id: LIB.into() }, "day1/a.mov", "lib"),
        (
            AssetRoot::Folder { id: FOLDER.into() },
            "sub/a.mov",
            "shoot",
        ),
    ] {
        let l = loc(root, path);
        let rooted = resolve(&r, &l).unwrap();
        assert_eq!(rooted.dir, base.join(dir), "{path}");
        assert_eq!(rooted.stored, path);
        let found = locate(&rooted.dir, rooted.stored).ok().unwrap();
        assert_eq!(found.path, base.join(dir).join(path));
        assert!(!found.verify, "{path}: a plain walk below the root");
    }
}

#[test]
fn an_unmapped_id_is_asset_root_unmapped_naming_the_root() {
    let r = Roots {
        project: PathBuf::from("/p"),
        libraries: BTreeMap::new(),
        folders: BTreeMap::new(),
    };
    for root in [
        AssetRoot::Library { id: LIB.into() },
        AssetRoot::Folder { id: FOLDER.into() },
    ] {
        let e = resolve(&r, &loc(root.clone(), "a.mov")).err().unwrap();
        assert_eq!(e.code, "ASSET_ROOT_UNMAPPED");
        assert_eq!(e.details["root"], serde_json::to_value(&root).unwrap());
        assert!(
            e.fix.as_deref().unwrap_or("").contains("fingerprint"),
            "{root:?}"
        );
    }
}

#[test]
fn legacy_passes_the_stored_string_to_locate_unchanged() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path();
    let r = roots(base);
    std::fs::create_dir_all(base.join("project").join("media")).unwrap();
    std::fs::write(base.join("project").join("media").join("b.mov"), b"x").unwrap();
    let outside = base.join("elsewhere.mov");
    std::fs::write(&outside, b"x").unwrap();
    // Relative (from the project folder, `..` lexically as schema 8 took it) and absolute.
    for stored in ["media/../media/b.mov", outside.to_str().unwrap()] {
        let l = loc(AssetRoot::Legacy, stored);
        let rooted = resolve(&r, &l).unwrap();
        assert_eq!(rooted.dir, base.join("project"));
        assert_eq!(rooted.stored, stored, "verbatim");
        assert!(locate(&rooted.dir, rooted.stored).is_ok(), "{stored}");
    }
}

#[test]
fn a_path_the_grammar_refuses_is_never_walked() {
    let r = roots(std::path::Path::new("/x"));
    for path in ["../a.mov", "/etc/passwd", "a/./b"] {
        let e = resolve(&r, &loc(AssetRoot::Project, path)).err().unwrap();
        assert_eq!(e.code, "INVALID_OP", "{path}");
    }
}

#[test]
fn roots_read_from_the_json_typescript_hands_over() {
    let r: Roots = serde_json::from_str(&format!(
        r#"{{"project":"/p","libraries":{{"{LIB}":"/l"}},"folders":{{}}}}"#
    ))
    .unwrap();
    assert_eq!(r.project, PathBuf::from("/p"));
    assert_eq!(r.libraries[LIB], PathBuf::from("/l"));
    assert!(r.folders.is_empty());
}

/// #641: the store's folder is the project's; a library or linked folder stays the request's.
#[test]
fn in_store_replaces_the_project_folder_alone() {
    let base = std::path::Path::new("/srv");
    let r = roots(base).in_store(&base.join("opened"));
    assert_eq!(r.project, base.join("opened"));
    assert_eq!(r.libraries, roots(base).libraries);
    assert_eq!(r.folders, roots(base).folders);
    for root in [AssetRoot::Project, AssetRoot::Legacy] {
        let l = loc(root, "media/a.mov");
        assert_eq!(resolve(&r, &l).unwrap().dir, base.join("opened"));
    }
}
