//! The pre-submit facts of an export (plan 6E Task 7a, Decision 9; review focus 1): what a range
//! reaches, each original's state and fast fingerprint, the captions that do not measure, at
//! the head or at a given rev, and nothing written. The crate is a napi `cdylib`, so this
//! includes the napi-free modules (`src/media/facts.rs` over `src/media/inputs.rs`).

#![allow(dead_code)]
// Tests build and inspect temporary trees by path; none is a library reader.
#![allow(clippy::disallowed_methods)]

#[path = "../src/media/facts.rs"]
mod facts;
#[path = "../src/media/inputs.rs"]
mod inputs;
#[path = "../src/media/locate.rs"]
mod locate;
#[allow(dead_code)]
#[path = "../src/media/materialise.rs"]
mod materialise;
#[path = "../src/media/roots.rs"]
mod roots;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use facts::{Read, facts};
use fin_core::captions::presets::preset;
use fin_core::eval::UnmeasuredReason;
use fin_core::layout::testing::FakeMeasurer;
use fin_core::{
    Asset, AssetKind, AssetLocation, CaptionBlock, FontFormat, FontPin, FontSource, Item, ItemBody,
    Op, Project, Rational, SCHEMA_VERSION, Timeline, Track, TrackKind, Tx, VideoInfo, Word,
    font_key,
};
use fin_media::export::facts::{OriginalState, RenderFacts};
use fin_store::lease::MonoClock;
use fin_store::{MAIN, OpenOptions, Store};
use roots::Roots;
use tempfile::TempDir;

/// [`facts::read`] with the store's project folder alone mapped.
fn read(s: &Store, branch: &str, rev: Option<u64>) -> Result<Read, fin_core::CoreError> {
    facts::read(s, branch, rev, Roots::project_only(s.project_dir()))
}

fn secs(n: i64) -> Rational {
    Rational::from_int(n)
}

fn r(s: &str) -> Rational {
    s.parse().unwrap()
}

/// `n` bytes of a pattern seeded by `seed` (over 192 KiB: head, middle and tail are sampled).
fn bytes(seed: u8, n: usize) -> Vec<u8> {
    (0..n).map(|i| (i as u8).wrapping_mul(31) ^ seed).collect()
}

/// A media asset whose original is `path` with the model fingerprint `fp`: schema 8's stored
/// path, a `legacy` location (these cases are schema 8's, which `legacy` resolves as it did).
fn media(id: &str, path: &str, fp: &str) -> Asset {
    Asset {
        id: id.into(),
        kind: AssetKind::Media,
        location: AssetLocation::legacy(path),
        fingerprint: fp.into(),
        content_hash: None,
        bin: None,
        duration: Some(secs(7200)),
        video: Some(VideoInfo::coded(1920, 1080, secs(30))),
        audio: None,
        image: None,
        lottie: None,
        font: None,
        lut: None,
    }
}

/// Writes `rel` below `dir` and answers its fast fingerprint.
fn write(dir: &Path, rel: &str, seed: u8) -> String {
    let p = dir.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, bytes(seed, 300 << 10)).unwrap();
    fin_probe::fingerprint(&p).unwrap()
}

fn track(id: &str, kind: TrackKind, items: Vec<Item>) -> Track {
    let mut t = Track::new(id, kind, id.to_uppercase());
    t.items = items;
    t
}

fn project(assets: Vec<Asset>, tracks: Vec<Track>) -> Project {
    let mut p = fin_core::new_project("p1".into(), "Facts".into(), secs(30)).unwrap();
    p.timelines = vec![Timeline {
        id: "tl1".into(),
        name: "tl1".into(),
        rate: secs(30),
        resolution: fin_core::Resolution {
            width: 1920,
            height: 1080,
        },
        markers: Vec::new(),
        tracks,
    }];
    p.assets = assets.into_iter().map(|a| (a.id.clone(), a)).collect();
    p
}

fn at(project: Project, dir: &Path) -> Read {
    Read {
        branch: MAIN.into(),
        rev: 7,
        tx_hash: None,
        project,
        roots: Roots::project_only(dir),
    }
}

fn state(f: &RenderFacts, asset: &str) -> OriginalState {
    f.originals.iter().find(|o| o.asset == asset).unwrap().state
}

fn assets_of(f: &RenderFacts) -> Vec<&str> {
    f.originals.iter().map(|o| o.asset.as_str()).collect()
}

// ---- the range ------------------------------------------------------------------------------

