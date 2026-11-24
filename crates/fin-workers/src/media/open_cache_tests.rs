use super::*;
use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_codecs::testing::fake::{DecodeBehaviour, FakeDecoderBackend};
use fin_codecs::{DecoderBackend, EncoderBackend};
use fin_core::AssetKind;
use fin_core::CoreError;
use fin_media::VideoCodec;
use fin_media::jobs::{BoundFile, InputName};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, UNIX_EPOCH};

struct Clip {
    _dir: tempfile::TempDir,
    path: PathBuf,
}

fn clip(frames: u32) -> Clip {
    let dir = tempfile::tempdir().unwrap();
    let path = std::fs::canonicalize(dir.path()).unwrap().join("a.mp4");
    let spec = ClipSpec {
        frames,
        keyint: 8,
        ..ClipSpec::default()
    };
    std::fs::write(&path, pattern_clip(&spec).unwrap()).unwrap();
    Clip { _dir: dir, path }
}

fn facts(path: &Path) -> FileInput {
    let m = std::fs::metadata(path).unwrap();
    let ns = m.modified().unwrap().duration_since(UNIX_EPOCH).unwrap();
    FileInput::at(BoundFile {
        path: path.to_str().unwrap().into(),
        size: m.len(),
        mtime_ns: ns.as_nanos().to_string(),
        file_id: None,
    })
}

fn asset() -> ManifestAsset {
    ManifestAsset {
        asset: "a1".into(),
        kind: AssetKind::Media,
        fingerprint: "fp".into(),
        input: InputName::asset("a1").unwrap(),
        proxies: Vec::new(),
    }
}

fn get(cache: &mut OpenCache, o: &FileInput) -> (Got, bool) {
    let (entry, got) = cache.get(&asset(), o, &fin_codecs::ProbeResult::software_only());
    (got, matches!(entry, Entry::Open(_)))
}

/// Decodes frames `0..n` of the entry for `o`.
fn decode(cache: &mut OpenCache, o: &FileInput, n: usize) {
    let (entry, _) = cache.get(&asset(), o, &fin_codecs::ProbeResult::software_only());
    let Entry::Open(open) = entry else {
        panic!("not open")
    };
    for i in 0..n {
        open.reader.frame(i).unwrap();
    }
}

/// Review M4: the file id is part of the key.
#[test]
fn the_file_id_is_part_of_the_key() {
    let c = clip(8);
    let mut cache = OpenCache::default();
    let mut o = facts(&c.path);
    assert_eq!(get(&mut cache, &o), (Got::Opened, true));
    assert_eq!(get(&mut cache, &o).0, Got::Reused);
    // A different id is another file as far as the manifest says (the opener, which checks
    // the id against the file, will refuse it: the entry is its own, not the old one).
    o.facts.file_id = Some("AAAAAAAAAAA=".into());
    assert_eq!(get(&mut cache, &o).0, Got::Opened);
    assert_eq!(cache.entries.len(), 2);
}

/// Review M4: a file swapped for another of the same size and mtime is not read through
/// the old handle.
#[test]
fn a_swapped_source_of_the_same_size_and_mtime_is_opened_afresh() {
    let c = clip(8);
    let mut cache = OpenCache::default();
    let o = facts(&c.path);
    assert_eq!(get(&mut cache, &o), (Got::Opened, true));
    assert_eq!(get(&mut cache, &o).0, Got::Reused);
    // Another file with the same bytes length and mtime renamed over the path.
    let other = c.path.with_file_name("b.mp4");
    std::fs::copy(&c.path, &other).unwrap();
    let mtime = std::fs::metadata(&c.path).unwrap().modified().unwrap();
    std::fs::File::options()
        .write(true)
        .open(&other)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    std::fs::rename(&other, &c.path).unwrap();
    assert_eq!(facts(&c.path), o, "the manifest cannot tell them apart");
    let (got, open) = get(&mut cache, &o);
    assert_eq!(
        (got, open),
        (Got::Opened, true),
        "a new handle, a new reader"
    );
    assert_eq!(cache.entries.len(), 1);
    assert_eq!(get(&mut cache, &o).0, Got::Reused);
}

