// Tests write fixtures and stat them by path.
#![allow(clippy::disallowed_methods)]

use std::path::Path;

use fin_media::jobs::{CacheEntry, InputKind, InputSource, JobInput};
use serde_json::json;

use super::*;

fn canon(dir: &tempfile::TempDir) -> PathBuf {
    std::fs::canonicalize(dir.path()).unwrap()
}

/// What the host's materialiser records of the file at `path` (`fin_library::Expect`'s wire
/// form, as `fin-node` writes it).
fn facts(path: &Path) -> BoundFile {
    let src = NativeSource::new(path.parent().unwrap());
    let dir = src.open_dir(&RawRel::root()).unwrap();
    let name = path.file_name().unwrap().to_str().unwrap().as_bytes();
    let e = src.stat_child(&dir, name).unwrap().expect("there");
    let wire = serde_json::to_value(Expect {
        size: e.size,
        mtime_ns: e.mtime_ns,
        file_id: e.file_id,
        dev: None,
    })
    .unwrap();
    let mut wire = wire.as_object().unwrap().clone();
    wire.insert("path".into(), json!(path.to_str().unwrap()));
    serde_json::from_value(serde_json::Value::Object(wire)).unwrap()
}

fn listed(names: &[&InputName]) -> JobInputs {
    JobInputs::new(
        names
            .iter()
            .map(|n| JobInput {
                name: (*n).clone(),
                kind: n.kind(),
                source: match n.scheme() {
                    Scheme::Cache => InputSource::Cache {
                        key: n.id().into(),
                        entry: CacheEntry::Proxy,
                    },
                    Scheme::Fonts => InputSource::Fonts {},
                    _ => InputSource::Asset {
                        asset: n.id().into(),
                        location: None,
                        legacy: true,
                    },
                },
                identity: None,
            })
            .collect(),
    )
}

fn bind(list: &JobInputs, b: InputBinding) -> Result<Inputs, JobError> {
    Ok(Inputs {
        places: Arc::new(bind_local(list, b)?),
        list: Arc::new(list.clone()),
    })
}

#[test]
fn opens_a_bound_file_and_checks_its_facts() {
    let d = tempfile::tempdir().unwrap();
    let path = canon(&d).join("a.bin");
    std::fs::write(&path, b"abc").unwrap();
    let a = InputName::asset("a").unwrap();
    let mut b = InputBinding::new();
    b.inputs.insert(a.clone(), Bound::Present(facts(&path)));
    let inputs = bind(&listed(&[&a]), b.clone()).unwrap();
    inputs.open(&a).expect("opens");
    // Each fact, changed, is `changed`, as `open_cache`'s tests assert of the opener.
    for change in [
        |f: &mut BoundFile| f.size += 1,
        |f: &mut BoundFile| f.mtime_ns = "1".into(),
        |f: &mut BoundFile| f.file_id = Some("AAAAAAAAAAE=".into()),
    ] {
        let mut b = b.clone();
        let Some(Bound::Present(f)) = b.inputs.get_mut(&a) else {
            unreachable!()
        };
        change(f);
        let inputs = bind(&listed(&[&a]), b).unwrap();
        assert_eq!(inputs.open(&a).unwrap_err().reason, "changed");
    }
}

#[test]
fn an_absent_input_reports_its_reason() {
    let names: Vec<InputName> = ["escapes", "link", "cloudOnly", "changed", "none"]
        .iter()
        .map(|r| InputName::asset(r).unwrap())
        .collect();
    let mut b = InputBinding::new();
    for n in &names {
        let why = (n.id() != "none").then_some(n.id());
        b.inputs.insert(n.clone(), Bound::absent(why));
    }
    let list = listed(&names.iter().collect::<Vec<_>>());
    let inputs = bind(&list, b).unwrap();
    for n in &names {
        let want = if n.id() == "none" { "notFound" } else { n.id() };
        assert_eq!(inputs.open(n).unwrap_err().reason, want);
        let got = inputs.file(n).unwrap_err();
        assert_eq!(got, (n.id() != "none").then_some(n.id()));
    }
}

