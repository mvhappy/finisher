// Tests build and inspect temporary trees by path; none is a library reader.
#![allow(clippy::disallowed_methods)]

use std::fs;

use fin_core::AssetLocation;
use fin_media::jobs::{InputIdentity, InputKind, InputName, JobInput};
use serde_json::json;

use super::*;

const LIB: &str = "01jd0000000000000000000001";
const FOLDER: &str = "01jd0000000000000000000002";

/// `p` without Windows' verbatim prefix (`\\?\C:\…` → `C:\…`): a legacy asset's stored string
/// is bound in that plain form (the test's canonical tree carries the prefix); elsewhere `p`.
fn plain(p: PathBuf) -> PathBuf {
    match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(rest) if cfg!(windows) && rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => p,
    }
}

/// `<tmp>/project`, `<tmp>/lib`, `<tmp>/shoot`, `<tmp>/elsewhere`, each holding `sub/a.mov`
/// (other bytes each), the first three mapped.
fn tree() -> (tempfile::TempDir, PathBuf, Roots) {
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    for dir in ["project", "lib", "shoot", "elsewhere"] {
        fs::create_dir_all(base.join(dir).join("sub")).unwrap();
        fs::write(base.join(dir).join("sub").join("a.mov"), dir.as_bytes()).unwrap();
    }
    let roots = Roots {
        project: base.join("project"),
        libraries: BTreeMap::from([(LIB.to_owned(), base.join("lib"))]),
        folders: BTreeMap::from([(FOLDER.to_owned(), base.join("shoot"))]),
    };
    (tmp, base, roots)
}

fn asset(id: &str, loc: &AssetLocation, fingerprint: &str) -> JobInput {
    let (location, legacy) = fin_media::jobs::portable_location(loc);
    JobInput {
        name: InputName::asset(id).unwrap(),
        kind: InputKind::File,
        source: InputSource::Asset {
            asset: id.into(),
            location,
            legacy,
        },
        identity: Some(InputIdentity {
            fingerprint: fingerprint.into(),
            content_hash: None,
            size: None,
        }),
    }
}

fn font(id: &str, loc: &AssetLocation, sha256: &str) -> JobInput {
    let (location, legacy) = fin_media::jobs::portable_location(loc);
    JobInput {
        name: InputName::font(id).unwrap(),
        kind: InputKind::File,
        source: InputSource::Font {
            asset: id.into(),
            location,
            legacy,
            sha256: sha256.into(),
        },
        identity: None,
    }
}

fn fp(path: &Path) -> String {
    fin_probe::fingerprint(path).unwrap()
}

fn present(b: &Materialised, name: &str) -> String {
    match &b.binding.inputs[&InputName::parse(name).unwrap()] {
        Bound::Present(f) => f.path.clone(),
        Bound::PresentDir { dir } => dir.clone(),
        other => panic!("{name}: {other:?}"),
    }
}

fn absent(b: &Materialised, name: &str) -> Option<String> {
    match &b.binding.inputs[&InputName::parse(name).unwrap()] {
        Bound::Absent { reason } => reason.clone(),
        other => panic!("{name}: {other:?}"),
    }
}

#[test]
fn binds_an_original_under_each_root_kind() {
    let (_tmp, base, roots) = tree();
    let legacy_path = base.join("elsewhere").join("sub").join("a.mov");
    let fp1 = {
        let mut f = fs::File::open(&legacy_path).unwrap();
        let meta = FileMeta::of(&f.metadata().unwrap());
        fin_probe::fp1_reader(&mut f, meta).unwrap()
    };
    let list = JobInputs::new(vec![
        asset("p", &AssetLocation::project("sub/a.mov"), "fp2:unchecked"),
        asset(
            "l",
            &AssetLocation::library(LIB, "sub/a.mov"),
            &fp(&base.join("lib/sub/a.mov")),
        ),
        asset(
            "f",
            &AssetLocation::folder(FOLDER, "sub/a.mov"),
            &fp(&base.join("shoot/sub/a.mov")),
        ),
        // A `legacy` asset's stored string is the request's, never the list's.
        asset("g", &AssetLocation::legacy("/not/in/the/list"), &fp1),
    ]);
    let req = LocalRequest {
        roots: Some(roots),
        legacy: BTreeMap::from([("g".to_owned(), legacy_path.to_str().unwrap().to_owned())]),
        ..LocalRequest::default()
    };
    let b = materialise_local(&list, &req);
    for (name, dir) in [
        ("asset:p", "project"),
        ("asset:l", "lib"),
        ("asset:f", "shoot"),
        ("asset:g", "elsewhere"),
    ] {
        let want = base.join(dir).join("sub/a.mov");
        let want = if name == "asset:g" { plain(want) } else { want };
        assert_eq!(present(&b, name), want.to_str().unwrap());
    }
    // Without its stored string a legacy asset is not placed (never guessed).
    let b = materialise_local(
        &list,
        &LocalRequest {
            legacy: BTreeMap::new(),
            ..req
        },
    );
    assert_eq!(absent(&b, "asset:g").as_deref(), Some(UNMAPPED));
}