/// Review M4: a file rewritten in place (its mtime moves) or removed is not reused.
#[test]
fn a_rewritten_or_removed_source_is_not_reused() {
    let c = clip(8);
    let mut cache = OpenCache::default();
    let o = facts(&c.path);
    assert_eq!(get(&mut cache, &o).0, Got::Opened);
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::File::options()
        .write(true)
        .open(&c.path)
        .unwrap()
        .set_modified(later)
        .unwrap();
    let (got, open) = get(&mut cache, &o);
    assert_eq!(
        (got, open),
        (Got::Opened, false),
        "changed: ORIGINALS_MISSING"
    );
    let Some((_, Entry::Failed(issue))) = cache.entries.last() else {
        panic!("a failed entry")
    };
    assert_eq!(issue.code, "ORIGINALS_MISSING");
    assert_eq!(issue.details["reason"], "changed");
}

/// Review M2: the frames all entries keep fit one budget, least recently used first.
#[test]
fn decoded_frames_of_all_sources_fit_one_budget() {
    let (a, b) = (clip(8), clip(8));
    let (oa, ob) = (facts(&a.path), facts(&b.path));
    let mut cache = OpenCache::default();
    decode(&mut cache, &oa, 6);
    let one = cache.cached_bytes();
    assert!(one > 0);
    decode(&mut cache, &ob, 6);
    assert!(cache.cached_bytes() >= 2 * one - 1);
    // A budget of one source's frames: the older source's go first.
    cache.enforce_budget(one + 1);
    assert!(cache.cached_bytes() <= one + 1, "{}", cache.cached_bytes());
    let (_, Entry::Open(oldest)) = &cache.entries[0] else {
        panic!("open")
    };
    assert_eq!(
        oldest.reader.cached_bytes(),
        0,
        "the least recently used went first"
    );
    let (_, Entry::Open(newest)) = &cache.entries[1] else {
        panic!("open")
    };
    assert!(newest.reader.cached_bytes() > 0);
    // A frame that was dropped is decoded again, not lost.
    decode(&mut cache, &oa, 3);
}

/// Review M2: the worker's decoder refuses a picture over its own pixel limit.
#[test]
fn the_worker_refuses_pictures_over_its_pixel_limit() {
    assert_eq!(WORKER_MAX_PIXELS, 8192 * 8192);
    let c = clip(4);
    let file = File::open(&c.path).unwrap();
    // A limit below the clip's 320×180 makes the decoder fail at the first picture.
    let mut reader = FrameReader::open_with_limit(
        file,
        &Limits::default(),
        &ProbeResult::software_only(),
        DecodeThreads::default(),
        100 * 100,
    )
    .unwrap();
    assert_eq!(reader.frame(0).unwrap_err().code, "DECODE_FAILED");
}

/// Caps whose only decoder is a fake hardware one in a session (the decoder that reads a
/// job's cancel, #555).
fn session_caps(b: DecodeBehaviour) -> ProbeResult {
    let hw = FakeDecoderBackend::new("d3d11va", true, &[VideoCodec::Av1])
        .behaving(b)
        .arc();
    ProbeResult::new(
        vec![hw as Arc<dyn DecoderBackend>],
        Vec::<Arc<dyn EncoderBackend>>::new(),
    )
}

/// Frame `i` of the entry for `o`, opened from `caps` when it is not open.
fn frame_of(
    cache: &mut OpenCache,
    o: &FileInput,
    caps: &ProbeResult,
    i: usize,
) -> (Got, Result<(), CoreError>) {
    let (entry, got) = cache.get(&asset(), o, caps);
    let Entry::Open(open) = entry else {
        panic!("not open")
    };
    (got, open.reader.frame(i).map(|_| ()))
}

fn flag() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

