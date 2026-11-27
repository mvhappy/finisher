//! Cache keys and artifact ids name content, not where a file is or when it was touched (arch
//! D40, plan arch-schema9 Task 13, #302): every key function of `fin_media::jobs` and
//! `Recipe::artifact_ref` take the asset record's `fingerprint` string and nothing else; the
//! record's fingerprint (`fp2`) does not move with the file's location or mtime; a file whose
//! mtime moved and whose bytes did not is still granted to a worker under the same key; and a
//! record whose fingerprint became the full hash (`blake3:`, after a sampled collision) gets
//! new keys and is granted by its full hash. Server-local change detection (size, mtime, file
//! id in the grant) is the opener's, not the key's.

#![allow(dead_code)]
// Tests build and inspect temporary trees by path; none is a library reader.
#![allow(clippy::disallowed_methods)]

#[path = "../src/media/cache/adopt.rs"]
mod adopt;
#[path = "../src/media/cache/commit.rs"]
mod commit;
#[path = "../src/media/cache/evict.rs"]
mod evict;
#[path = "../src/media/cache/index.rs"]
mod index;
#[path = "../src/media/inputs.rs"]
mod inputs;
#[path = "../src/media/locate.rs"]
mod locate;
#[allow(dead_code)]
#[path = "../src/media/materialise.rs"]
mod materialise;
#[path = "../src/media/cache/read.rs"]
mod read;
#[path = "../src/media/roots.rs"]
mod roots;
#[path = "../src/media/cache/state.rs"]
mod state;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use fin_core::analysis::{
    BuiltinArtifactKind, FeedRef, Provider, Recipe, RecipeInput, RecipeSpec, RuntimeClass,
};
use fin_core::{AssetLocation, Rational};
use fin_library::{Expect, RawRel};
use fin_media::backend::VendorClass;
use fin_media::cache::{CacheKey, EntryFile, EntryMeta, KeyInput};
use fin_media::frames::gpu::FeedGpu;
use fin_media::info::Size;
use fin_media::jobs::{
    BoundFile, FeedFormat, FramesParams, FramesSample, FramesSource, PcmParams, PcmRecipe,
    ProxyCodec, ProxyLibraryFile, ProxyParams, ProxySourceAudio, ProxyTier, ThumbsMode,
    ThumbsParams, frames_key, pcm_key, pcm_plan_key, plan_key, plan_thumbs_key, preview_key_input,
    proxy_key, thumbs_key, wave_key, wave_key_input,
};
use fin_media::{AudioCodec, VideoCodec};
use roots::Roots;
use serde_json::{Value, json};

const FOLDER: &str = "01jd0000000000000000000002";
const LIB: &str = "01jd0000000000000000000001";
/// Two mtimes (seconds since the epoch) far apart.
const T1: u64 = 1_000_000_007;
const T2: u64 = 1_700_000_009;
/// Larger than the three 64 KiB samples, so the head, middle and tail are read apart.
const SIZE: usize = 1 << 20;
/// An offset none of the samples covers: after the head, before the middle.
const UNSAMPLED: usize = 100 * 1024;

/// What an asset record says of its file (the two fields keys may depend on, and the one they
/// must not).
#[derive(Debug, Clone)]
struct Record {
    location: AssetLocation,
    fingerprint: String,
}

/// `SIZE` reproducible bytes (an LCG).
fn bytes() -> Vec<u8> {
    let mut x: u32 = 0x9e37_79b9;
    (0..SIZE)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 24) as u8
        })
        .collect()
}

fn set_mtime(path: &Path, secs: u64) {
    let f = fs::OpenOptions::new().write(true).open(path).unwrap();
    f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
        .unwrap();
}

fn write(path: &Path, data: &[u8], secs: u64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
    set_mtime(path, secs);
}

/// The record `asset.add` makes of the file at `path` (its fingerprint is the probe's).
fn record(location: AssetLocation, path: &Path) -> Record {
    Record {
        location,
        fingerprint: fin_probe::fingerprint(path).unwrap(),
    }
}

fn content_hash(path: &Path) -> String {
    let f = fs::File::open(path).unwrap();
    let size = f.metadata().unwrap().len();
    fin_probe::content_hash_reader(f, size).unwrap()
}

