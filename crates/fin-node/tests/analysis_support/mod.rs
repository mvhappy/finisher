//! The analysis cache tests' fixture (`analysis_cache.rs`, `analysis_cache_io.rs`): a server data
//! folder and job folders under a temporary root, a settable clock, a transcript's recipe and bytes,
//! and the commit arguments declaring them.

#![allow(dead_code)]
#![allow(clippy::disallowed_methods)]

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use fin_core::CoreError;
use fin_core::analysis::{
    BuiltinArtifactKind, FeedRef, Provider, Recipe, RecipeInput, RecipeSpec, RuntimeClass,
};
use serde_json::json;

use crate::adopt;
use crate::commit::CommitArgs;
use crate::store::{Cache, Clock};

pub const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
pub const DURATION_MS: u64 = 10_000;

pub struct Fx {
    pub _tmp: tempfile::TempDir,
    pub data: PathBuf,
    pub jobs: PathBuf,
    pub now: Arc<AtomicI64>,
}

impl Fx {
    pub fn new() -> Fx {
        let tmp = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(tmp.path()).unwrap();
        let data = base.join("data");
        let jobs = base.join("jobs");
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&jobs).unwrap();
        Fx {
            _tmp: tmp,
            data,
            jobs,
            now: Arc::new(AtomicI64::new(1_000)),
        }
    }

    pub fn clock(&self) -> Clock {
        let now = self.now.clone();
        Arc::new(move || now.load(Ordering::SeqCst))
    }

    pub fn tick(&self) {
        self.now.fetch_add(1, Ordering::SeqCst);
    }

    pub fn open(&self, cap: Option<u64>) -> (Cache, adopt::Adopted) {
        Cache::open(&self.data, cap, Some(self.clock())).unwrap()
    }

    pub fn root(&self) -> PathBuf {
        fs::canonicalize(Cache::root_of(&self.data)).unwrap()
    }

    /// A job's `out/` (made), canonical.
    pub fn out(&self, job: &str) -> PathBuf {
        let out = self.jobs.join(job).join("out");
        fs::create_dir_all(&out).unwrap();
        out
    }

    /// Writes `bytes` as `out/artifact.json` of `job` and the commit arguments declaring them.
    pub fn job(&self, job: &str, recipe: &Recipe, bytes: &[u8]) -> CommitArgs {
        let out = self.out(job);
        fs::write(out.join("artifact.json"), bytes).unwrap();
        args(out, recipe, bytes)
    }
}

pub fn args(out_dir: PathBuf, recipe: &Recipe, bytes: &[u8]) -> CommitArgs {
    CommitArgs {
        out_dir,
        file: "artifact.json".into(),
        bytes: bytes.len() as u64,
        content_blake3: blake3::hash(bytes).to_hex().to_string(),
        artifact: recipe.artifact_ref(BuiltinArtifactKind::Transcript),
        recipe: recipe.clone(),
        duration_ms: DURATION_MS,
        projects: Vec::new(),
        schema: None,
    }
}

/// A recipe for the source `fingerprint`, varied by `n` (the params) so each makes its own id.
pub fn recipe(fingerprint: &str, n: u64) -> Recipe {
    Recipe {
        spec: RecipeSpec {
            analyzer: "transcribe".into(),
            analyzer_version: "1.0.0+s1".into(),
            models: vec![SHA_A.into()],
            params: json!({"language": "en", "n": n}),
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
                decoder_class: "ffmpeg-7".into(),
            },
        },
        runtime: RuntimeClass {
            ort: "1.22.0".into(),
            provider: Provider::Cpu,
        },
    }
}

/// A valid transcript of `words` words, 100 ms each with 100 ms gaps.
pub fn transcript_bytes(words: usize) -> Vec<u8> {
    let ws: Vec<_> = (0..words)
        .map(|i| {
            let start = i as u64 * 200;
            json!({"text": format!("w{i}"), "startMs": start, "endMs": start + 100,
                   "conf": 0.9, "timing": "aligned", "filler": false})
        })
        .collect();
    let end = if words == 0 {
        0
    } else {
        (words as u64 - 1) * 200 + 100
    };
    let segments = if words == 0 {
        json!([])
    } else {
        json!([{"startMs": 0, "endMs": end, "words": [0, words]}])
    };
    serde_json::to_vec(&json!({
        "language": "en",
        "models": {"asr": "parakeet", "aligner": "wav2vec2", "corrector": "boundary-start"},
        "words": ws,
        "segments": segments,
        "silences": [],
    }))
    .unwrap()
}

pub fn reason(e: &CoreError) -> String {
    assert_eq!(e.code, "PLUGIN_OUTPUT_INVALID", "{e:?}");
    e.details["reason"].as_str().unwrap_or_default().to_string()
}

/// The cache holds no artifact, no meta and no staging file, and the index no row.
pub fn assert_empty(fx: &Fx, cache: &Cache) {
    assert_eq!(cache.status().unwrap().entries, 0);
    let kind = fx.root().join("transcript");
    let left: Vec<_> = fs::read_dir(&kind)
        .map(|d| d.flatten().map(|e| e.file_name()).collect())
        .unwrap_or_default();
    assert!(left.is_empty(), "left in the cache: {left:?}");
    let staging: Vec<_> = fs::read_dir(fx.root())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(".tmp"))
        .collect();
    assert!(staging.is_empty(), "staging left: {staging:?}");
}