#[test]
fn a_refused_original_is_absent_with_its_reason() {
    let (_tmp, base, roots) = tree();
    #[cfg(not(unix))]
    let _ = &base;
    let gone = "01jd0000000000000000000003";
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        base.join("elsewhere/sub/a.mov"),
        base.join("project/sub/link.mov"),
    )
    .unwrap();
    let mut inputs = vec![
        asset(
            "escapes",
            &AssetLocation::legacy("../elsewhere/sub/a.mov"),
            "fp1:x",
        ),
        asset(
            "changed",
            &AssetLocation::library(LIB, "sub/a.mov"),
            "fp2:0000000000000000000000000000000000000000000000000000000000000000",
        ),
        asset(
            "unmapped",
            &AssetLocation::folder(gone, "sub/a.mov"),
            "fp2:x",
        ),
        asset("missing", &AssetLocation::project("sub/none.mov"), "fp2:x"),
    ];
    if cfg!(unix) {
        // A link on a relative path is resolved and its content checked: not the model's.
        inputs.push(asset(
            "link",
            &AssetLocation::project("sub/link.mov"),
            "fp2:0000000000000000000000000000000000000000000000000000000000000000",
        ));
    }
    let req = LocalRequest {
        roots: Some(roots),
        legacy: BTreeMap::from([("escapes".to_owned(), "../elsewhere/sub/a.mov".to_owned())]),
        ..LocalRequest::default()
    };
    let b = materialise_local(&JobInputs::new(inputs), &req);
    assert_eq!(absent(&b, "asset:escapes").as_deref(), Some("escapes"));
    assert_eq!(absent(&b, "asset:changed").as_deref(), Some(CHANGED));
    assert_eq!(absent(&b, "asset:unmapped").as_deref(), Some(UNMAPPED));
    assert_eq!(absent(&b, "asset:missing"), None);
    if cfg!(unix) {
        assert_eq!(absent(&b, "asset:link").as_deref(), Some(CHANGED));
    }
    assert!(
        b.reads.is_empty(),
        "nothing refused is granted: {:?}",
        b.reads
    );
}

#[test]
fn a_font_whose_bytes_are_not_its_sha_is_absent() {
    let (_tmp, base, roots) = tree();
    fs::write(base.join("project/good.ttf"), b"good").unwrap();
    fs::write(base.join("project/other.ttf"), b"othr").unwrap();
    let sha = fin_fonts::sha256_hex(b"good");
    let list = JobInputs::new(vec![
        font("f1", &AssetLocation::project("good.ttf"), &sha),
        // Another asset pinning the same face, whose bytes are not it.
        font("f2", &AssetLocation::project("other.ttf"), &sha),
    ]);
    let req = LocalRequest {
        roots: Some(roots),
        ..LocalRequest::default()
    };
    let b = materialise_local(&list, &req);
    assert_eq!(
        present(&b, "font:f1"),
        base.join("project/good.ttf").to_str().unwrap()
    );
    assert_eq!(absent(&b, "font:f2"), None);
    assert_eq!(
        b.reads,
        [base.join("project/good.ttf").to_str().unwrap().to_owned()]
    );
}

/// A `pcm48` entry of `fingerprint` under `cache` listing `files` (written, empty), as the cache
/// files it; its key.
fn pcm_entry(cache: &Path, fingerprint: &str, files: &[&str]) -> String {
    use fin_media::backend::VendorClass;
    use fin_media::cache::{CacheKey, EntryFile};
    use fin_media::jobs::{PcmLayout, PcmRecipe, pcm_key_input};
    let input = pcm_key_input(
        fingerprint,
        PcmRecipe::Pcm48,
        PcmLayout::Stereo,
        VendorClass::Software,
    );
    let key = CacheKey::compute(&input).to_string();
    let dir = cache.join(&key[..2]).join(&key);
    fs::create_dir_all(&dir).unwrap();
    let meta = EntryMeta {
        key: key.clone(),
        fingerprint: input.fingerprint.clone(),
        recipe: input.recipe.clone(),
        recipe_version: input.recipe_version,
        params: input.params.clone(),
        render_version: input.render_version,
        decoder_class: input.decoder_class,
        encoder: None,
        files: files
            .iter()
            .map(|f| EntryFile {
                name: (*f).into(),
                bytes: 0,
                blake3: blake3::hash(b"").to_hex().to_string(),
            })
            .collect(),
        media: None,
        tone_mapped: None,
        created_at: 0,
    };
    fs::write(dir.join("meta.json"), serde_json::to_vec(&meta).unwrap()).unwrap();
    if files.iter().all(|f| !f.contains('/')) {
        for f in files {
            fs::write(dir.join(f), b"").unwrap();
        }
    }
    key
}