/// `<tmp>/project`, `<tmp>/lib` and `<tmp>/shoot`, mapped as the project folder, library `LIB`
/// and linked folder `FOLDER`.
fn tree() -> (tempfile::TempDir, PathBuf, Roots) {
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    for dir in ["project", "lib", "shoot"] {
        fs::create_dir_all(base.join(dir)).unwrap();
    }
    let roots = Roots {
        project: base.join("project"),
        libraries: BTreeMap::from([(LIB.to_owned(), base.join("lib"))]),
        folders: BTreeMap::from([(FOLDER.to_owned(), base.join("shoot"))]),
    };
    (tmp, base, roots)
}

fn gpu() -> FeedGpu {
    FeedGpu {
        backend: "vulkan".into(),
        name: "Test Adapter".into(),
        vendor: 0x10de,
        device: 0x2204,
        software: false,
        driver_id: "0123456789abcdef".into(),
    }
}

fn recipe(fingerprint: &str) -> Recipe {
    Recipe {
        spec: RecipeSpec {
            analyzer: "transcribe".into(),
            analyzer_version: "1.0.0+s1".into(),
            models: vec!["a".repeat(64)],
            params: json!({ "language": "en" }),
        },
        input: RecipeInput {
            fingerprint: fingerprint.into(),
            stream: 0,
            language: None,
            feed: FeedRef {
                recipe: "pcm16m".into(),
                recipe_version: 1,
                render_version: 1,
                audio_version: 1,
                decoder_class: "software".into(),
            },
        },
        runtime: RuntimeClass {
            ort: "1.22.0".into(),
            provider: Provider::Cpu,
        },
    }
}

/// A library file the `proxy540` and `pcm16m` stages name (where the file is, server-local).
fn library_file(path: &Path) -> ProxyLibraryFile {
    let meta = fs::metadata(path).unwrap();
    let name = path.file_name().unwrap().to_str().unwrap();
    ProxyLibraryFile {
        library: LIB.into(),
        input: fin_media::jobs::InputName::library(LIB).unwrap(),
        root: None,
        rel: serde_json::to_value(RawRel::new(vec![name.as_bytes().to_vec()]).unwrap()).unwrap(),
        expect: Some(
            json!({ "size": meta.len(), "mtimeNs": fin_probe::FileMeta::of(&meta).mtime_ns.to_string() }),
        ),
        hydrate: false,
    }
}