/// A library the host could not place keeps the host's reason (`unmapped`: no folder for the
/// library here, #674); no reason is `notFound`, and a name never bound `unboundInput`.
#[test]
fn an_absent_library_input_reports_its_reason() {
    let unmapped = InputName::library("unmapped").unwrap();
    let none = InputName::library("none").unwrap();
    let mut b = InputBinding::new();
    b.inputs
        .insert(unmapped.clone(), Bound::absent(Some("unmapped")));
    b.inputs.insert(none.clone(), Bound::absent(None));
    let inputs = bind(&listed(&[&unmapped, &none]), b).unwrap();
    assert_eq!(inputs.library(&unmapped).unwrap_err(), "unmapped");
    assert_eq!(inputs.library(&none).unwrap_err(), "notFound");
    let other = InputName::library("other").unwrap();
    assert_eq!(inputs.library(&other).unwrap_err(), "unboundInput");
}

#[test]
fn a_name_without_a_binding_is_a_host_fault() {
    let a = InputName::asset("a").unwrap();
    let e = bind(&listed(&[&a]), InputBinding::new()).unwrap_err();
    assert_eq!(e.code, "JOB_FAILED");
    assert_eq!(
        e.details,
        json!({ "reason": "unboundInput", "input": "asset:a" })
    );
    // A name the list does not hold is never guessed at: not a file here.
    let inputs = bind(&listed(&[]), InputBinding::new()).unwrap();
    assert_eq!(inputs.file(&a), Err(Some("unboundInput")));
    assert_eq!(inputs.open(&a).unwrap_err().reason, "unboundInput");
}

#[test]
fn a_binding_of_another_kind_or_version_is_refused() {
    let a = InputName::asset("a").unwrap();
    let mut b = InputBinding::new();
    b.inputs
        .insert(a.clone(), Bound::PresentDir { dir: "/x".into() });
    assert_eq!(
        bind(&listed(&[&a]), b).unwrap_err().code,
        "JOB_INPUT_INVALID"
    );
    let mut old = InputBinding::new();
    old.version = 99;
    assert_eq!(
        bind(&listed(&[]), old).unwrap_err().code,
        "JOB_INPUT_INVALID"
    );
    let mut rel = InputBinding::new();
    let c = InputName::cache("k").unwrap();
    rel.inputs
        .insert(c.clone(), Bound::PresentDir { dir: "rel".into() });
    assert_eq!(
        bind(&listed(&[&c]), rel).unwrap_err().code,
        "JOB_INPUT_INVALID"
    );
}

/// A job directory laid out for `--replay`: `inputs/<scheme>/<hex(id)>`.
fn replay_dir() -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let root = canon(&d);
    (d, root)
}

fn put(root: &Path, name: &InputName, bytes: Option<&[u8]>) -> PathBuf {
    let rel = replay_rel(name);
    let path = rel.components().iter().fold(root.to_path_buf(), |p, c| {
        p.join(std::str::from_utf8(c).unwrap())
    });
    match bytes {
        Some(b) => {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b).unwrap();
        }
        None => std::fs::create_dir_all(&path).unwrap(),
    }
    path
}

#[test]
fn replay_binds_inputs_from_the_job_directory() {
    let (_d, root) = replay_dir();
    let a = InputName::asset("a/../b").unwrap_err();
    assert_eq!(a.code, "JOB_INPUT_INVALID", "no separator in an id");
    let a = InputName::asset("..").unwrap();
    let f = InputName::font("f1").unwrap();
    let c = InputName::cache("k1").unwrap();
    let fonts = InputName::fonts();
    let path = put(&root, &a, Some(b"original"));
    assert!(path.ends_with("inputs/asset/2e2e"), "{path:?}");
    put(&root, &f, Some(b"font"));
    let cdir = put(&root, &c, None);
    std::fs::write(cdir.join("meta.json"), b"{}").unwrap();
    let fdir = put(&root, &fonts, None);
    assert!(fdir.ends_with("inputs/fonts"));
    let list = listed(&[&a, &f, &c, &fonts]);
    let inputs = Inputs {
        places: Arc::new(bind_replay(&list, &root)),
        list: Arc::new(list),
    };
    // Facts are the handle's: the file opens, and reads the bytes there.
    let mut bytes = String::new();
    use std::io::Read;
    inputs.open(&a).unwrap().read_to_string(&mut bytes).unwrap();
    assert_eq!(bytes, "original");
    assert_eq!(inputs.file(&a).unwrap().facts.size, 8);
    inputs.open(&f).unwrap();
    assert_eq!(inputs.dir(&c).map(DirInput::path), Some(cdir.as_path()));
    assert_eq!(inputs.dir(&fonts).map(DirInput::path), Some(fdir.as_path()));
}