#[test]
fn facts_cover_range() {
    // Plan samples at 0, 10 and 20 s would see only `a1`; `a2` lies wholly between two.
    let tmp = TempDir::new().unwrap();
    let fp1 = write(tmp.path(), "media/a1.mov", 1);
    let fp2 = write(tmp.path(), "media/a2.mov", 2);
    let p = project(
        vec![
            media("a1", "media/a1.mov", &fp1),
            media("a2", "media/a2.mov", &fp2),
        ],
        vec![
            track(
                "v1",
                TrackKind::Video,
                vec![Item::clip("c1", "a1", secs(0), secs(0), secs(25))],
            ),
            track(
                "v2",
                TrackKind::Video,
                vec![Item::clip("c2", "a2", r("12"), secs(0), r("1/2"))],
            ),
        ],
    );
    let f = facts(&at(p.clone(), tmp.path()), "tl1", None, None, None).unwrap();
    assert_eq!(assets_of(&f), ["a1", "a2"]);
    assert!(f.originals.iter().all(|o| o.state == OriginalState::Ok));
    assert!(
        f.originals
            .iter()
            .all(|o| o.fingerprint_matches == Some(true))
    );
    assert_eq!(f.originals[0].fingerprint.as_deref(), Some(fp1.as_str()));
    // The default range is the whole timeline; its frames and samples are `RenderRange`'s.
    assert_eq!(
        (f.range.from, f.range.to, f.range.end),
        (secs(0), secs(25), secs(25))
    );
    assert_eq!(
        (f.range.frames, f.range.first_sample, f.range.samples),
        (750, 0, 25 * 48_000)
    );
    assert_eq!(
        (f.rev, f.timeline.as_str(), f.branch.as_str()),
        (7, "tl1", MAIN)
    );
    // A range that misses the image does not list it; one past the end is refused.
    let early = facts(
        &at(p.clone(), tmp.path()),
        "tl1",
        None,
        Some(secs(12)),
        None,
    )
    .unwrap();
    assert_eq!(assets_of(&early), ["a1"]);
    let past = facts(
        &at(p.clone(), tmp.path()),
        "tl1",
        None,
        Some(secs(26)),
        None,
    )
    .unwrap_err();
    assert_eq!(past.code, "INVALID_RANGE");
    assert_eq!(past.details["reason"], "pastEnd");
    let empty = facts(
        &at(p.clone(), tmp.path()),
        "tl1",
        Some(secs(3)),
        Some(secs(3)),
        None,
    );
    assert_eq!(empty.unwrap_err().code, "INVALID_RANGE");
    let gone = facts(&at(p, tmp.path()), "nope", None, None, None).unwrap_err();
    assert_eq!(gone.code, "NOT_FOUND");
    // The digest is of the facts alone: equal facts, equal digests.
    let again = facts(
        &at(project_twin(tmp.path(), &fp1, &fp2), tmp.path()),
        "tl1",
        None,
        None,
        None,
    );
    assert_eq!(again.unwrap().digest(), f.digest());
}

/// `facts_cover_range`'s project again, built anew.
fn project_twin(_dir: &Path, fp1: &str, fp2: &str) -> Project {
    project(
        vec![
            media("a1", "media/a1.mov", fp1),
            media("a2", "media/a2.mov", fp2),
        ],
        vec![
            track(
                "v1",
                TrackKind::Video,
                vec![Item::clip("c1", "a1", secs(0), secs(0), secs(25))],
            ),
            track(
                "v2",
                TrackKind::Video,
                vec![Item::clip("c2", "a2", r("12"), secs(0), r("1/2"))],
            ),
        ],
    )
}

// ---- originals ------------------------------------------------------------------------------

fn one_clip(assets: Vec<Asset>) -> Project {
    let items = assets
        .iter()
        .enumerate()
        .map(|(i, a)| {
            Item::clip(
                format!("c{i}"),
                a.id.clone(),
                secs(i as i64),
                secs(0),
                secs(1),
            )
        })
        .collect();
    project(assets, vec![track("v1", TrackKind::Video, items)])
}

#[test]
fn fingerprint_mismatch_reported() {
    let tmp = TempDir::new().unwrap();
    let fp = write(tmp.path(), "a.mov", 1);
    let p = one_clip(vec![media("a1", "a.mov", &fp)]);
    // The file is rewritten after the asset was added: same size, new bytes and mtime.
    std::thread::sleep(Duration::from_millis(20));
    fs::write(tmp.path().join("a.mov"), bytes(9, 300 << 10)).unwrap();
    let f = facts(&at(p, tmp.path()), "tl1", None, None, None).unwrap();
    let o = &f.originals[0];
    assert_eq!(o.state, OriginalState::Ok);
    assert_eq!(o.fingerprint_matches, Some(false));
    assert_ne!(o.fingerprint.as_deref(), Some(fp.as_str()));
    assert!(o.fingerprint.as_deref().unwrap().starts_with("fp2:"));
}

#[test]
fn missing_original_reported_not_dropped() {
    let tmp = TempDir::new().unwrap();
    let fp = write(tmp.path(), "here.mov", 1);
    let mut p = one_clip(vec![
        media("a1", "here.mov", &fp),
        media("a2", "gone.mov", "fp1:x"),
        media("a3", "no-such-dir/gone.mov", "fp1:x"),
        media("a4", "../outside.mov", "fp1:x"),
        media("a5", "dir.mov", "fp1:x"),
    ]);
    fs::create_dir(tmp.path().join("dir.mov")).unwrap();
    // An item naming an asset the project does not have is listed too, never dropped.
    p.timelines[0].tracks[0]
        .items
        .push(Item::clip("c9", "a9", secs(9), secs(0), secs(1)));
    let f = facts(&at(p, tmp.path()), "tl1", None, None, None).unwrap();
    assert_eq!(assets_of(&f), ["a1", "a2", "a3", "a4", "a5", "a9"]);
    let states: Vec<_> = f.originals.iter().map(|o| o.state).collect();
    use OriginalState::*;
    assert_eq!(states, [Ok, Missing, Missing, Escapes, Missing, Missing]);
    assert!(f.originals[1..].iter().all(|o| o.fingerprint.is_none()));
    assert!(
        f.originals[1..]
            .iter()
            .all(|o| o.fingerprint_matches.is_none())
    );
    assert_eq!(f.originals[5].kind, None);
}