#[test]
fn reads_are_exactly_the_bound_paths() {
    let (_tmp, base, roots) = tree();
    let fonts = base.join("server").join("fonts");
    fs::create_dir_all(&fonts).unwrap();
    let cache = base.join("cache");
    let key = pcm_entry(&cache, "fp", &["chunk-000000.f32"]);
    let entry = cache.join(&key[..2]).join(&key);
    // A `meta.json` that is not its key's (a planted one, naming a file outside the entry).
    let planted = pcm_entry(&cache, "fp-other", &["../../../etc/passwd"]);
    let other = "cd".repeat(32);
    let list = JobInputs::new(vec![
        asset("p", &AssetLocation::project("sub/a.mov"), "fp2:x"),
        asset("missing", &AssetLocation::project("none.mov"), "fp2:x"),
        fin_media::jobs::JobInput {
            name: InputName::fonts(),
            kind: InputKind::Dir,
            source: InputSource::Fonts {},
            identity: None,
        },
        JobInput {
            name: InputName::cache(&key).unwrap(),
            kind: InputKind::Dir,
            source: InputSource::Cache {
                key: key.clone(),
                entry: CacheEntry::Pcm48,
            },
            identity: None,
        },
        JobInput {
            name: InputName::cache(&"ef".repeat(32)).unwrap(),
            kind: InputKind::Dir,
            source: InputSource::Cache {
                key: "ef".repeat(32),
                entry: CacheEntry::Pcm48,
            },
            identity: None,
        },
        // An entry evicted since it was attached: absent (the look reads the original).
        JobInput {
            name: InputName::cache(&other).unwrap(),
            kind: InputKind::Dir,
            source: InputSource::Cache {
                key: other.clone(),
                entry: CacheEntry::Proxy,
            },
            identity: None,
        },
        JobInput {
            name: InputName::library(LIB).unwrap(),
            kind: InputKind::Dir,
            source: InputSource::Library {
                library: LIB.into(),
                rel: json!({ "components": [] }),
            },
            identity: None,
        },
    ]);
    let req = LocalRequest {
        roots: Some(roots),
        font_cache: Some(fonts.clone()),
        cache_root: Some(cache.clone()),
        libraries: BTreeMap::from([(
            LIB.to_owned(),
            LibraryPlace {
                root: base.join("lib"),
                expect: json!({ "size": 1, "mtimeNs": "2" }),
                hydrate: true,
            },
        )]),
        ..LocalRequest::default()
    };
    let b = materialise_local(&list, &req);
    let s = |p: PathBuf| p.to_str().unwrap().to_owned();
    let mut want = vec![
        s(base.join("project/sub/a.mov")),
        s(fonts),
        s(entry.join("meta.json")),
        s(entry.join("chunk-000000.f32")),
        s(base.join("lib")),
    ];
    want.sort();
    assert_eq!(b.reads, want);
    assert_eq!(absent(&b, &format!("cache:{other}")), None);
    // A directory whose `meta.json` names another key is no entry: nothing of it is granted.
    let ef = "ef".repeat(32);
    let fake = cache.join(&ef[..2]).join(&ef);
    fs::create_dir_all(&fake).unwrap();
    fs::copy(
        cache.join(&planted[..2]).join(&planted).join("meta.json"),
        fake.join("meta.json"),
    )
    .unwrap();
    let b = materialise_local(&list, &req);
    assert_eq!(absent(&b, &format!("cache:{ef}")), None);
    assert!(
        b.reads.iter().all(|r| !r.contains("passwd")),
        "{:?}",
        b.reads
    );
    assert_eq!(
        b.binding.inputs[&InputName::library(LIB).unwrap()],
        Bound::LibraryFile {
            root: s(base.join("lib")),
            expect: json!({ "size": 1, "mtimeNs": "2" }),
            hydrate: true,
        }
    );
}