/// Every key and artifact id the record's asset has, each with the text it was computed from:
/// `(name, key or id, key input or canonical recipe)`. Params structs carry where the file is
/// (an asset id, a library file's root, chain and stat): their key inputs must not read it.
fn identities(r: &Record, file: &Path) -> Vec<(String, String, String)> {
    let fp = r.fingerprint.as_str();
    let mut out: Vec<(String, String, String)> = Vec::new();
    let key = |name: String, input: KeyInput| {
        let text = serde_json::to_string(&input).unwrap();
        (name, CacheKey::compute(&input).to_string(), text)
    };
    let audio = ProxySourceAudio::Decoded(VendorClass::Software);
    for tier in [ProxyTier::Scrub, ProxyTier::Preview] {
        for codec in [ProxyCodec::Av1, ProxyCodec::H264] {
            let k = proxy_key(fp, tier, codec, VendorClass::Software, audio);
            let (planned, _) =
                plan_key(fp, tier, codec, VideoCodec::Av1, &["dav1d"], audio).unwrap();
            assert_eq!(planned, k);
            for (source, file) in [
                (Some("as1".to_owned()), None),
                (None, Some(library_file(file))),
            ] {
                let p = ProxyParams {
                    fingerprint: fp.into(),
                    tier,
                    codec,
                    decoder_class: VendorClass::Software,
                    audio,
                    key: k.to_string(),
                    asset: source,
                    file,
                    project_id: Some("p1".into()),
                    branch: None,
                    display: None,
                    intra_ok: false,
                };
                let input = p.key_input(VendorClass::Software, audio);
                assert_eq!(CacheKey::compute(&input), k);
                out.push(key(format!("proxy {tier:?} {codec:?}"), input));
            }
        }
    }
    let modes = [
        ThumbsMode::Thumbs {
            times: vec![Rational::new(1, 2).unwrap()],
            max_side: 320,
        },
        ThumbsMode::Strip {
            tile_height: 90,
            sprites: 2,
        },
    ];
    for mode in modes {
        let k = thumbs_key(fp, &mode, VendorClass::Software);
        let (planned, _) = plan_thumbs_key(fp, &mode, VideoCodec::Av1, &["dav1d"]).unwrap();
        assert_eq!(planned, k);
        let p = ThumbsParams {
            fingerprint: fp.into(),
            asset: "as1".into(),
            mode: mode.clone(),
            decoder_class: VendorClass::Software,
            key: k.to_string(),
            only: None,
            project_id: Some("p1".into()),
            branch: None,
            display: None,
        };
        out.push(key(
            format!("thumbs {mode:?}"),
            p.key_input(VendorClass::Software),
        ));
    }
    for recipe in [PcmRecipe::Pcm48, PcmRecipe::Pcm16m] {
        let plan = pcm_plan_key(fp, recipe, Some(AudioCodec::Aac), 2).unwrap();
        assert_eq!(
            plan.key,
            pcm_key(fp, recipe, plan.layout, plan.decoder_class)
        );
        for (source, file) in [
            (Some("as1".to_owned()), None),
            (None, Some(library_file(file))),
        ] {
            let p = PcmParams {
                fingerprint: fp.into(),
                recipe,
                layout: plan.layout,
                decoder_class: plan.decoder_class,
                key: plan.key.to_string(),
                asset: source,
                file,
                project_id: None,
                branch: None,
            };
            let input = p.key_input(plan.layout, plan.decoder_class);
            assert_eq!(CacheKey::compute(&input), plan.key);
            out.push(key(format!("pcm {recipe:?}"), input));
        }
    }
    let wave = wave_key_input(fp, VendorClass::Software);
    assert_eq!(
        CacheKey::compute(&wave),
        wave_key(fp, VendorClass::Software)
    );
    out.push(key("wave".into(), wave));
    let sample = FramesSample::Stride { every_frames: 2 };
    let k = frames_key(
        fp,
        256,
        FeedFormat::Rgb8,
        &sample,
        None,
        &gpu(),
        VendorClass::Software,
    );
    let p = FramesParams {
        source: FramesSource {
            fingerprint: fp.into(),
            asset: "as1".into(),
        },
        sample,
        max_side: 256,
        format: FeedFormat::Rgb8,
        range: None,
        gpu: gpu(),
        decoder_class: VendorClass::Software,
        display: Size::new(1920, 1080),
        frames: 10,
        chunks: 1,
        key: k.to_string(),
        only: None,
        project_id: None,
        branch: None,
    };
    let input = p.key_input(VendorClass::Software, &gpu());
    assert_eq!(CacheKey::compute(&input), k);
    out.push(key("frames".into(), input));
    let assets = BTreeMap::from([("as1".to_owned(), fp.to_owned())]);
    out.push(key(
        "preview".into(),
        preview_key_input(&"b".repeat(64), &assets, None, Size::new(640, 360)),
    ));
    let recipe = recipe(fp);
    recipe.check().unwrap();
    let id = recipe.artifact_ref(BuiltinArtifactKind::Transcript);
    out.push(("artifact".into(), id.to_string(), recipe.canonical_json()));
    out
}

/// What the worker's opener does with a grant (`fin-workers` `open_cache::open_original`): the
/// file by name below its directory, no link followed, refused when its size, mtime or id
/// differ from the grant's.
fn worker_open(o: &BoundFile) -> Result<fs::File, fin_library::OpenError> {
    let path = Path::new(&o.path);
    let name = path.file_name().unwrap().to_str().unwrap();
    let rel = RawRel::new(vec![name.as_bytes().to_vec()]).unwrap();
    let mut wire = json!({ "size": o.size, "mtimeNs": o.mtime_ns });
    if let Some(id) = &o.file_id {
        wire["fileId"] = json!(id);
    }
    let expect: Expect = serde_json::from_value(wire).unwrap();
    fin_library::open_for_read(path.parent().unwrap(), &rel, &expect, false)
}