#[cfg(unix)]
#[test]
fn a_link_is_resolved_and_read_a_dangling_one_is_a_link() {
    let tmp = TempDir::new().unwrap();
    let fp = write(tmp.path(), "real.mov", 1);
    std::os::unix::fs::symlink(tmp.path().join("real.mov"), tmp.path().join("link.mov")).unwrap();
    std::os::unix::fs::symlink(tmp.path().join("nowhere"), tmp.path().join("dangling.mov"))
        .unwrap();
    let p = one_clip(vec![
        media("a1", "link.mov", &fp),
        media("a2", "dangling.mov", &fp),
    ]);
    let f = facts(&at(p, tmp.path()), "tl1", None, None, None).unwrap();
    assert_eq!(state(&f, "a1"), OriginalState::Ok);
    assert_eq!(f.originals[0].fingerprint_matches, Some(true));
    assert_eq!(state(&f, "a2"), OriginalState::Link);
    assert_eq!(f.originals[1].fingerprint, None);
}

/// The manifests' rule at preflight (6E Task 7b re-check): a path inside the project whose walk
/// meets a link is resolved and read like an absolute one (a linked footage folder is normal),
/// its fingerprint the check; a size-0 file reached that way is `changed`.
#[cfg(unix)]
#[test]
fn a_linked_folder_is_resolved_and_checked_by_its_fingerprint() {
    let tmp = TempDir::new().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let dir = base.join("p");
    fs::create_dir_all(dir.join("media")).unwrap();
    let fp = write(&base.join("outside"), "real.mov", 1);
    fs::write(base.join("outside").join("empty.mov"), b"").unwrap();
    let empty_fp = fin_probe::fingerprint(&base.join("outside").join("empty.mov")).unwrap();
    std::os::unix::fs::symlink(base.join("outside"), dir.join("linked")).unwrap();
    std::os::unix::fs::symlink(base.join("outside"), dir.join("media").join("deep")).unwrap();
    std::os::unix::fs::symlink(base.join("outside"), base.join("via")).unwrap();
    let through = base.join("via").join("real.mov");
    let p = one_clip(vec![
        media("a1", "linked/real.mov", &fp),
        media("a2", "media/deep/real.mov", "fp1:0000"),
        media("a3", through.to_str().unwrap(), &fp),
        media("a4", "linked/empty.mov", &empty_fp),
    ]);
    let f = facts(&at(p, &dir), "tl1", None, None, None).unwrap();
    let row = |a: &str| f.originals.iter().find(|o| o.asset == a).unwrap();
    for (a, matches) in [("a1", true), ("a2", false), ("a3", true)] {
        assert_eq!(row(a).state, OriginalState::Ok, "{a}");
        assert_eq!(row(a).fingerprint_matches, Some(matches), "{a}");
    }
    assert_eq!(row("a4").state, OriginalState::Changed);
}

#[test]
fn cloud_only_not_hydrated() {
    // A file that is gone while a sync client's stub stands for it (every OS's rule, 5D
    // Decision 12): cloud-only, never missing, and nothing is read.
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join(".clip.mov.icloud"), b"stub").unwrap();
    fs::write(tmp.path().join("doc.mov.nextcloud"), b"").unwrap();
    let p = one_clip(vec![
        media("a1", "clip.mov", "fp1:x"),
        media("a2", "doc.mov", "fp1:x"),
    ]);
    let f = facts(&at(p, tmp.path()), "tl1", None, None, None).unwrap();
    assert_eq!(state(&f, "a1"), OriginalState::CloudOnly);
    assert_eq!(state(&f, "a2"), OriginalState::CloudOnly);
    assert!(f.originals.iter().all(|o| o.fingerprint.is_none()));
}

/// With the library's test overlay (feature `test-hooks`): a real file whose attributes say it
/// is a placeholder (macOS `SF_DATALESS`, Windows recall bits) is recognised from the stat and
/// never opened: the overlay's open log has no line for it.
#[cfg(feature = "test-hooks")]
#[test]
fn cloud_only_placeholder_never_opened() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("media");
    let fp = write(&dir, "evicted.mov", 1);
    let fp2 = write(&dir, "local.mov", 2);
    // The open log lives outside the overlay's root.
    let logs = TempDir::new().unwrap();
    let log = logs.path().join("opens.ndjson");
    // At the project folder: originals are looked up from there (6E Task 7b re-check).
    let spec = serde_json::json!({
        "openLog": log,
        "paths": { "media/evicted.mov": { "placeholder": "dataless" } },
    });
    fs::write(
        tmp.path().join(fin_library::overlay::FILE),
        spec.to_string(),
    )
    .unwrap();
    let p = one_clip(vec![
        media("a1", "media/evicted.mov", &fp),
        media("a2", "media/local.mov", &fp2),
    ]);
    let f = facts(&at(p, tmp.path()), "tl1", None, None, None).unwrap();
    assert_eq!(state(&f, "a1"), OriginalState::CloudOnly);
    assert_eq!(f.originals[0].fingerprint, None);
    assert_eq!(state(&f, "a2"), OriginalState::Ok);
    let opens = fs::read_to_string(&log).unwrap_or_default();
    assert!(
        !opens.contains("evicted"),
        "the placeholder was opened: {opens}"
    );
}

