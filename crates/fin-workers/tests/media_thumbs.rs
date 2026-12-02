//! `media.thumbs` v1 (plan 6B-1 Task 15, Decision 17), driven over the envelope as a host
//! drives it (`fin-workers media`, cold): thumbnails at the frames `frame_at` picks (ties
//! included), filmstrip sprites and their `strip.json`, items that survive a crash, the `1080`
//! proxy read in place of the original, and the typed refusals. Needs a GPU adapter for the
//! scale pass (`FIN_GPU`; skipped with a notice without one, failed with `FIN_REQUIRE_GPU=1`).
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use crate::media_support;
use crate::support;

use std::fs::File;
use std::path::{Path, PathBuf};

use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_codecs::{FrameReader, ProbeResult};
use fin_container::{Demuxer, Limits};
use fin_core::Rational;
use fin_jobs::HostMsg;
use fin_media::backend::VendorClass;
use fin_media::cache::{EntryMeta, META_FILE};
use fin_media::colour::{ChromaSiting, Matrix, Primaries, Range, Transfer};
use fin_media::jobs::{
    Bound, InputName, MANIFEST_VERSION, ManifestAsset, ManifestFonts, ManifestProxy, ProxyCodec,
    ProxyParams, ProxyResult, ProxyTier, RenderManifest, StripIndex, ThumbItem, ThumbsMode,
    ThumbsParams, ThumbsRun, proxy_key, thumbs_key,
};
use fin_media::testing::{Rect, read_id_rgba, read_id_y};
use fin_media::{ColourTags, Rotation, SampleTable, Size, frame_at};
use media_support::{av1_decoder, gpu_or_skip, hdr_mapping, read_png, read_png_typed, worker_env};
use serde_json::{Value, json};
use support::{End, Ev, Job, Proc, Run, binding, bound_file, no_calls, spawn_with, write_manifest};

const FP: &str = "fp";

const PQ: ColourTags = ColourTags {
    primaries: Primaries::Bt2020,
    transfer: Transfer::Pq,
    matrix: Matrix::Bt2020Ncl,
    range: Range::Limited,
    siting: ChromaSiting::Left,
};

fn r(n: i64, d: i64) -> Rational {
    Rational::new(n, d).unwrap()
}

struct Clip {
    _dir: tempfile::TempDir,
    path: PathBuf,
}

fn clip(spec: &ClipSpec) -> Clip {
    let dir = tempfile::tempdir().unwrap();
    let path = std::fs::canonicalize(dir.path()).unwrap().join("clip.mp4");
    std::fs::write(&path, pattern_clip(spec).unwrap()).unwrap();
    Clip { _dir: dir, path }
}

fn spec(frames: u32, size: Size) -> ClipSpec {
    ClipSpec {
        frames,
        size,
        keyint: 10,
        ..ClipSpec::default()
    }
}

/// A job whose manifest names asset `a1` (fingerprint `fp`) at `path`, or no file.
fn job_for(fp: &str, path: Option<&Path>) -> Job {
    job_with(fp, path, None)
}

/// [`job_for`], its manifest listing `proxy` for the asset (as the host's `attachProxies` does).
fn job_with(fp: &str, path: Option<&Path>, proxy: Option<&Filed>) -> Job {
    let job = Job::new();
    let m = RenderManifest {
        version: MANIFEST_VERSION,
        assets: vec![ManifestAsset {
            asset: "a1".into(),
            kind: fin_core::AssetKind::Media,
            fingerprint: fp.into(),
            input: InputName::asset("a1").unwrap(),
            proxies: proxy.map(|f| vec![f.listed.clone()]).unwrap_or_default(),
        }],
        fonts: ManifestFonts::default(),
        pcm: Default::default(),
    };
    let mut b = binding([(
        InputName::asset("a1").unwrap(),
        path.map_or(Bound::absent(None), bound_file),
    )]);
    if let Some(f) = proxy {
        b.inputs
            .insert(f.listed.input.clone(), support::bound_dir(&f.dir));
    }
    write_manifest(&job, &m, &b);
    job
}

fn params(fp: &str, mode: ThumbsMode) -> ThumbsParams {
    ThumbsParams {
        fingerprint: fp.into(),
        asset: "a1".into(),
        key: thumbs_key(fp, &mode, av1_decoder().1).to_string(),
        mode,
        decoder_class: av1_decoder().1,
        only: None,
        project_id: None,
        branch: None,
        display: None,
    }
}

fn times_mode(times: Vec<Rational>, max_side: u32) -> ThumbsMode {
    ThumbsMode::Thumbs { times, max_side }
}