fn granted(roots: &Roots, r: &Record) -> BoundFile {
    let (original, why) = manifest_original(roots, &r.location, &r.fingerprint);
    assert_eq!(why, None, "{r:?}");
    original.unwrap()
}

/// [`materialise::original_here`] as `(file, refusal)`.
fn manifest_original(
    roots: &Roots,
    loc: &fin_core::AssetLocation,
    fp: &str,
) -> (Option<BoundFile>, Option<String>) {
    match materialise::original_here(roots, loc, fp) {
        Ok(f) => (Some(f), None),
        Err(why) => (None, why.map(str::to_owned)),
    }
}

fn keys_only(ids: &[(String, String, String)]) -> Vec<(String, String)> {
    ids.iter().map(|(n, k, _)| (n.clone(), k.clone())).collect()
}

#[test]
fn keys_and_artifact_ids_ignore_location_and_mtime() {
    let (_tmp, base, roots) = tree();
    let data = bytes();
    let in_project = base.join("project").join("sub").join("a.mov");
    let in_folder = base.join("shoot").join("day 2").join("b.mov");
    write(&in_project, &data, T1);
    write(&in_folder, &data, T2);
    let a = record(AssetLocation::project("sub/a.mov"), &in_project);
    let b = record(AssetLocation::folder(FOLDER, "day 2/b.mov"), &in_folder);
    // Both are the asset's file where it is: each record is granted under its own root.
    granted(&roots, &a);
    granted(&roots, &b);

    let (ia, ib) = (identities(&a, &in_project), identities(&b, &in_folder));
    assert_eq!(keys_only(&ia), keys_only(&ib));
    // Nothing a key or an id is computed from names where the file is or when it was touched.
    let mtimes = [T1, T2].map(|t| t.to_string());
    for (name, _, text) in ia.iter().chain(&ib) {
        for banned in [
            in_project.to_str().unwrap(),
            in_folder.to_str().unwrap(),
            base.to_str().unwrap(),
            "a.mov",
            "b.mov",
            FOLDER,
            LIB,
            "mtime",
            "path",
            "root",
            "location",
            &mtimes[0],
            &mtimes[1],
        ] {
            assert!(!text.contains(banned), "{name} mentions {banned:?}: {text}");
        }
    }
    // The schema-8 value of the same file is another identity: an `fp2` asset never hits an
    // `fp1` entry (Task 14: nothing is re-keyed, nothing collides).
    let mut f = fs::File::open(&in_project).unwrap();
    let meta = fin_probe::FileMeta::of(&f.metadata().unwrap());
    let legacy = Record {
        location: AssetLocation::legacy(in_project.to_str().unwrap()),
        fingerprint: fin_probe::fp1_reader(&mut f, meta).unwrap(),
    };
    let il = identities(&legacy, &in_project);
    for ((name, k2, _), (_, k1, _)) in ia.iter().zip(&il) {
        assert_ne!(k2, k1, "{name}");
    }
}

/// Fx for a media cache under `<base>/data` committed from `<base>/jobs/<id>/out/<key>/`.
fn cache_at(base: &Path) -> state::Cache {
    let data = base.join("data");
    fs::create_dir_all(&data).unwrap();
    state::Cache::open(&data, None, None).unwrap().0
}

/// Commits a proxy entry for `input` through a job's `out/`.
fn commit_entry(base: &Path, c: &mut state::Cache, input: &KeyInput) -> String {
    let key = CacheKey::compute(input).to_string();
    let files: &[(&str, &[u8])] = &[("proxy.mp4", b"mp4 bytes")];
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
            .map(|(name, b)| EntryFile {
                name: (*name).into(),
                bytes: b.len() as u64,
                blake3: blake3::hash(b).to_hex().to_string(),
            })
            .collect(),
        media: None,
        tone_mapped: None,
        created_at: 7,
    };
    let out = base.join("jobs").join("j1").join("out");
    let dir = out.join(&key);
    fs::create_dir_all(&dir).unwrap();
    for (name, b) in files {
        fs::write(dir.join(name), b).unwrap();
    }
    fs::write(dir.join("meta.json"), serde_json::to_vec(&meta).unwrap()).unwrap();
    c.commit(&out, &key, &[]).unwrap();
    key
}

