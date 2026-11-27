//! `copyPcmRange` (plan 8C Task 16, Decision 15): frames of a `pcm16m` entry copied into a
//! job's `in/` sample-exact, read through fin-media's one checked reader (`PcmReader`, which
//! fin-workers' `CachedSource` reads through too: design decision 1; fin-workers is binary-only,
//! so the comparison is against the shared reader). The crate is a napi `cdylib`, so this
//! includes the napi-free module.

// Tests build and inspect temporary trees by path; none is a library reader.
#![allow(clippy::disallowed_methods)]

#[path = "../src/analysis/pcm_copy.rs"]
mod pcm_copy;

use std::fs;
use std::path::{Path, PathBuf};

use fin_media::backend::VendorClass;
use fin_media::cache::{CacheKey, EntryFile, EntryMeta, META_FILE};
use fin_media::jobs::{CHUNK_BYTES, PcmLayout, PcmReader, PcmRecipe, chunk_name, pcm_key_input};
use pcm_copy::{EntryDir, copy_pcm_range};

struct Fx {
    _tmp: tempfile::TempDir,
    entry: PathBuf,
    input: PathBuf,
    key: String,
}

/// A mono `pcm16m` entry of `samples` (chunks of `CHUNK_BYTES`, the last shorter).
fn fx(samples: &[f32]) -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let (entry, input) = (base.join("entry"), base.join("job").join("in"));
    fs::create_dir_all(&entry).unwrap();
    fs::create_dir_all(&input).unwrap();
    let key_input = pcm_key_input(
        "fp",
        PcmRecipe::Pcm16m,
        PcmLayout::Mono,
        VendorClass::Software,
    );
    let mut files = Vec::new();
    for (i, chunk) in samples.chunks(CHUNK_BYTES as usize / 4).enumerate() {
        let bytes: Vec<u8> = chunk.iter().flat_map(|s| s.to_le_bytes()).collect();
        fs::write(entry.join(chunk_name(i)), &bytes).unwrap();
        files.push(EntryFile {
            name: chunk_name(i),
            bytes: bytes.len() as u64,
            blake3: blake3::hash(&bytes).to_hex().to_string(),
        });
    }
    let meta = EntryMeta {
        key: CacheKey::compute(&key_input).to_string(),
        fingerprint: key_input.fingerprint.clone(),
        recipe: key_input.recipe.clone(),
        recipe_version: key_input.recipe_version,
        params: key_input.params.clone(),
        render_version: key_input.render_version,
        decoder_class: key_input.decoder_class,
        encoder: None,
        files,
        media: None,
        tone_mapped: None,
        created_at: 0,
    };
    fs::write(entry.join(META_FILE), serde_json::to_vec(&meta).unwrap()).unwrap();
    Fx {
        _tmp: tmp,
        entry,
        input,
        key: meta.key,
    }
}