fn run_params(job: &Job, p: &Value) -> Run {
    let mut w: Proc = spawn_with(&["media"], &worker_env());
    w.hello();
    let start = job.start("media.thumbs", p.clone(), &["in/manifest.json", "out/"]);
    w.send(&HostMsg::Start(start));
    w.drive(no_calls)
}

fn go(job: &Job, p: &ThumbsParams) -> Run {
    run_params(job, &serde_json::to_value(p).unwrap())
}

fn items(run: &Run) -> Vec<(String, ThumbItem)> {
    run.events
        .iter()
        .filter_map(|e| match e {
            Ev::Item(i, Some(v)) => Some((i.clone(), serde_json::from_value(v.clone()).unwrap())),
            _ => None,
        })
        .collect()
}

fn failed(run: &Run) -> Vec<(String, String)> {
    run.events
        .iter()
        .filter_map(|e| match e {
            Ev::ItemFailed(i, code) => Some((i.clone(), code.clone())),
            _ => None,
        })
        .collect()
}

fn result(run: &Run) -> ThumbsRun {
    match &run.end {
        End::Result(v) => serde_json::from_value(v.clone()).unwrap(),
        other => panic!("{other:?}"),
    }
}

fn entry(job: &Job, key: &str) -> PathBuf {
    job.out().join(key)
}

fn meta(job: &Job, key: &str) -> EntryMeta {
    serde_json::from_slice(&std::fs::read(entry(job, key).join(META_FILE)).unwrap()).unwrap()
}

fn table_of(path: &Path) -> SampleTable {
    Demuxer::open(File::open(path).unwrap(), &Limits::default())
        .unwrap()
        .video()
        .unwrap()
        .table
        .clone()
}

/// Every frame id of `path` in presentation order.
fn ids(path: &Path) -> Vec<Option<u32>> {
    let mut reader = FrameReader::open(
        File::open(path).unwrap(),
        &Limits::default(),
        &ProbeResult::software_only(),
    )
    .unwrap();
    (0..reader.table().len())
        .map(|i| {
            let f = reader.frame(i).unwrap();
            let p = &f.planes[0];
            let y: Vec<u8> = (0..f.size.height)
                .flat_map(|row| p.row(row, 1).to_vec())
                .collect();
            read_id_y(&y, f.size.width, f.size.height)
        })
        .collect()
}

/// The frame id a PNG (or a tile of a sprite at `x`) shows.
fn id_of(png: &Path, x: u32, tile: Size) -> Option<u32> {
    let (size, rgba) = read_png(png);
    read_id_rgba(
        &rgba,
        size.width,
        size.height,
        Rect {
            x: x as f64,
            y: 0.0,
            width: tile.width as f64,
            height: tile.height as f64,
        },
    )
}

#[test]
fn thumb_frame_ids_follow_frame_at() {
    if !gpu_or_skip("thumb_frame_ids_follow_frame_at") {
        return;
    }
    let c = clip(&ClipSpec {
        vfr: true,
        ..spec(20, Size::new(320, 180))
    });
    let table = table_of(&c.path);
    let want_ids = ids(&c.path);
    assert!(want_ids.iter().all(Option::is_some));
    // Every midpoint between two frames (a tie: the earlier frame), just after it (the later),
    // before the first frame and past the end.
    let mut times = vec![r(-0, 1)];
    let f = table.frames();
    for i in 0..table.len() - 1 {
        let mid = r(f[i].pts + f[i + 1].pts, 2 * table.timescale() as i64);
        times.push(mid);
        times.push(r(
            (f[i].pts + f[i + 1].pts) * 1_000_000 + 1,
            2 * table.timescale() as i64 * 1_000_000,
        ));
    }
    times.push(r(1000, 1));
    times.truncate(64);
    let p = params(FP, times_mode(times.clone(), 320));
    let job = job_for(FP, Some(&c.path));
    let run = go(&job, &p);
    let got = items(&run);
    assert_eq!(got.len(), times.len(), "{:?}", run.end);
    assert!(failed(&run).is_empty());
    let r = result(&run);
    assert!(r.complete, "{r:?}");
    assert_eq!(r.source, "original");
    let dir = entry(&job, &p.key);
    for (n, (item, v)) in got.iter().enumerate() {
        assert_eq!(item, &n.to_string());
        let at = frame_at(&table, times[n]);
        assert_eq!(v.frame, Some(at.index as u64), "time {}", times[n]);
        assert_eq!(v.at, Some(times[n]));
        assert_eq!((v.width, v.height), (320, 180), "never upscaled");
        assert_eq!(v.file, format!("t{n}.png"));
        assert_eq!(
            id_of(&dir.join(&v.file), 0, Size::new(320, 180)),
            want_ids[at.index],
            "time {} (frame {})",
            times[n],
            at.index
        );
    }
    // The entry is what the cache commits: listed files, a key that recomputes.
    let m = meta(&job, &p.key);
    m.check().unwrap();
    assert_eq!(m.recipe, "thumbs");
    let names: Vec<_> = m.files.iter().map(|f| f.name.clone()).collect();
    assert_eq!(
        names,
        (0..times.len())
            .map(|i| format!("t{i}.png"))
            .collect::<Vec<_>>()
    );
    assert_eq!(m.decoder_class, av1_decoder().1);
}