fn proxy_input(fingerprint: &str) -> KeyInput {
    fin_media::jobs::proxy::key_input(
        fingerprint,
        ProxyTier::Preview,
        ProxyCodec::Av1,
        VendorClass::Software,
        ProxySourceAudio::None,
    )
}

#[test]
fn a_touched_file_keeps_its_key_and_a_changed_sample_is_refused() {
    let (_tmp, base, roots) = tree();
    let data = bytes();
    let file = base.join("shoot").join("a.mov");
    write(&file, &data, T1);
    let r = record(AssetLocation::folder(FOLDER, "a.mov"), &file);
    let before = granted(&roots, &r);
    let mut cache = cache_at(&base);
    let key = commit_entry(&base, &mut cache, &proxy_input(&r.fingerprint));

    // The mtime moves, the bytes do not (a copy, a backup restore, `touch`).
    set_mtime(&file, T2);
    // The grant written before the touch is stale: the worker's opener refuses it (server-local
    // change detection), and the next manifest grants the file again with its new stat.
    assert!(worker_open(&before).is_err());
    let after = granted(&roots, &r);
    assert_ne!(after.mtime_ns, before.mtime_ns);
    assert_eq!(after.path, before.path);
    worker_open(&after).expect("the worker opens the touched file");
    // The record did not change, so neither did the key: the proxy made before is a hit.
    assert_eq!(fin_probe::fingerprint(&file).unwrap(), r.fingerprint);
    let again = CacheKey::compute(&proxy_input(&r.fingerprint)).to_string();
    assert_eq!(again, key);
    assert!(cache.lookup(&again).unwrap().is_some());

    // A byte changes inside a sample (same size, the mtime put back): not the record's content.
    let mut edited = data.clone();
    edited[10] ^= 0xff;
    write(&file, &edited, T2);
    assert_eq!(
        manifest_original(&roots, &r.location, &r.fingerprint),
        (None, Some("changed".into()))
    );
}

#[test]
fn a_blake3_fingerprint_gives_new_keys_and_is_granted_by_its_full_hash() {
    let (_tmp, base, roots) = tree();
    let data = bytes();
    let file = base.join("lib").join("a.mov");
    write(&file, &data, T1);
    let old_hash = content_hash(&file);
    let before = record(AssetLocation::library(LIB, "a.mov"), &file);
    let ids_before = identities(&before, &file);

    // An edit where the samples do not look: `fp2` cannot tell (the sampled collision Task 11
    // point 2 detects by hashing again), the full hash can.
    let mut edited = data.clone();
    edited[UNSAMPLED] ^= 0xff;
    write(&file, &edited, T1);
    assert_eq!(fin_probe::fingerprint(&file).unwrap(), before.fingerprint);
    let new_hash = content_hash(&file);
    assert_ne!(new_hash, old_hash);

    // The refresh's `asset.update` makes the full hash the fingerprint: every key and id moves.
    let after = Record {
        location: before.location.clone(),
        fingerprint: new_hash.clone(),
    };
    let ids_after = identities(&after, &file);
    assert_eq!(ids_after.len(), ids_before.len());
    for ((name, k0, _), (_, k1, text)) in ids_before.iter().zip(&ids_after) {
        assert_ne!(k0, k1, "{name}");
        assert!(text.contains(&new_hash), "{name}: {text}");
    }
    // A worker is granted the file by its full hash; the old content's hash is not this file.
    let original = granted(&roots, &after);
    worker_open(&original).expect("the worker opens it");
    let old = Record {
        location: before.location.clone(),
        fingerprint: old_hash,
    };
    assert_eq!(
        manifest_original(&roots, &old.location, &old.fingerprint),
        (None, Some("changed".into()))
    );
    // The job params take it as they take `fp2`.
    let input = proxy_input(&new_hash);
    let p: Value = json!({
        "fingerprint": new_hash,
        "tier": "1080",
        "codec": "av1",
        "decoderClass": "software",
        "audio": serde_json::to_value(ProxySourceAudio::None).unwrap(),
        "key": CacheKey::compute(&input).to_string(),
        "asset": "as1",
    });
    let p: ProxyParams = serde_json::from_value(p).unwrap();
    p.check().unwrap();
}