/// A media original that opens is read from the same handle: its codecs (from its headers) are
/// listed; one that does not parse says why.
#[cfg(feature = "test-hooks")]
#[test]
fn codecs_from_the_headers() {
    use fin_probe::fixtures::{FixtureOpts, write_fixture_mp4};
    let tmp = TempDir::new().unwrap();
    let mp4 = tmp.path().join("clip.mp4");
    write_fixture_mp4(&mp4, FixtureOpts::default());
    let fp = fin_probe::fingerprint(&mp4).unwrap();
    let junk = write(tmp.path(), "junk.mov", 3);
    let p = one_clip(vec![
        media("a1", "clip.mp4", &fp),
        media("a2", "junk.mov", &junk),
    ]);
    let f = facts(&at(p, tmp.path()), "tl1", None, None, None).unwrap();
    assert_eq!(f.codecs.len(), 1, "{:?}", f.codecs);
    let c = &f.codecs[0];
    assert_eq!(c.asset, "a1");
    assert!(c.video.is_some() && c.audio.is_some(), "{c:?}");
    assert_eq!(f.originals[0].probe_error, None);
    assert_eq!(f.originals[1].state, OriginalState::Ok);
    assert!(f.originals[1].probe_error.is_some());
}

/// MEDIAIO-2 part 2: codecs come from the headers alone, so an original whose tables are over the
/// in-process probe's limit still has them, with no probe error and no table expanded.
#[cfg(feature = "test-hooks")]
#[test]
fn codecs_of_tables_over_the_in_process_limit() {
    use fin_probe::fixtures::write_sample_table_mp4;
    let tmp = TempDir::new().unwrap();
    let big = tmp.path().join("big.mp4");
    write_sample_table_mp4(&big, fin_probe::IN_PROCESS_MAX_SAMPLES + 1);
    assert!(fin_probe::in_process_limit(
        &fin_probe::probe(&big).unwrap_err()
    ));
    let fp = fin_probe::fingerprint(&big).unwrap();
    let f = facts(
        &at(one_clip(vec![media("a1", "big.mp4", &fp)]), tmp.path()),
        "tl1",
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(f.originals[0].probe_error, None);
    assert_eq!(f.originals[0].fingerprint_matches, Some(true));
    assert_eq!(f.codecs.len(), 1, "{:?}", f.codecs);
    assert!(f.codecs[0].video.is_some() && f.codecs[0].audio.is_some());
}

// ---- captions -------------------------------------------------------------------------------

fn sha(c: char) -> String {
    std::iter::repeat_n(c, 64).collect()
}

fn pin(family: &str, weight: u16, italic: bool, sha256: &str, scripts: &[&str]) -> FontPin {
    FontPin {
        family: family.into(),
        weight,
        italic,
        face: 0,
        sha256: sha256.into(),
        size: 10,
        format: FontFormat::Ttf,
        scripts: scripts.iter().map(|s| (*s).to_string()).collect(),
        source: FontSource::Catalog {
            entry: family.to_lowercase().replace(' ', "-"),
            style: weight.to_string(),
            catalog: "2026.11.1".into(),
        },
    }
}

fn caption(id: &str, start: i64, text: &str) -> Item {
    let block = CaptionBlock {
        words: vec![Word {
            text: text.into(),
            start: secs(0),
            end: secs(1),
        }],
        style: "preset:bold".into(),
        overrides: BTreeMap::new(),
        source: None,
    };
    Item::new(id, secs(start), secs(5), ItemBody::Caption { block })
}

#[test]
fn facts_measure_captions() {
    // `cap1` is Latin in the style's pinned face `a` (present); `cap2` is Arabic, whose only
    // face is the fallback `c`, which the measurer lacks.
    let tmp = TempDir::new().unwrap();
    let mut p = project(
        Vec::new(),
        vec![track(
            "t1",
            TrackKind::Caption,
            vec![caption("cap1", 0, "Hello"), caption("cap2", 10, "مرحبا")],
        )],
    );
    let bold = &preset("preset:bold").unwrap().text;
    let primary = pin(&bold.family, bold.weight, bold.italic, &sha('a'), &["Latn"]);
    p.fonts.pins.insert(
        font_key(&primary.family, primary.weight, primary.italic),
        primary,
    );
    let arabic = pin("Noto Sans Arabic", bold.weight, false, &sha('c'), &["Arab"]);
    let arabic_key = font_key(&arabic.family, arabic.weight, arabic.italic);
    p.fonts.pins.insert(arabic_key.clone(), arabic);
    p.fonts.fallback.push(arabic_key.clone());
    let m = FakeMeasurer::lacking(&[&sha('c')]);
    let f = facts(&at(p.clone(), tmp.path()), "tl1", None, None, Some(&m)).unwrap();
    let rows: Vec<_> = f
        .refs
        .unmeasured
        .iter()
        .map(|u| (u.item.as_str(), u.reason, u.keys.clone()))
        .collect();
    assert_eq!(
        rows,
        [("cap2", UnmeasuredReason::FontMissing, vec![arabic_key])]
    );
    assert!(f.refs.fonts.contains(&sha('a')) && f.refs.fonts.contains(&sha('c')));
    // Without a measurer every caption is unmeasured: the server always passes its own.
    let none = facts(&at(p, tmp.path()), "tl1", None, None, None).unwrap();
    assert_eq!(none.refs.unmeasured.len(), 2);
}

fn marker(label: &str) -> Op {
    fin_core::MarkerAdd {
        id: "$m".into(),
        timeline: "tl1".into(),
        at: secs(1),
        duration: None,
        label: label.into(),
        color: None,
    }
    .into()
}

// ---- the store: the rev, nothing written ----------------------------------------------------

struct Env {
    _tmp: TempDir,
    data: PathBuf,
    dir: PathBuf,
}

fn env() -> Env {
    let tmp = TempDir::new().unwrap();
    Env {
        data: tmp.path().join("server-data"),
        dir: tmp.path().join("p"),
        _tmp: tmp,
    }
}

fn tx(id: &str, base_rev: u64, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: MAIN.into(),
        base_rev,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    }
}