#[test]
fn thumbnails_fit_max_side_and_stand_upright() {
    if !gpu_or_skip("thumbnails_fit_max_side_and_stand_upright") {
        return;
    }
    // 1280 × 720 to 512 × 288; a clip coded 320 × 180 and rotated 90° is shown 180 × 320.
    let wide = clip(&spec(6, Size::new(1280, 720)));
    let rotated = clip(&ClipSpec {
        rotation: Rotation::R90,
        ..spec(6, Size::new(320, 180))
    });
    for (c, max_side, want) in [
        (&wide, 512, (512, 288)),
        (&wide, 100, (100, 56)),
        (&rotated, 256, (144, 256)),
        (&rotated, 512, (180, 320)),
    ] {
        let p = params(FP, times_mode(vec![r(0, 1), r(1, 10)], max_side));
        let job = job_for(FP, Some(&c.path));
        let run = go(&job, &p);
        let got = items(&run);
        assert_eq!(got.len(), 2, "{:?}", run.end);
        for (_, v) in &got {
            assert_eq!((v.width, v.height), want, "max side {max_side}");
            let (colour, size, rgba) = read_png_typed(&entry(&job, &p.key).join(&v.file));
            // An opaque thumbnail is written as RGB (#362).
            assert_eq!(colour, png::ColorType::Rgb);
            assert_eq!((size.width, size.height), want);
            assert_eq!(rgba.len(), (want.0 * want.1 * 4) as usize);
        }
    }
    // The ids survive the scale on the unrotated clip.
    let p = params(FP, times_mode(vec![r(2, 30)], 512));
    let job = job_for(FP, Some(&wide.path));
    let run = go(&job, &p);
    let v = &items(&run)[0].1;
    assert_eq!(
        id_of(&entry(&job, &p.key).join(&v.file), 0, Size::new(512, 288)),
        Some(2)
    );
}

#[test]
fn strip_index_times() {
    if !gpu_or_skip("strip_index_times") {
        return;
    }
    // 25 frames at 2 fps: 12.5 s, so 13 tiles (one per second) in 2 sprites (10 s each).
    let c = clip(&ClipSpec {
        rate: Rational::from_int(2),
        ..spec(25, Size::new(640, 360))
    });
    let table = table_of(&c.path);
    let want_ids = ids(&c.path);
    let mode = ThumbsMode::Strip {
        tile_height: 180,
        sprites: 2,
    };
    let p = params(FP, mode);
    let job = job_for(FP, Some(&c.path));
    let run = go(&job, &p);
    let got = items(&run);
    assert_eq!(
        got.iter().map(|(i, _)| i.as_str()).collect::<Vec<_>>(),
        ["0", "1"],
        "{:?}",
        run.end
    );
    assert!(result(&run).complete);
    let dir = entry(&job, &p.key);
    let index: StripIndex =
        serde_json::from_slice(&std::fs::read(dir.join("strip.json")).unwrap()).unwrap();
    assert_eq!((index.tile_width, index.tile_height), (320, 180));
    assert_eq!((index.tile_seconds, index.sprite_seconds), (1, 10));
    assert_eq!(index.sprites.len(), 2);
    assert_eq!(index.sprites[0].file, "s0.png");
    assert_eq!(index.sprites[1].file, "s1.png");
    assert_eq!(index.sprites[0].tiles.len(), 10);
    assert_eq!(index.sprites[1].tiles.len(), 3);
    let tile = Size::new(index.tile_width, index.tile_height);
    for (k, sprite) in index.sprites.iter().enumerate() {
        let (colour, size, _) = read_png_typed(&dir.join(&sprite.file));
        assert_eq!(colour, png::ColorType::Rgb, "sprite {k}");
        assert_eq!(
            (size.width, size.height),
            (tile.width * sprite.tiles.len() as u32, 180),
            "sprite {k}"
        );
        assert_eq!(got[k].1.tiles, Some(sprite.tiles.len() as u32));
        assert_eq!(got[k].1.file, sprite.file);
        for (n, t) in sprite.tiles.iter().enumerate() {
            let j = (10 * k + n) as i64;
            assert_eq!(t.at, r(j, 1), "sprite {k} tile {n}");
            let at = frame_at(&table, t.at);
            assert_eq!(t.frame, at.index as u64);
            assert_eq!(at.index as i64, 2 * j, "2 fps: one frame per half second");
            assert_eq!(
                id_of(&dir.join(&sprite.file), n as u32 * tile.width, tile),
                want_ids[at.index],
                "sprite {k} tile {n}"
            );
        }
    }
    let m = meta(&job, &p.key);
    m.check().unwrap();
    assert_eq!(m.recipe, "strip");
    let names: Vec<_> = m.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["s0.png", "s1.png", "strip.json"]);
    // A host that planned another sprite count is refused before anything is written.
    let wrong = params(
        FP,
        ThumbsMode::Strip {
            tile_height: 180,
            sprites: 3,
        },
    );
    let job = job_for(FP, Some(&c.path));
    let run = go(&job, &wrong);
    let codes: Vec<_> = failed(&run).into_iter().map(|(_, c)| c).collect();
    assert_eq!(codes, ["PLAN_MISMATCH"; 3], "{:?}", run.end);
    assert!(!entry(&job, &wrong.key).join("s0.png").exists());
}

