//! A media job's originals under each root a schema-9 location names (`src/media/inputs.rs`
//! through `src/media/roots.rs`, plan arch-schema9 step 9.1): `project` walked from the project
//! folder (checked by content only when the walk meets a link), `library` and `folder` walked
//! from their folder and always checked by content, an unmapped root refused `unmapped`, and a
//! `legacy` asset's `fp1` checked as `fp1`. Schema 8's path cases, which are `legacy`'s, are in
//! `media_inputs.rs`.

#![allow(dead_code)]
// Tests build and inspect temporary trees by path; none is a library reader.
#![allow(clippy::disallowed_methods)]

#[path = "../src/media/inputs.rs"]
mod inputs;
mod inputs_view;
#[path = "../src/media/locate.rs"]
mod locate;
#[allow(dead_code)]
#[path = "../src/media/materialise.rs"]
mod materialise;
#[path = "../src/media/roots.rs"]
mod roots;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use fin_core::{AssetLocation, Rational};
use fin_probe::FileMeta;
use inputs_view::view;

/// [`materialise::original_here`] as `(file, refusal)`.
fn manifest_original(
    roots: &Roots,
    loc: &AssetLocation,
    fp: &str,
) -> (Option<fin_media::jobs::BoundFile>, Option<String>) {
    match materialise::original_here(roots, loc, fp) {
        Ok(f) => (Some(f), None),
        Err(why) => (None, why.map(str::to_owned)),
    }
}
use roots::Roots;

const LIB: &str = "01jd0000000000000000000001";
const FOLDER: &str = "01jd0000000000000000000002";
const GONE: &str = "01jd0000000000000000000003";

/// `<tmp>/project`, `<tmp>/lib` and `<tmp>/shoot`, each holding `<dir>/sub/a.mov`, mapped as
/// the project folder, library `LIB` and linked folder `FOLDER`.
fn tree() -> (tempfile::TempDir, PathBuf, Roots) {
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    for (dir, bytes) in [("project", b"proj"), ("lib", b"libr"), ("shoot", b"shot")] {
        fs::create_dir_all(base.join(dir).join("sub")).unwrap();
        fs::write(base.join(dir).join("sub").join("a.mov"), bytes).unwrap();
    }
    let roots = Roots {
        project: base.join("project"),
        libraries: BTreeMap::from([(LIB.to_owned(), base.join("lib"))]),
        folders: BTreeMap::from([(FOLDER.to_owned(), base.join("shoot"))]),
    };
    (tmp, base, roots)
}

fn fp(path: &Path) -> String {
    fin_probe::fingerprint(path).unwrap()
}

fn fp1(path: &Path) -> String {
    let mut f = fs::File::open(path).unwrap();
    let meta = FileMeta::of(&f.metadata().unwrap());
    fin_probe::fp1_reader(&mut f, meta).unwrap()
}

#[test]
fn an_original_under_each_root_is_granted_from_its_folder() {
    let (_tmp, base, roots) = tree();
    for (loc, dir) in [
        (AssetLocation::project("sub/a.mov"), "project"),
        (AssetLocation::library(LIB, "sub/a.mov"), "lib"),
        (AssetLocation::folder(FOLDER, "sub/a.mov"), "shoot"),
    ] {
        let file = base.join(dir).join("sub").join("a.mov");
        let (original, why) = manifest_original(&roots, &loc, &fp(&file));
        assert_eq!(why, None, "{loc:?}");
        let o = original.unwrap();
        assert_eq!((o.path.as_str(), o.size), (file.to_str().unwrap(), 4));
    }
}

#[test]
fn a_library_or_folder_original_is_granted_only_by_its_content() {
    let (_tmp, base, roots) = tree();
    // The project folder's own file is not checked by content (a plain walk, as schema 8's
    // relative paths); a library's or linked folder's always is.
    let wrong = format!("fp2:{}", "0".repeat(64));
    let (original, why) = manifest_original(&roots, &AssetLocation::project("sub/a.mov"), &wrong);
    assert!(original.is_some() && why.is_none());
    for loc in [
        AssetLocation::library(LIB, "sub/a.mov"),
        AssetLocation::folder(FOLDER, "sub/a.mov"),
    ] {
        assert_eq!(
            manifest_original(&roots, &loc, &wrong),
            (None, Some("changed".into())),
            "{loc:?}"
        );
    }
    // An empty file has no content to tell it by.
    let empty = base.join("lib").join("empty.mov");
    fs::write(&empty, b"").unwrap();
    let loc = AssetLocation::library(LIB, "empty.mov");
    assert_eq!(
        manifest_original(&roots, &loc, &fp(&empty)),
        (None, Some("changed".into()))
    );
}