/// An `asset.add` of the project folder's file `rel` (a client's: a `project` location).
fn add(id: &str, rel: &str, fp: &str) -> Op {
    fin_core::AssetAdd::media(
        id,
        AssetLocation::project(rel),
        secs(60),
        Some(VideoInfo::coded(1920, 1080, secs(30))),
        None,
        fp,
    )
    .into()
}

fn insert(id: &str, asset: &str, at: i64) -> Op {
    fin_core::ItemInsert {
        id: id.into(),
        track: "t1".into(),
        at: secs(at),
        duration: secs(2),
        mode: fin_core::InsertMode::Overwrite,
        body: ItemBody::Clip {
            asset: asset.into(),
            source_in: secs(0),
            speed: secs(1),
        },
    }
    .into()
}

/// A lease clock that never moves: the beat thread beats once, right after the store takes its
/// lease, and nothing of the lease comes due again (the next beat, a failed one's retry, the
/// clock's probe, the idle release).
#[derive(Debug)]
struct Frozen(Instant);

impl MonoClock for Frozen {
    fn now(&self) -> Instant {
        self.0
    }
}

/// `a1` and a clip of it (rev 2), an original that exists, in a store, and the asset's id (it
/// carries the device tag, spec 4 §4.9.1). The store's lease runs on a [`Frozen`] clock.
fn stored(e: &Env) -> (Store, String) {
    let opts = OpenOptions {
        clock: Some(Arc::new(Frozen(Instant::now()))),
        ..OpenOptions::default()
    };
    let mut s = Store::create_with(&e.data, &e.dir, "Facts", secs(30), None, opts).unwrap();
    let fp = write(&e.dir, "media/a.mov", 1);
    let added = s
        .commit(tx("m1", 0, vec![add("$a", "media/a.mov", &fp)]))
        .unwrap();
    let a1 = added.bindings["$a"].clone();
    s.commit(tx("m2", 1, vec![insert("$c", &a1, 0)])).unwrap();
    (s, a1)
}

/// Waits for the one beat of `s`'s frozen lease clock ([`Frozen`]), which writes the project
/// folder's beat file: after it the beat thread writes nothing (#1044: a beat between two
/// snapshots once failed `facts_write_nothing`). The wait only guards against a hang.
fn beaten(s: &Store) {
    let table = s
        .lease()
        .expect("the creator holds main's lease")
        .scheduler();
    let t0 = Instant::now();
    while table.beats() + table.failed_beats() == 0 {
        assert!(
            t0.elapsed() < Duration::from_secs(60),
            "the lease never beat"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Every file below `root` with its bytes, except SQLite's shared-memory index (a reader
/// updates its read marks: not data). A file an open connection holds under a byte-range lock
/// (SQLite's database on Windows: `ERROR_LOCK_VIOLATION`, 33) is read through a mapped view,
/// which the lock does not refuse (#516).
#[cfg(windows)]
fn mapped(p: &Path) -> Vec<u8> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Memory::{
        CreateFileMappingW, FILE_MAP_READ, MapViewOfFile, PAGE_READONLY, UnmapViewOfFile,
    };
    let f = fs::File::open(p).unwrap();
    let len = usize::try_from(f.metadata().unwrap().len()).unwrap();
    if len == 0 {
        return Vec::new();
    }
    // SAFETY: a readable file handle; the bytes are copied out before the view and the mapping
    // are closed.
    unsafe {
        let m = CreateFileMappingW(
            f.as_raw_handle() as _,
            std::ptr::null(),
            PAGE_READONLY,
            0,
            0,
            std::ptr::null(),
        );
        assert!(!m.is_null(), "{p:?}: {}", std::io::Error::last_os_error());
        let v = MapViewOfFile(m, FILE_MAP_READ, 0, 0, len);
        assert!(
            !v.Value.is_null(),
            "{p:?}: {}",
            std::io::Error::last_os_error()
        );
        let bytes = std::slice::from_raw_parts(v.Value as *const u8, len).to_vec();
        UnmapViewOfFile(v);
        CloseHandle(m);
        bytes
    }
}

fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else if !p.to_string_lossy().ends_with("-shm") {
                let bytes = match fs::read(&p) {
                    #[cfg(windows)]
                    Err(e) if e.raw_os_error() == Some(33) => mapped(&p),
                    r => r.unwrap(),
                };
                out.insert(p.clone(), bytes);
            }
        }
    }
    out
}