#[test]
fn crash_keeps_done_items() {
    if !gpu_or_skip("crash_keeps_done_items") {
        return;
    }
    let c = clip(&spec(12, Size::new(320, 180)));
    // The test hook kills the worker after it acknowledged its second item.
    // `CrashAfter(2)` (`src/media/fp_faults.rs`).
    let fp = "fp2:7e57fa1706020000000000000000000000000000000000000000000000000000";
    let times: Vec<_> = (0..5).map(|i| r(i, 10)).collect();
    let p = params(fp, times_mode(times, 320));
    let job = job_for(fp, Some(&c.path));
    let first = go(&job, &p);
    assert!(matches!(first.end, End::Died(_)), "{:?}", first.end);
    let acked: Vec<_> = items(&first).into_iter().map(|(i, _)| i).collect();
    assert_eq!(acked, ["0", "1"], "{:?}", first.events);
    let dir = entry(&job, &p.key);
    assert!(
        !dir.join(META_FILE).exists(),
        "an unfinished entry has no meta.json"
    );
    let before: Vec<_> = ["t0.png", "t1.png"]
        .iter()
        .map(|f| {
            let m = std::fs::metadata(dir.join(f)).unwrap();
            (std::fs::read(dir.join(f)).unwrap(), m.modified().unwrap())
        })
        .collect();

    // The retry the engine makes: the same params restricted to the items it has not
    // acknowledged, in the same job directory.
    let mut retry = p.clone();
    retry.only = Some(vec!["2".into(), "3".into(), "4".into()]);
    let second = go(&job, &retry);
    let got: Vec<_> = items(&second).into_iter().map(|(i, _)| i).collect();
    assert_eq!(got, ["2", "3", "4"], "{:?}", second.end);
    let r = result(&second);
    assert!(r.complete);
    assert_eq!(r.made, 3);
    for (i, f) in ["t0.png", "t1.png"].iter().enumerate() {
        let m = std::fs::metadata(dir.join(f)).unwrap();
        assert_eq!(
            (std::fs::read(dir.join(f)).unwrap(), m.modified().unwrap()),
            before[i],
            "{f} was kept, not made again"
        );
    }
    let m = meta(&job, &p.key);
    m.check().unwrap();
    assert_eq!(m.files.len(), 5);
    assert_eq!(
        m.bytes().unwrap(),
        m.files.iter().map(|f| f.bytes).sum::<u64>()
    );
}