fn shared_range(entry: &Path, key: &str, from: u64, frames: u64) -> Vec<u8> {
    let mut r = PcmReader::open(EntryDir(entry.to_path_buf()), key).unwrap();
    let mut out = Vec::new();
    r.read_range(from, frames, |s| {
        out.extend(s.iter().flat_map(|x| x.to_le_bytes()));
        Ok(())
    })
    .unwrap();
    out
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn pcm_copy_exact_range() {
    let per = PcmLayout::Mono.chunk_frames();
    // Three chunks: two full ones and 1,000 frames.
    let samples: Vec<f32> = (0..2 * per + 1000)
        .map(|i| ((i * 7919) % 65_521) as f32 / 65_521.0)
        .collect();
    let f = fx(&samples);
    // A range across the first chunk boundary.
    let (from, frames) = (per - 16_000, 32_000);
    let c = copy_pcm_range(&f.entry, &f.key, &f.input, "pcm-0.f32", from, frames).unwrap();
    assert_eq!(
        (c.frames, c.start_sample, c.bytes),
        (frames, from, frames * 4)
    );
    let got = fs::read(f.input.join("pcm-0.f32")).unwrap();
    assert_eq!(got, shared_range(&f.entry, &f.key, from, frames));
    // Sample-exact against the samples themselves.
    let want: Vec<u8> = samples[from as usize..(from + frames) as usize]
        .iter()
        .flat_map(|s| s.to_le_bytes())
        .collect();
    assert_eq!(got, want);
    // The whole input, every chunk; and a range past the end is clipped to it.
    let all = copy_pcm_range(&f.entry, &f.key, &f.input, "pcm-1.f32", 0, u64::MAX).unwrap();
    assert_eq!(all.frames, samples.len() as u64);
    assert_eq!(
        fs::read(f.input.join("pcm-1.f32")).unwrap(),
        shared_range(&f.entry, &f.key, 0, u64::MAX)
    );
    let tail = copy_pcm_range(&f.entry, &f.key, &f.input, "pcm-2.f32", 2 * per + 900, 500).unwrap();
    assert_eq!((tail.frames, tail.bytes), (100, 400));
    // A range that starts at the end is refused; nothing is written.
    let e = copy_pcm_range(&f.entry, &f.key, &f.input, "pcm-3.f32", 2 * per + 1000, 1).unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.details["reason"].as_str()),
        ("INVALID_REQUEST", Some("pastEnd"))
    );
    // A name already there is refused, never replaced.
    let e = copy_pcm_range(&f.entry, &f.key, &f.input, "pcm-0.f32", 0, 10).unwrap_err();
    assert_eq!(e.details["reason"], "exists");
    assert_eq!(names(&f.input), vec!["pcm-0.f32", "pcm-1.f32", "pcm-2.f32"]);
}

#[test]
fn pcm_copy_refuses_bad_meta() {
    let per = PcmLayout::Mono.chunk_frames();
    let samples: Vec<f32> = (0..per + 10).map(|i| i as f32).collect();
    let f = fx(&samples);
    // Another key than the entry's.
    let other = CacheKey::compute(&pcm_key_input(
        "fp2",
        PcmRecipe::Pcm16m,
        PcmLayout::Mono,
        VendorClass::Software,
    ));
    let e = copy_pcm_range(&f.entry, other.as_str(), &f.input, "a", 0, 10).unwrap_err();
    assert_eq!(e.code, "PLAN_MISMATCH");
    // A meta.json that does not recompute its key (its fingerprint changed).
    let meta_path = f.entry.join(META_FILE);
    let good = fs::read(&meta_path).unwrap();
    let mut meta: serde_json::Value = serde_json::from_slice(&good).unwrap();
    meta["fingerprint"] = "fp-other".into();
    fs::write(&meta_path, serde_json::to_vec(&meta).unwrap()).unwrap();
    assert_eq!(
        copy_pcm_range(&f.entry, &f.key, &f.input, "b", 0, 10)
            .unwrap_err()
            .code,
        "PLAN_MISMATCH"
    );
    // Not a PCM entry (a meta that is not one), and unknown fields.
    meta = serde_json::from_slice(&good).unwrap();
    meta["extra"] = 1.into();
    fs::write(&meta_path, serde_json::to_vec(&meta).unwrap()).unwrap();
    assert_eq!(
        copy_pcm_range(&f.entry, &f.key, &f.input, "c", 0, 10)
            .unwrap_err()
            .code,
        "PLAN_MISMATCH"
    );
    fs::write(&meta_path, &good).unwrap();
    // A chunk that is not its digest: the reader's refusal, and nothing left in `in/`.
    let mut bytes = fs::read(f.entry.join(chunk_name(1))).unwrap();
    bytes[0] ^= 1;
    fs::write(f.entry.join(chunk_name(1)), bytes).unwrap();
    let e = copy_pcm_range(&f.entry, &f.key, &f.input, "d", per - 5, 10).unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.details["file"].as_str()),
        ("PLAN_MISMATCH", Some(chunk_name(1).as_str()))
    );
    #[cfg(unix)]
    {
        // A chunk that is a link is refused by the checked open.
        fs::remove_file(f.entry.join(chunk_name(1))).unwrap();
        std::os::unix::fs::symlink(f.entry.join(chunk_name(0)), f.entry.join(chunk_name(1)))
            .unwrap();
        let e = copy_pcm_range(&f.entry, &f.key, &f.input, "e", per, 5).unwrap_err();
        assert_eq!(e.code, "SHM_REFUSED");
    }
    assert!(names(&f.input).is_empty());
}