#[cfg(unix)]
#[test]
fn replay_refuses_a_link_at_any_segment() {
    use std::os::unix::fs::symlink;
    let elsewhere = tempfile::tempdir().unwrap();
    let outside = canon(&elsewhere).join("secret");
    std::fs::write(&outside, b"secret").unwrap();
    std::fs::create_dir(canon(&elsewhere).join("d")).unwrap();
    std::fs::write(canon(&elsewhere).join("d/meta.json"), b"{}").unwrap();
    let a = InputName::asset("a").unwrap();
    let f = InputName::font("f").unwrap();
    let c = InputName::cache("c").unwrap();
    let k = InputName::cache("k").unwrap();
    // The file itself a link.
    let (_d1, root) = replay_dir();
    let p = put(&root, &a, Some(b"x"));
    std::fs::remove_file(&p).unwrap();
    symlink(&outside, &p).unwrap();
    // A directory on the way a link (`inputs/font`).
    std::fs::create_dir_all(root.join("inputs")).unwrap();
    symlink(canon(&elsewhere), root.join("inputs/font")).unwrap();
    std::fs::write(canon(&elsewhere).join(hex("f")), b"x").unwrap();
    // A directory input a link.
    let cp = put(&root, &c, None);
    std::fs::remove_dir(&cp).unwrap();
    symlink(canon(&elsewhere).join("d"), &cp).unwrap();
    // A child of a directory input a link.
    let kp = put(&root, &k, None);
    symlink(&outside, kp.join("meta.json")).unwrap();
    let list = listed(&[&a, &f, &c, &k]);
    let inputs = Inputs {
        places: Arc::new(bind_replay(&list, &root)),
        list: Arc::new(list),
    };
    for n in [&a, &f] {
        assert_eq!(inputs.file(n), Err(Some("link")), "{n}");
        assert_eq!(inputs.open(n).unwrap_err().reason, "link");
    }
    for n in [&c, &k] {
        assert_eq!(inputs.dir(n), None, "{n}");
        assert!(matches!(inputs.place(n), Some(Place::Absent(Some(r))) if r == "link"));
    }
}

#[test]
fn a_missing_replay_input_is_absent_not_a_fault() {
    let (_d, root) = replay_dir();
    let a = InputName::asset("a").unwrap();
    let c = InputName::cache("c").unwrap();
    let l = InputName::library("l").unwrap();
    let list = listed(&[&a, &c]);
    let mut list = list;
    list.add(JobInput {
        name: l.clone(),
        kind: InputKind::Dir,
        source: InputSource::Library {
            library: "l".into(),
            rel: json!({ "components": [] }),
        },
        identity: None,
    });
    let inputs = Inputs {
        places: Arc::new(bind_replay(&list, &root)),
        list: Arc::new(list),
    };
    assert_eq!(inputs.file(&a), Err(None));
    assert_eq!(inputs.open(&a).unwrap_err().reason, "notFound");
    assert_eq!(inputs.dir(&c), None);
    // `--replay` runs no library job.
    assert_eq!(inputs.library(&l).unwrap_err(), "notFound");
}

/// The stale binding of the machine that wrote the directory is never read under `--replay`:
/// binding takes only the list and the directory.
#[test]
fn replay_ignores_a_stale_local_binding_left_on_disk() {
    let (_d, root) = replay_dir();
    let elsewhere = tempfile::tempdir().unwrap();
    let there = canon(&elsewhere).join("a.bin");
    std::fs::write(&there, b"first root").unwrap();
    let a = InputName::asset("a").unwrap();
    let mut stale = InputBinding::new();
    stale
        .inputs
        .insert(a.clone(), Bound::Present(facts(&there)));
    std::fs::create_dir_all(root.join("in")).unwrap();
    std::fs::write(root.join(BINDING_FILE), serde_json::to_vec(&stale).unwrap()).unwrap();
    let list = listed(&[&a]);
    let inputs = Inputs {
        places: Arc::new(bind_replay(&list, &root)),
        list: Arc::new(list),
    };
    assert_eq!(inputs.file(&a), Err(None), "not the first root's file");
}