/// An entry that fails its check once every item is acknowledged (#596): the items keep their
/// one report each, and the refusal is the job's. This pins the outcome, not `run`'s
/// `Fail::Item → Fail::Job` mapping after `finish`: unlike frames' (#254, `MEDIA_CORRUPT`),
/// thumbs' `finish` has no item-class error today (`exists` and the entry files fail as the
/// job's already), so the mapping is defensive until one is added.
#[test]
fn a_failed_finish_fails_the_job_not_the_acknowledged_items() {
    if !gpu_or_skip("a_failed_finish_fails_the_job_not_the_acknowledged_items") {
        return;
    }
    let c = clip(&spec(12, Size::new(320, 180)));
    // `CrashAfter(2)` (`src/media/fp_faults.rs`), as `crash_keeps_done_items`.
    let fp = "fp2:7e57fa1706020000000000000000000000000000000000000000000000000000";
    let times: Vec<_> = (0..4).map(|i| r(i, 10)).collect();
    let p = params(fp, times_mode(times, 320));
    let job = job_for(fp, Some(&c.path));
    let first = go(&job, &p);
    assert!(matches!(first.end, End::Died(_)), "{:?}", first.end);
    // `t0.png`, kept from the first attempt, is now a link: the finish refuses to open it.
    let dir = entry(&job, &p.key);
    std::fs::remove_file(dir.join("t0.png")).unwrap();
    if !link(&dir.join("t1.png"), &dir.join("t0.png")) {
        eprintln!("skipped: no symlink privilege");
        return;
    }
    let mut retry = p.clone();
    retry.only = Some(vec!["2".into(), "3".into()]);
    let second = go(&job, &retry);
    let got: Vec<_> = items(&second).into_iter().map(|(i, _)| i).collect();
    assert_eq!(got, ["2", "3"], "{:?}", second.events);
    assert_eq!(failed(&second), [], "acknowledged items reported again");
    match &second.end {
        End::Error(e) => assert_eq!(
            (e.code.as_str(), e.details["reason"].as_str()),
            ("SHM_REFUSED", Some("link")),
            "{e:?}"
        ),
        other => panic!("the job fails: {other:?}"),
    }
    assert!(!dir.join(META_FILE).exists());
}

/// A file link at `at`; `false` where links cannot be made (Windows without the symlink
/// privilege or Developer Mode, #689).
#[cfg(unix)]
fn link(target: &Path, at: &Path) -> bool {
    std::os::unix::fs::symlink(target, at).unwrap();
    true
}

#[cfg(windows)]
fn link(target: &Path, at: &Path) -> bool {
    match std::os::windows::fs::symlink_file(target, at) {
        Ok(()) => true,
        // ERROR_PRIVILEGE_NOT_HELD: no symlink privilege or Developer Mode; anything else fails.
        Err(e) if e.raw_os_error() == Some(1314) => false,
        Err(e) => panic!("{e}"),
    }
}