/// #555: a reader kept from an earlier job decodes under the job that checks it out: a stale
/// job's flag set later does not end it, the running job's does.
#[test]
fn a_reused_reader_carries_the_running_jobs_cancel() {
    let c = clip(32);
    let o = facts(&c.path);
    let caps = session_caps(DecodeBehaviour::Correct);
    let mut cache = OpenCache::default();
    let first = flag();
    cache.set_cancel(first.clone());
    assert_eq!(frame_of(&mut cache, &o, &caps, 0).0, Got::Opened);
    cache.end_job();
    let second = flag();
    cache.set_cancel(second.clone());
    first.store(true, Ordering::SeqCst);
    let (got, r) = frame_of(&mut cache, &o, &caps, 1);
    assert_eq!(got, Got::Reused);
    r.expect("the earlier job's cancel is not this job's");
    second.store(true, Ordering::SeqCst);
    let e = frame_of(&mut cache, &o, &caps, 30).1.unwrap_err();
    assert_eq!(e.code, "JOB_CANCELLED", "{e:?}");
}

/// #555: a cancel latches a hardware session dead, so a job that ended cancelled leaves no
/// reader behind: the next job of the same warm worker opens the source again and decodes.
#[test]
fn after_a_cancelled_job_the_next_job_decodes() {
    let c = clip(32);
    let o = facts(&c.path);
    let caps = session_caps(DecodeBehaviour::Correct);
    let mut cache = OpenCache::default();
    let first = flag();
    cache.set_cancel(first.clone());
    frame_of(&mut cache, &o, &caps, 0).1.unwrap();
    first.store(true, Ordering::SeqCst);
    let e = frame_of(&mut cache, &o, &caps, 30).1.unwrap_err();
    assert_eq!(e.code, "JOB_CANCELLED", "{e:?}");
    cache.end_job();
    cache.set_cancel(flag());
    let (got, r) = frame_of(&mut cache, &o, &caps, 30);
    assert_eq!(got, Got::Opened, "the cancelled job's reader is gone");
    r.expect("the next job decodes");
}

/// #555 (spec §13.5): a job's cancel ends a wait on a stuck hardware decoder within 2 s, through
/// the job's own token (`CancelToken::cancel_flag`), not the session's `DECODER_HUNG` deadline.
#[test]
fn a_cancel_ends_a_stuck_decoder_within_2s() {
    let c = clip(8);
    let o = facts(&c.path);
    let caps = session_caps(DecodeBehaviour::Hang);
    let token = fin_jobs::worker::CancelToken::new();
    let mut cache = OpenCache::default();
    cache.set_cancel(token.cancel_flag());
    let t = token.clone();
    let setter = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        t.cancel(fin_jobs::CancelReason::Cancel);
        Instant::now()
    });
    let e = frame_of(&mut cache, &o, &caps, 0).1.unwrap_err();
    let took = setter.join().unwrap().elapsed();
    assert_eq!(e.code, "JOB_CANCELLED", "{e:?}");
    assert!(
        took < Duration::from_secs(2),
        "answered {took:?} after the cancel"
    );
    cache.end_job();
    assert!(cache.entries.is_empty(), "the dead session is not kept");
}

/// A proxy entry of asset `a1` (fingerprint `fp`) whose payload is the AV1 pattern clip of
/// `frames` frames, filed as the cache files it: its root (kept alive), directory and row.
fn proxy_entry(frames: u32) -> (tempfile::TempDir, PathBuf, ManifestProxy) {
    use fin_media::backend::VendorClass;
    use fin_media::cache::{CacheKey, EntryFile, EntryMeta};
    use fin_media::jobs::{ProxyCodec, ProxySourceAudio, ProxyTier};
    let input = fin_media::jobs::proxy::key_input(
        "fp",
        ProxyTier::Preview,
        ProxyCodec::Av1,
        VendorClass::Gpu,
        ProxySourceAudio::None,
    );
    let key = CacheKey::compute(&input).to_string();
    let root = tempfile::tempdir().unwrap();
    let dir = std::fs::canonicalize(root.path())
        .unwrap()
        .join(&key[..2])
        .join(&key);
    std::fs::create_dir_all(&dir).unwrap();
    let spec = ClipSpec {
        frames,
        keyint: 8,
        ..ClipSpec::default()
    };
    let mp4 = pattern_clip(&spec).unwrap();
    let software = ProbeResult::software_only();
    let r = FrameReader::open(
        std::io::Cursor::new(mp4.clone()),
        &Limits::default(),
        &software,
    );
    let table = fin_media::table_bin::encode(r.unwrap().table());
    let file = |name: &str, bytes: &[u8]| {
        std::fs::write(dir.join(name), bytes).unwrap();
        EntryFile {
            name: name.into(),
            bytes: bytes.len() as u64,
            blake3: blake3::hash(bytes).to_hex().to_string(),
        }
    };
    let files = vec![file("proxy.mp4", &mp4), file("table.bin", &table)];
    let meta = EntryMeta {
        key: key.clone(),
        fingerprint: input.fingerprint,
        recipe: input.recipe,
        recipe_version: input.recipe_version,
        params: input.params,
        render_version: input.render_version,
        decoder_class: input.decoder_class,
        encoder: None,
        files,
        media: None,
        tone_mapped: None,
        created_at: 0,
    };
    std::fs::write(dir.join("meta.json"), serde_json::to_vec(&meta).unwrap()).unwrap();
    let row = ManifestProxy {
        tier: ProxyTier::Preview,
        key: key.clone(),
        input: InputName::cache(&key).unwrap(),
        codec: ProxyCodec::Av1,
    };
    (root, dir, row)
}