#[test]
fn an_unmapped_root_is_refused_unmapped() {
    let (_tmp, _base, roots) = tree();
    for loc in [
        AssetLocation::library(GONE, "sub/a.mov"),
        AssetLocation::folder(GONE, "sub/a.mov"),
    ] {
        assert_eq!(
            manifest_original(&roots, &loc, "fp2:x"),
            (None, Some("unmapped".into())),
            "{loc:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_link_below_a_root_keeps_its_refusals() {
    let (_tmp, base, roots) = tree();
    let secret = base.join("id_rsa");
    fs::write(&secret, b"PRIVATE KEY").unwrap();
    std::os::unix::fs::symlink(&secret, base.join("project").join("key.mov")).unwrap();
    std::os::unix::fs::symlink(&secret, base.join("lib").join("key.mov")).unwrap();
    std::os::unix::fs::symlink(base.join("gone"), base.join("lib").join("dangling.mov")).unwrap();
    // Through a link the file is granted only when it is the content the record names.
    for loc in [
        AssetLocation::project("key.mov"),
        AssetLocation::library(LIB, "key.mov"),
    ] {
        let (original, why) = manifest_original(&roots, &loc, &fp(&secret));
        assert!(original.is_some() && why.is_none(), "{loc:?} {why:?}");
        let other = format!("fp2:{}", "1".repeat(64));
        assert_eq!(
            manifest_original(&roots, &loc, &other),
            (None, Some("changed".into())),
            "{loc:?}"
        );
    }
    assert_eq!(
        manifest_original(
            &roots,
            &AssetLocation::library(LIB, "dangling.mov"),
            "fp2:x"
        ),
        (None, Some("link".into()))
    );
}

#[test]
fn a_legacy_asset_is_checked_by_the_fp1_it_stored() {
    let (_tmp, base, roots) = tree();
    let file = base.join("shoot").join("sub").join("a.mov");
    let stored = AssetLocation::legacy(file.to_str().unwrap());
    // An absolute schema-8 path is checked by content: its `fp1` (with the file's mtime).
    let (original, why) = manifest_original(&roots, &stored, &fp1(&file));
    assert!(original.is_some() && why.is_none(), "{why:?}");
    assert_eq!(
        manifest_original(&roots, &stored, &format!("fp1:{}", "2".repeat(64))),
        (None, Some("changed".into()))
    );
}

#[test]
fn a_render_manifest_lists_each_root_with_its_verdict() {
    let (_tmp, base, roots) = tree();
    let asset = |id: &str, loc: AssetLocation, fp: String| -> fin_core::Asset {
        let mut a: fin_core::Asset = serde_json::from_value(serde_json::json!({
            "id": id, "kind": "media", "location": { "root": { "kind": "project" }, "path": "x" },
            "fingerprint": fp, "duration": "1",
            "video": { "width": 16, "height": 9, "rate": "30" },
        }))
        .unwrap();
        a.location = loc;
        a
    };
    let mut p = fin_core::new_project("p1".into(), "R".into(), Rational::from_int(30)).unwrap();
    let lib_file = base.join("lib").join("sub").join("a.mov");
    for a in [
        asset(
            "a1",
            AssetLocation::project("sub/a.mov"),
            fp(&base.join("project/sub/a.mov")),
        ),
        asset(
            "a2",
            AssetLocation::library(LIB, "sub/a.mov"),
            fp(&lib_file),
        ),
        asset(
            "a3",
            AssetLocation::folder(GONE, "sub/a.mov"),
            fp(&lib_file),
        ),
    ] {
        p.assets.insert(a.id.clone(), a);
    }
    let ids: BTreeSet<String> = p.assets.keys().cloned().collect();
    let built = inputs::build_manifest_for(&p, &ids, &BTreeSet::new(), false).unwrap();
    let m = view(&built, &roots, None);
    let got: Vec<(&str, bool, Option<&str>)> = m
        .assets
        .iter()
        .map(|a| (a.asset.as_str(), a.original.is_some(), a.refused.as_deref()))
        .collect();
    assert_eq!(
        got,
        [
            ("a1", true, None),
            ("a2", true, None),
            ("a3", false, Some("unmapped"))
        ]
    );
}