/// Makes the `1080` proxy of `spec` and returns its job (the entry is `out/<key>/`).
fn made_proxy(c: &Clip) -> (Job, String) {
    let tier = ProxyTier::Preview;
    let key = proxy_key(
        FP,
        tier,
        ProxyCodec::Av1,
        av1_decoder().1,
        fin_media::jobs::ProxySourceAudio::None,
    )
    .to_string();
    let p = ProxyParams {
        fingerprint: FP.into(),
        tier,
        codec: ProxyCodec::Av1,
        decoder_class: av1_decoder().1,
        audio: fin_media::jobs::ProxySourceAudio::None,
        key: key.clone(),
        asset: Some("a1".into()),
        file: None,
        project_id: None,
        branch: None,
        display: None,
        intra_ok: false,
    };
    let job = job_for(FP, Some(&c.path));
    let mut w: Proc = spawn_with(&["media"], &worker_env());
    w.hello();
    let start = job.start(
        "media.proxy",
        serde_json::to_value(&p).unwrap(),
        &["in/manifest.json", "out/"],
    );
    w.send(&HostMsg::Start(start));
    let run = w.drive(no_calls);
    let made = run
        .events
        .iter()
        .find_map(|e| match e {
            Ev::Item(_, Some(v)) => Some(serde_json::from_value::<ProxyResult>(v.clone()).unwrap()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no proxy: {:?}", run.end));
    assert_eq!(made.key, key);
    (job, key)
}

/// A proxy entry filed as the media cache files it (`<root>/<key[0..2]>/<key>/`).
struct Filed {
    _root: tempfile::TempDir,
    dir: PathBuf,
    listed: ManifestProxy,
}

/// Files the `out/<key>/` that `made_proxy`'s job made the way the cache does.
fn file_proxy(job: &Job, key: &str) -> Filed {
    let root = tempfile::tempdir().unwrap();
    let dir = std::fs::canonicalize(root.path())
        .unwrap()
        .join(&key[..2])
        .join(key);
    std::fs::create_dir_all(&dir).unwrap();
    for f in ["proxy.mp4", "table.bin", "meta.json"] {
        std::fs::copy(entry(job, key).join(f), dir.join(f)).unwrap();
    }
    let listed = ManifestProxy {
        tier: ProxyTier::Preview,
        key: key.into(),
        input: InputName::cache(key).unwrap(),
        codec: ProxyCodec::Av1,
    };
    Filed {
        _root: root,
        dir,
        listed,
    }
}

#[test]
fn reads_proxy_when_present() {
    if !gpu_or_skip("reads_proxy_when_present") {
        return;
    }
    // A VFR clip, so the proxy's frame i only matches the original's through `table.bin`.
    let c = clip(&ClipSpec {
        vfr: true,
        ..spec(20, Size::new(1280, 720))
    });
    let table = table_of(&c.path);
    let want_ids = ids(&c.path);
    let (proxy_job, key) = made_proxy(&c);
    let f = table.frames();
    let times: Vec<Rational> = (0..table.len() - 1)
        .step_by(3)
        .map(|i| r(f[i].pts + f[i + 1].pts, 2 * table.timescale() as i64))
        .chain([r(0, 1), r(1000, 1)])
        .collect();
    let p = params(FP, times_mode(times.clone(), 512));
    let filed = file_proxy(&proxy_job, &key);
    // The asset's file is not on this machine: only the proxy can answer.
    let job = job_with(FP, None, Some(&filed));
    let run = go(&job, &p);
    let r = result(&run);
    assert_eq!(r.source, "proxy", "{:?}", run.end);
    assert_eq!(r.proxy_failed, None);
    assert!(r.complete);
    let got = items(&run);
    assert_eq!(got.len(), times.len());
    let dir = entry(&job, &p.key);
    for (n, (_, v)) in got.iter().enumerate() {
        let at = frame_at(&table, times[n]);
        assert_eq!(v.frame, Some(at.index as u64), "time {}", times[n]);
        assert_eq!((v.width, v.height), (512, 288));
        assert_eq!(
            id_of(&dir.join(&v.file), 0, Size::new(512, 288)),
            want_ids[at.index],
            "time {}",
            times[n]
        );
    }
    // The entry names the original's decoder class and content, as a thumbnail from the
    // original would.
    let m = meta(&job, &p.key);
    m.check().unwrap();
    assert_eq!(m.decoder_class, av1_decoder().1);

    // The same request without the proxy needs the original, which is missing.
    let job = job_for(FP, None);
    let run = go(&job, &p);
    assert_eq!(failed(&run)[0].1, "ORIGINALS_MISSING", "{:?}", run.events);

    // A proxy that cannot be read (its table is gone) falls back to the original, and says so.
    std::fs::remove_file(filed.dir.join("table.bin")).unwrap();
    let job = job_with(FP, Some(&c.path), Some(&filed));
    let run = go(&job, &p);
    let r = result(&run);
    assert_eq!(r.source, "original", "{:?}", run.end);
    assert_eq!(r.proxy_failed.as_deref(), Some("missing"));
    assert_eq!(items(&run).len(), times.len());
    // No absolute path of this host reaches the answer.
    let text = format!("{:?}", run.events);
    assert!(!text.contains(filed.dir.to_str().unwrap()), "{text}");
    assert!(!text.contains(job.dir.path().to_str().unwrap()), "{text}");
}

#[test]
fn a_proxy_of_other_content_is_not_read() {
    if !gpu_or_skip("a_proxy_of_other_content_is_not_read") {
        return;
    }
    let c = clip(&spec(8, Size::new(640, 360)));
    let (proxy_job, key) = made_proxy(&c);
    // The meta.json of the entry names fingerprint `fp`: a request for other content that was
    // handed this proxy reads the original instead.
    let p = params("other", times_mode(vec![r(0, 1)], 256));
    let filed = file_proxy(&proxy_job, &key);
    let job = job_with("other", Some(&c.path), Some(&filed));
    let run = go(&job, &p);
    let r = result(&run);
    assert_eq!(r.source, "original", "{:?}", run.end);
    assert_eq!(r.proxy_failed.as_deref(), Some("invalid"));
}

/// Flips one byte of `path` in place: the same size, another content.
fn flip_byte(path: &Path, at: usize) {
    let mut bytes = std::fs::read(path).unwrap();
    bytes[at] ^= 0x5a;
    std::fs::write(path, bytes).unwrap();
}

/// Review of Task 15 (B1): a proxy's payloads are believed only at the digests its `meta.json`
/// lists. A `table.bin` with another timescale (byte 12: the same length, still decodable, but
/// `frame_at` would pick other frames) and a `proxy.mp4` changed in place at the same size each
/// send the run to the original (`proxyFailed: changed`), whose frames it shows.
#[test]
fn a_changed_proxy_payload_falls_back_to_the_original() {
    if !gpu_or_skip("a_changed_proxy_payload_falls_back_to_the_original") {
        return;
    }
    let c = clip(&ClipSpec {
        vfr: true,
        ..spec(12, Size::new(640, 360))
    });
    let table = table_of(&c.path);
    let want_ids = ids(&c.path);
    let (proxy_job, key) = made_proxy(&c);
    let times = vec![r(1, 10), r(1, 3)];
    let p = params(FP, times_mode(times.clone(), 256));
    let size = |p: &Path| std::fs::metadata(p).unwrap().len();
    let table_bin: fn(&Path) = |d| flip_byte(&d.join("table.bin"), 12);
    let payload: fn(&Path) = |d| {
        let f = d.join("proxy.mp4");
        let mid = std::fs::metadata(&f).unwrap().len() as usize / 2;
        flip_byte(&f, mid);
    };
    for (name, change) in [("table.bin", table_bin), ("proxy.mp4", payload)] {
        let filed = file_proxy(&proxy_job, &key);
        let before = size(&filed.dir.join(name));
        change(&filed.dir);
        assert_eq!(size(&filed.dir.join(name)), before, "{name}");
        let job = job_with(FP, Some(&c.path), Some(&filed));
        let run = go(&job, &p);
        let res = result(&run);
        assert_eq!(res.source, "original", "{name}: {:?}", run.end);
        assert_eq!(res.proxy_failed.as_deref(), Some("changed"), "{name}");
        let dir = entry(&job, &p.key);
        let got = items(&run);
        assert_eq!(got.len(), times.len(), "{name}");
        for (n, (_, v)) in got.iter().enumerate() {
            let at = frame_at(&table, times[n]).index;
            assert_eq!(v.frame, Some(at as u64), "{name}");
            let shown = Size::new(v.width, v.height);
            assert_eq!(id_of(&dir.join(&v.file), 0, shown), want_ids[at], "{name}");
        }
        // Without the original the run refuses: it never reads the changed proxy.
        let job = job_with(FP, None, Some(&filed));
        let run = go(&job, &p);
        assert_eq!(
            failed(&run)[0].1,
            "ORIGINALS_MISSING",
            "{name}: {:?}",
            run.events
        );
        assert!(items(&run).is_empty(), "{name}");
    }
}

/// Review of Task 15: an original with Dolby Vision profile 5 is refused as `media.proxy`
/// refuses it (Decision 9: `CODEC_UNAVAILABLE`), every item, and no picture is written.
#[test]
fn dolby_vision_profile_5_is_codec_unavailable() {
    use fin_media::{DolbyVision, HdrInfo};
    let c = clip(&ClipSpec {
        hdr: Some(HdrInfo {
            mastering: None,
            content_light: None,
            dolby_vision: Some(DolbyVision {
                profile: 5,
                level: 6,
                rpu: true,
                enhancement_layer: false,
                base_layer: true,
                compatibility: 0,
            }),
        }),
        ..spec(2, Size::new(320, 180))
    });
    let p = params(FP, times_mode(vec![r(0, 1), r(1, 30)], 256));
    let job = job_for(FP, Some(&c.path));
    let run = go(&job, &p);
    let f = failed(&run);
    assert_eq!(f.len(), 2, "{:?}", run.events);
    assert!(
        f.iter().all(|(_, code)| code == "CODEC_UNAVAILABLE"),
        "{f:?}"
    );
    assert!(items(&run).is_empty());
    let dir = entry(&job, &p.key);
    let pngs = std::fs::read_dir(&dir)
        .map(|d| {
            d.filter(|e| {
                e.as_ref()
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|x| x == "png")
            })
            .count()
        })
        .unwrap_or(0);
    assert_eq!(pngs, 0);
    assert!(!dir.join(META_FILE).exists());
}

#[test]
fn the_planned_decoder_class_is_the_one_opened() {
    // The key was planned for dav1d (`software`: the report's first AV1 decoder once the probe
    // dropped a platform one, 6B-1 Task 8 review S1): the worker decodes with dav1d for it, not
    // with the platform decoder it would try first (VideoToolbox on an M3 or later).
    if !gpu_or_skip("the_planned_decoder_class_is_the_one_opened") {
        return;
    }
    let c = clip(&spec(8, Size::new(320, 180)));
    let mut p = params(FP, times_mode(vec![r(0, 1)], 256));
    p.decoder_class = VendorClass::Software;
    p.key = thumbs_key(FP, &p.mode, VendorClass::Software).to_string();
    let job = job_for(FP, Some(&c.path));
    let run = go(&job, &p);
    assert!(failed(&run).is_empty(), "{:?}", run.events);
    assert_eq!(items(&run).len(), 1, "{:?}", run.events);
    assert_eq!(meta(&job, &p.key).decoder_class, VendorClass::Software);
}

#[test]
fn typed_refusals() {
    if !gpu_or_skip("typed_refusals") {
        return;
    }
    let c = clip(&spec(8, Size::new(320, 180)));
    // The manifest's content is not the one asked for.
    let p = params("fp-b", times_mode(vec![r(0, 1)], 256));
    let job = job_for("fp-a", Some(&c.path));
    let run = go(&job, &p);
    assert_eq!(failed(&run)[0].1, "ASSET_CHANGED", "{:?}", run.events);
    assert!(!entry(&job, &p.key).join("meta.json").exists());

    // The key was planned for another decoder class.
    let mut p = params(FP, times_mode(vec![r(0, 1)], 256));
    // A GPU vendor's decoder: none decodes AV1 here (dav1d, or VideoToolbox: `os`).
    p.decoder_class = VendorClass::Gpu;
    p.key = thumbs_key(FP, &p.mode, VendorClass::Gpu).to_string();
    let job = job_for(FP, Some(&c.path));
    let run = go(&job, &p);
    assert_eq!(failed(&run)[0].1, "PLAN_MISMATCH", "{:?}", run.events);
    assert!(items(&run).is_empty());

    // A key that is not the params' own.
    let mut p = params(FP, times_mode(vec![r(0, 1)], 256));
    p.key = "0".repeat(64);
    let job = job_for(FP, Some(&c.path));
    let run = go(&job, &p);
    assert_eq!(failed(&run)[0].1, "PLAN_MISMATCH", "{:?}", run.events);

    // Params that do not parse or check are the job's error.
    let job = job_for(FP, Some(&c.path));
    let mut v = serde_json::to_value(params(FP, times_mode(vec![r(0, 1)], 256))).unwrap();
    v["mode"]["thumbs"]["maxSide"] = json!(9999);
    let run = run_params(&job, &v);
    match &run.end {
        End::Error(e) => assert_eq!(e.code, "JOB_PARAMS_INVALID"),
        other => panic!("{other:?}"),
    }

    // A file that is not a video.
    let dir = tempfile::tempdir().unwrap();
    let junk = std::fs::canonicalize(dir.path()).unwrap().join("x.mp4");
    std::fs::write(&junk, b"not a movie at all, not even close").unwrap();
    let p = params(FP, times_mode(vec![r(0, 1)], 256));
    let job = job_for(FP, Some(&junk));
    let run = go(&job, &p);
    assert!(matches!(run.end, End::Result(_)), "{:?}", run.end);
    assert_eq!(failed(&run).len(), 1, "{:?}", run.events);
}

#[test]
fn hdr_source_is_tone_mapped() {
    if !gpu_or_skip("hdr_source_is_tone_mapped") {
        return;
    }
    let c = clip(&ClipSpec {
        colour: PQ,
        ..spec(6, Size::new(320, 180))
    });
    let p = params(FP, times_mode(vec![r(0, 1)], 320));
    let job = job_for(FP, Some(&c.path));
    let run = go(&job, &p);
    assert_eq!(items(&run).len(), 1, "{:?}", run.end);
    assert_eq!(meta(&job, &p.key).tone_mapped, Some(hdr_mapping()));
}

#[test]
fn a_proxy_is_not_decoded_with_an_avoided_decoder() {
    if !gpu_or_skip("a_proxy_is_not_decoded_with_an_avoided_decoder") {
        return;
    }
    // The proxy (AV1) is made by an ordinary worker; the thumbnails' worker has a
    // VideoToolbox-named AV1 decoder first that fails every packet (`FIN_TEST_FAKE_DECODER`),
    // which the report would have dropped (review round 2, 3).
    let c = clip(&spec(12, Size::new(640, 360)));
    let (proxy_job, key) = made_proxy(&c);
    let filed = file_proxy(&proxy_job, &key);
    let p = params(FP, times_mode(vec![r(0, 1)], 256));
    let run = |extra: Option<Value>| {
        let mut env = worker_env();
        env.push(("FIN_TEST_FAKE_DECODER", "videotoolbox:av1".into()));
        let mut w: Proc = spawn_with(&["media"], &env);
        w.hello();
        // The original is not on this machine: only the proxy can answer.
        let job = job_with(FP, None, Some(&filed));
        let mut start = job.start(
            "media.thumbs",
            serde_json::to_value(&p).unwrap(),
            &["in/manifest.json", "out/"],
        );
        start.job.extra = extra;
        w.send(&HostMsg::Start(start));
        w.drive(no_calls)
    };
    // Without the avoid set the fake opens the proxy and the item fails.
    let plain = run(None);
    assert!(!failed(&plain).is_empty(), "{:?}", plain.events);
    let avoid = json!({ "avoid": { "decoders": [{ "backend": "videotoolbox", "codec": "av1" }] } });
    let told = run(Some(avoid));
    assert!(failed(&told).is_empty(), "{:?}", told.events);
    let r = result(&told);
    assert_eq!((r.source.as_str(), r.made), ("proxy", 1), "{:?}", told.end);
}