/// Frame `i` of the proxy entry `p` at `dir`, opened from `caps` when it is not open.
fn proxy_frame_of(
    cache: &mut OpenCache,
    p: &ManifestProxy,
    dir: &Path,
    caps: &ProbeResult,
    i: usize,
) -> (Got, Result<(), CoreError>) {
    let got = (cache.get_proxy(&asset(), p, dir, caps)).unwrap_or_else(|r| panic!("{r:?}"));
    let (reader, _) = cache.last_proxy().expect("an open proxy");
    (got, reader.frame(i).map(|_| ()))
}

/// #555, `get_proxy`: a kept proxy reader decodes under the job that checks it out, as a kept
/// original's does.
#[test]
fn a_reused_proxy_reader_carries_the_running_jobs_cancel() {
    let (_root, dir, p) = proxy_entry(32);
    let caps = session_caps(DecodeBehaviour::Correct);
    let mut cache = OpenCache::default();
    let first = flag();
    cache.set_cancel(first.clone());
    assert_eq!(
        proxy_frame_of(&mut cache, &p, &dir, &caps, 0).0,
        Got::Opened
    );
    cache.end_job();
    let second = flag();
    cache.set_cancel(second.clone());
    first.store(true, Ordering::SeqCst);
    let (got, r) = proxy_frame_of(&mut cache, &p, &dir, &caps, 1);
    assert_eq!(got, Got::Reused);
    r.expect("the earlier job's cancel is not this job's");
    second.store(true, Ordering::SeqCst);
    let e = proxy_frame_of(&mut cache, &p, &dir, &caps, 30)
        .1
        .unwrap_err();
    assert_eq!(e.code, "JOB_CANCELLED", "{e:?}");
    cache.end_job();
    assert!(
        cache.entries.is_empty(),
        "the cancelled job's reader is gone"
    );
}

/// #555: a cancelled job that checked out no reader (`media.capabilities` keeps a warm
/// worker's sources on purpose, `media.pcm`, `media.shaderCache`) closes nothing.
#[test]
fn a_cancelled_job_that_decoded_nothing_here_keeps_the_sources() {
    let c = clip(8);
    let o = facts(&c.path);
    let caps = session_caps(DecodeBehaviour::Correct);
    let mut cache = OpenCache::default();
    cache.set_cancel(flag());
    frame_of(&mut cache, &o, &caps, 0).1.unwrap();
    cache.end_job();
    let cancelled = flag();
    cache.set_cancel(cancelled.clone());
    cancelled.store(true, Ordering::SeqCst);
    cache.end_job();
    assert_eq!(
        cache.entries.len(),
        1,
        "a job that armed no reader closes none"
    );
    cache.set_cancel(flag());
    let (got, r) = frame_of(&mut cache, &o, &caps, 1);
    assert_eq!(got, Got::Reused);
    r.expect("the next job decodes");
}