#[test]
fn facts_write_nothing() {
    let e = env();
    let (s, a1) = stored(&e);
    beaten(&s);
    let before = (tree(&e.data), tree(&e.dir));
    let r = read(&s, MAIN, None).unwrap();
    let f = facts(&r, "tl1", None, None, Some(&FakeMeasurer::default())).unwrap();
    assert_eq!(f.rev, 2);
    assert_eq!(state(&f, &a1), OriginalState::Ok);
    assert_eq!(f.originals[0].fingerprint_matches, Some(true));
    let at1 = read(&s, MAIN, Some(1)).unwrap();
    assert_eq!(at1.rev, 1);
    assert_eq!(
        (tree(&e.data), tree(&e.dir)),
        before,
        "the facts wrote something"
    );
    assert!(!e.data.join("jobs").exists(), "a job directory was made");
}

#[test]
fn facts_at_rev() {
    let e = env();
    let (mut s, a1) = stored(&e);
    let at2 = facts(&read(&s, MAIN, None).unwrap(), "tl1", None, None, None).unwrap();
    // A commit after rev 2 adds a second original; the facts at 2 ignore it.
    let fp = write(&e.dir, "media/b.mov", 2);
    let added = s
        .commit(tx("m3", 2, vec![add("$b", "media/b.mov", &fp)]))
        .unwrap();
    let a2 = &added.bindings["$b"];
    s.commit(tx("m4", 3, vec![insert("$d", a2, 2)])).unwrap();
    let head = facts(&read(&s, MAIN, None).unwrap(), "tl1", None, None, None).unwrap();
    assert_eq!(
        (head.rev, assets_of(&head)),
        (4, vec![a1.as_str(), a2.as_str()])
    );
    let again = facts(&read(&s, MAIN, Some(2)).unwrap(), "tl1", None, None, None).unwrap();
    assert_eq!(again, at2);
    assert_eq!(again.digest(), at2.digest());
    // A rev past the head is not a state the store has.
    let err = read(&s, MAIN, Some(9)).err().unwrap();
    assert_eq!(err.code, "REV_UNAVAILABLE");
}

#[test]
fn digest_pins_the_record_at_rev() {
    // A 4B import rewind deletes the rows at seq >= R and the winning line takes those seqs
    // again: a record that changes nothing the facts list must still change the digest.
    let e = env();
    let (mut s, _) = stored(&e);
    s.commit(tx("m3", 2, vec![marker("first")])).unwrap();
    let before = facts(&read(&s, MAIN, Some(3)).unwrap(), "tl1", None, None, None).unwrap();
    assert!(
        before
            .tx_hash
            .as_deref()
            .is_some_and(|h| h.starts_with("blake3:"))
    );
    let conn = rusqlite::Connection::open(s.db_path()).unwrap();
    for table in ["txs", "snapshots"] {
        conn.execute(
            &format!("DELETE FROM {table} WHERE branch = 'main' AND seq >= 3"),
            [],
        )
        .unwrap();
    }
    drop(conn);
    // The winning line's record changes nothing the facts list (a marker's label).
    s.commit(tx("other", 2, vec![marker("second")])).unwrap();
    let after = facts(&read(&s, MAIN, Some(3)).unwrap(), "tl1", None, None, None).unwrap();
    assert_eq!(
        (after.rev, &after.range, &after.refs, &after.originals),
        (before.rev, &before.range, &before.refs, &before.originals)
    );
    assert_ne!(after.tx_hash, before.tx_hash);
    assert_ne!(after.digest(), before.digest());
    // The head's facts name its record too.
    let head = facts(&read(&s, MAIN, None).unwrap(), "tl1", None, None, None).unwrap();
    assert_eq!(head.tx_hash, after.tx_hash);
}

/// The process's dataless policy is set before any original is opened (5D Decision 6): on
/// macOS access to a dataless item then fails instead of downloading it; elsewhere there is
/// no such policy.
#[test]
fn facts_deny_dataless_materialisation() {
    use fin_library::process::{DatalessPolicy, dataless_policy};
    let tmp = TempDir::new().unwrap();
    let fp = write(tmp.path(), "a.mov", 1);
    let p = one_clip(vec![media("a1", "a.mov", &fp)]);
    facts(&at(p, tmp.path()), "tl1", None, None, None).unwrap();
    let want = if cfg!(target_os = "macos") {
        DatalessPolicy::Off
    } else {
        DatalessPolicy::NotApplicable
    };
    assert_eq!(dataless_policy().unwrap(), want);
}

#[test]
fn a_parent_that_is_a_file_is_missing() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("plain"), b"x").unwrap();
    let p = one_clip(vec![media("a1", "plain/a.mov", "fp1:x")]);
    let f = facts(&at(p, tmp.path()), "tl1", None, None, None).unwrap();
    assert_eq!(state(&f, "a1"), OriginalState::Missing);
}

/// A placeholder directory (its listing not local) is recognised from its own attributes, read
/// from its parent, before it is opened or listed: the overlay logs no `openDir`/`readDir`.
#[cfg(feature = "test-hooks")]
#[test]
fn a_placeholder_parent_is_cloud_only_and_never_opened() {
    let tmp = TempDir::new().unwrap();
    let fp = write(tmp.path(), "cloud/a.mov", 1);
    // The overlay's log lives outside the root it covers.
    let logs = TempDir::new().unwrap();
    let log = logs.path().join("opens.ndjson");
    let spec = serde_json::json!({
        "openLog": log,
        "paths": { "cloud": { "placeholder": "dataless" } },
    });
    fs::write(
        tmp.path().join(fin_library::overlay::FILE),
        spec.to_string(),
    )
    .unwrap();
    let p = one_clip(vec![media("a1", "cloud/a.mov", &fp)]);
    let f = facts(&at(p, tmp.path()), "tl1", None, None, None).unwrap();
    assert_eq!(state(&f, "a1"), OriginalState::CloudOnly);
    assert_eq!(f.originals[0].fingerprint, None);
    let opens = fs::read_to_string(&log).unwrap_or_default();
    assert!(
        !opens.contains("cloud"),
        "the placeholder directory was opened: {opens}"
    );
}

// ---- size -----------------------------------------------------------------------------------

#[test]
fn large_project_facts_time() {
    // A 2 h timeline of 2,000 items over 20 originals: the walk is per item, not per frame.
    let tmp = TempDir::new().unwrap();
    let assets: Vec<Asset> = (0..20)
        .map(|i| {
            let rel = format!("media/a{i}.mov");
            let fp = write(tmp.path(), &rel, i as u8);
            media(&format!("a{i}"), &rel, &fp)
        })
        .collect();
    let step = r("18/5"); // 3.6 s: 2,000 items make 7,200 s.
    let items = (0..2000)
        .map(|i| {
            let start = step.checked_mul(Rational::from_int(i)).unwrap();
            Item::clip(
                format!("c{i}"),
                format!("a{}", i % 20),
                start,
                secs(0),
                step,
            )
        })
        .collect();
    let p = project(assets, vec![track("v1", TrackKind::Video, items)]);
    let t = Instant::now();
    let f = facts(
        &at(p, tmp.path()),
        "tl1",
        None,
        None,
        Some(&FakeMeasurer::default()),
    )
    .unwrap();
    let took = t.elapsed();
    assert_eq!(f.range.to, secs(7200));
    assert_eq!(f.originals.len(), 20);
    assert_eq!(f.refs.items.len(), 2000);
    assert!(took < Duration::from_secs(2), "facts took {took:?}");
}

/// A Lottie template asset `id` of composition `w × h` at `path`.
fn template(id: &str, path: &str, fp: &str, (w, h): (u32, u32)) -> Asset {
    let mut a = media(id, path, fp);
    a.kind = AssetKind::LottieTemplate;
    (a.video, a.duration) = (None, None);
    a.lottie = Some(fin_core::LottieInfo {
        width: w,
        height: h,
        rate: secs(30),
        duration: secs(4),
        slots: Vec::new(),
        fonts: Vec::new(),
    });
    a
}

/// A graphic item of template `asset` whose scale eases 0.5 → 1 with a `bezier:0.3,3,0.7,1`
/// overshoot over its first second.
fn keyed_graphic(id: String, asset: &str, start: Rational, d: Rational) -> Item {
    let mut g = Item::new(
        id,
        start,
        d,
        ItemBody::Graphic {
            asset: asset.into(),
            slots: BTreeMap::new(),
            source_in: secs(0),
        },
    );
    let kf = |at: Rational, v: f64, interp: fin_core::Interp| fin_core::Keyframe {
        id: format!("k{at}"),
        at,
        value: fin_core::ParamValue::Vec2([v, v]),
        interp,
    };
    let ease = fin_core::Interp::Bezier {
        x1: 0.3,
        y1: 3.0,
        x2: 0.7,
        y2: 1.0,
    };
    g.common.keyframes.insert(
        "transform.scale".into(),
        vec![
            kf(secs(0), 0.5, ease),
            kf(secs(1), 1.0, fin_core::Interp::Linear),
        ],
    );
    g
}

/// 6E Task 19: a graphic's `templates` bound is `fit × S` (S the overshoot's peak over the
/// range), and a 2 h timeline of 2,000 keyframed graphics still takes the facts in < 2 s.
#[test]
fn large_project_facts_time_with_keyframed_graphics() {
    let tmp = TempDir::new().unwrap();
    let fp = write(tmp.path(), "media/t.json", 9);
    let assets = vec![template("t1", "media/t.json", &fp, (512, 512))];
    let step = r("18/5");
    let items = (0..2000)
        .map(|i| {
            let start = step.checked_mul(Rational::from_int(i)).unwrap();
            keyed_graphic(format!("g{i}"), "t1", start, step)
        })
        .collect();
    let p = project(assets, vec![track("v1", TrackKind::Video, items)]);
    let t = Instant::now();
    let f = facts(
        &at(p, tmp.path()),
        "tl1",
        None,
        None,
        Some(&FakeMeasurer::default()),
    )
    .unwrap();
    let took = t.elapsed();
    assert_eq!(f.templates.len(), 2000);
    let b = &f.templates[0];
    // fit: 512² contained in 1080p = 1080/512; S = 0.5 + 0.5 × 81/49 (the peak at s = 3/7).
    let want = 1080.0 / 512.0 * (0.5 + 0.5 * 81.0 / 49.0);
    assert_eq!(
        (b.item.as_str(), b.asset.as_str(), b.width, b.height),
        ("g0", "t1", 512, 512)
    );
    // Rounded up (an upper bound), by at most a few millionths over the two roundings.
    let got = b.scale as f64 / 1e6;
    assert!(got >= want && got - want < 3e-6, "{} for {want}", b.scale);
    assert!(took < Duration::from_secs(2), "facts took {took:?}");
}

/// Schema 9 (plan arch-schema9 step 9.1): each original is found under the request's roots; a
/// library or linked folder this server has no folder for is `unmapped`, and a `legacy`
/// asset's `fp1` (schema 8's, with the file's mtime) is compared as `fp1`.
#[test]
fn originals_under_roots_and_a_legacy_fp1() {
    let tmp = TempDir::new().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let dir = base.join("p");
    let lib = base.join("lib");
    let fp_lib = write(&lib, "day1/a.mov", 3);
    let fp_proj = write(&dir, "media/b.mov", 4);
    let old = dir.join("media").join("b.mov");
    let fp1 = {
        let mut f = fs::File::open(&old).unwrap();
        let meta = fin_probe::FileMeta::of(&f.metadata().unwrap());
        fin_probe::fp1_reader(&mut f, meta).unwrap()
    };
    let lib_id = "01jd0000000000000000000001";
    let with = |id: &str, loc: AssetLocation, fp: &str| {
        let mut a = media(id, "x", fp);
        a.location = loc;
        a
    };
    let p = one_clip(vec![
        with("a1", AssetLocation::library(lib_id, "day1/a.mov"), &fp_lib),
        with("a2", AssetLocation::project("media/b.mov"), &fp_proj),
        with(
            "a3",
            AssetLocation::folder("01jd0000000000000000000009", "a.mov"),
            &fp_lib,
        ),
        with("a4", AssetLocation::legacy(old.to_str().unwrap()), &fp1),
    ]);
    let mut r = at(p, &dir);
    r.roots.libraries.insert(lib_id.into(), lib);
    let f = facts(&r, "tl1", None, None, None).unwrap();
    let row = |a: &str| f.originals.iter().find(|o| o.asset == a).unwrap();
    assert_eq!(row("a1").state, OriginalState::Ok);
    assert_eq!(row("a1").fingerprint_matches, Some(true));
    assert_eq!(row("a2").fingerprint_matches, Some(true));
    assert_eq!(row("a3").state, OriginalState::Unmapped);
    assert_eq!(row("a4").state, OriginalState::Ok);
    assert_eq!(
        row("a4").fingerprint_matches,
        Some(true),
        "fp1 checked as fp1"
    );
    assert_eq!(
        row("a4").fingerprint.as_deref(),
        Some(fp_proj.as_str()),
        "the file's fp2"
    );
}

/// The store's project folder is the project's (#641): a request whose `Roots.project` names
/// another folder cannot redirect a project-relative location there.
#[test]
fn the_store_folder_is_the_project_root_whatever_the_request_names() {
    let e = env();
    let (s, a1) = stored(&e);
    let decoy = e._tmp.path().join("decoy");
    let decoy_fp = write(&decoy, "media/a.mov", 9);
    let r = facts::read(&s, MAIN, None, Roots::project_only(&decoy)).unwrap();
    assert_eq!(
        r.roots.project,
        s.project_dir(),
        "the request's folder kept"
    );
    let f = facts(&r, "tl1", None, None, None).unwrap();
    let row = f.originals.iter().find(|o| o.asset == a1).unwrap();
    assert_eq!(row.state, OriginalState::Ok);
    assert_eq!(
        row.fingerprint_matches,
        Some(true),
        "the decoy's file was read"
    );
    assert_ne!(row.fingerprint.as_deref(), Some(decoy_fp.as_str()));
}
