//! What the model rows share: the pinned runtime, the model store and the fixture clips.
//!
//! - The runtime: `$FIN_ONNXRUNTIME_DIR`, else where `scripts/fetch-onnxruntime.mjs` puts it.
//! - The models: `$FIN_MODELS_DIR/<sha256>/` per fetched row of the speech plugin's
//!   `models.lock.json` (the layout `scripts/models/convert/convert.py --store` writes); the
//!   `trained` rows ship in the package's `data/` and are not looked up there.
//! - The package folder: `resources/plugins/bundled/speech`, granted as `pkg` (the start model).
//! - The clips: `$FIN_SPEECH_FIXTURES` (else the git-ignored `.cache/speech-fixtures/`), as
//!   `scripts/speech-fixtures.mjs` extracts them.
//!
//! A missing piece skips its rows with a notice; `FIN_REQUIRE_MODELS=1` makes it a failure.
#![allow(dead_code)]
// Test inputs by path (crates/fin-analyze/clippy-allow.json).
#![allow(clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use fin_analyze::onnx_sessions::Models;
use fin_plugin_api::protocol::handles::{Handle, HandleInfo, root_env_name};
use fin_plugin_api::protocol::{ModelPath, PluginContext, PluginError};
use fin_plugin_sdk::onnx::{self, Onnx};
use fin_plugin_sdk::roots::Roots;
use serde_json::{Value, json};

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn require() -> bool {
    std::env::var_os("FIN_REQUIRE_MODELS").is_some_and(|v| v == "1")
}

/// `None` after a notice (or a panic under `FIN_REQUIRE_MODELS=1`).
pub fn skip<T>(what: &str) -> Option<T> {
    assert!(!require(), "FIN_REQUIRE_MODELS=1: {what}");
    eprintln!("skipped: {what}");
    None
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn platform() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", _) => "darwin-arm64",
        ("windows", _) => "win32-x64",
        (_, "aarch64") => "linux-arm64",
        _ => "linux-x64",
    }
}

/// The loaded runtime and every model of the lock, by id.
pub struct Env {
    pub onnx: &'static Onnx,
    pub roots: Roots,
    pub handles: BTreeMap<String, HandleInfo>,
    pub models: BTreeMap<String, ModelPath>,
    /// Each handle's root (`runtime:onnxruntime`, `pkg`, `model:<id>`), as a spawned process gets it.
    pub root_dirs: Vec<(String, PathBuf)>,
    /// The pinned ONNX Runtime version (`PluginContext.runtimes.onnxruntime.version`).
    pub version: String,
    dirs: BTreeMap<String, PathBuf>,
    /// The package folder served as `pkg`.
    pub pkg: PathBuf,
}

impl Env {
    pub fn models(&self) -> Models<'_> {
        Models {
            onnx: self.onnx,
            roots: &self.roots,
            handles: &self.handles,
        }
    }

    pub fn model(&self, id: &str) -> &ModelPath {
        &self.models[id]
    }

    /// A model's file read whole (vocabularies; the SDK opens the graphs).
    pub fn read(&self, id: &str, file: &str) -> Vec<u8> {
        std::fs::read(self.dirs[id].join(file)).unwrap()
    }
}

fn build() -> Option<Env> {
    // As the host sets it at spawn (#157).
    // SAFETY: set once, before this process maps ONNX Runtime or reads the variable elsewhere.
    unsafe { std::env::set_var("ORT_DISABLE_TELEMETRY", "1") };
    let pin = read_json(&repo().join("third_party/onnxruntime.json"));
    let version = pin["version"].as_str().unwrap().to_owned();
    let ort = std::env::var_os("FIN_ONNXRUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| repo().join("resources/native/onnxruntime").join(platform()));
    if !ort.join(onnx::file_name(&version)).is_file() {
        return skip("no ONNX Runtime library (FIN_ONNXRUNTIME_DIR or fetch-onnxruntime)");
    }
    let Some(store) = std::env::var_os("FIN_MODELS_DIR").map(PathBuf::from) else {
        return skip("FIN_MODELS_DIR is not set");
    };
    let lock = read_json(&repo().join("resources/plugins/bundled/speech/models.lock.json"));
    let mut models = BTreeMap::new();
    let mut dirs = BTreeMap::new();
    // The package folder as the host grants it (`pkg`, read only): the start model's file.
    let pkg = repo().join("resources/plugins/bundled/speech");
    let mut env_roots = vec![
        (onnx::RUNTIME_HANDLE.to_owned(), ort.clone()),
        ("pkg".to_owned(), pkg.clone()),
    ];
    for m in lock["models"].as_array().unwrap() {
        // Our own trained boundary models ship in the package's `data/`, never in the store.
        if m["source"] == "trained" {
            continue;
        }
        let id = m["id"].as_str().unwrap().to_owned();
        let sha = m["sha256"].as_str().unwrap().to_owned();
        let files: Vec<String> = m["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["name"].as_str().unwrap().to_owned())
            .collect();
        let dir = store.join(&sha);
        if let Some(f) = files.iter().find(|f| !dir.join(f).is_file()) {
            return skip(&format!("model {id} lacks {f} in FIN_MODELS_DIR"));
        }
        env_roots.push((format!("model:{id}"), dir.clone()));
        dirs.insert(id.clone(), dir);
        models.insert(
            id.clone(),
            ModelPath {
                id,
                sha256: sha,
                files,
            },
        );
    }
    let roots = Roots::from_env(env_roots.iter().map(|(h, p)| {
        let handle: Handle = h.parse().unwrap();
        (root_env_name(&handle), p.clone().into_os_string())
    }));
    let handles: serde_json::Map<String, Value> = env_roots
        .iter()
        .map(|(h, _)| (h.clone(), json!({"kind": "dir", "access": "read"})))
        .collect();
    let ctx: PluginContext = serde_json::from_value(json!({
        "hostApi": "1.2.0",
        "plugin": {"id": "@finisher/speech", "version": "1.0.0"},
        "grants": [],
        "handles": handles,
        "locale": "en",
        "limits": {"timeoutS": 60, "messageBytes": 1048576, "pageBytes": 768000},
        "runtimes": {"onnxruntime": {"version": version}},
    }))
    .unwrap();
    let onnx = Onnx::init_with(&roots, &ctx).unwrap();
    Some(Env {
        onnx,
        roots,
        handles: ctx.handles,
        models,
        root_dirs: env_roots,
        version,
        dirs,
        pkg,
    })
}

/// The shared environment, or `None` (skipped).
pub fn env() -> Option<&'static Env> {
    static ENV: OnceLock<Option<Env>> = OnceLock::new();
    ENV.get_or_init(build).as_ref()
}

/// The test clips of `testdata/speech-fixtures.json` with a text (id, 16 kHz mono samples), or
/// `None` (skipped) when they have not been fetched.
pub fn clips() -> Option<Vec<(String, Vec<f32>)>> {
    let list = read_json(&repo().join("testdata/speech-fixtures.json"));
    let cache = std::env::var_os("FIN_SPEECH_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| repo().join(".cache/speech-fixtures"));
    let mut out = Vec::new();
    for f in list["fixtures"].as_array().unwrap() {
        if f.get("text").is_none() {
            continue;
        }
        let path = cache
            .join("files")
            .join(f["corpus"].as_str().unwrap())
            .join(f["member"].as_str().unwrap());
        if !path.is_file() {
            return skip("speech fixtures not fetched (scripts/speech-fixtures.mjs)");
        }
        out.push((f["id"].as_str().unwrap().to_owned(), decode_flac(&path)));
    }
    Some(out)
}

/// A 16 kHz mono FLAC's samples as `f32`.
fn decode_flac(path: &Path) -> Vec<f32> {
    use symphonia::core::codecs::CodecParameters;
    use symphonia::core::codecs::audio::AudioDecoderOptions;
    use symphonia::core::formats::probe::Hint;
    use symphonia::core::formats::{FormatOptions, TrackType};
    use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
    use symphonia::core::meta::MetadataOptions;

    let file = std::fs::File::open(path).unwrap();
    let mss = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
    let mut format = symphonia::default::get_probe()
        .probe(
            &Hint::new(),
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .unwrap();
    let track = format.default_track(TrackType::Audio).unwrap();
    let id = track.id;
    let Some(CodecParameters::Audio(params)) = track.codec_params.clone() else {
        panic!("no audio parameters");
    };
    assert_eq!(params.sample_rate, Some(16_000));
    let mut dec = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .unwrap();
    let mut out = Vec::new();
    while let Some(p) = format.next_packet().unwrap() {
        if p.track_id != id {
            continue;
        }
        let buf = dec.decode(&p).unwrap();
        assert_eq!(buf.spec().channels().count(), 1);
        let mut v = Vec::new();
        buf.copy_to_vec_interleaved::<f32>(&mut v);
        out.extend(v);
    }
    out
}

/// The reference text of each clip [`clips`] gives, by id.
pub fn texts() -> BTreeMap<String, String> {
    let list = read_json(&repo().join("testdata/speech-fixtures.json"));
    list["fixtures"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|f| Some((f["id"].as_str()?.to_owned(), f["text"].as_str()?.to_owned())))
        .collect()
}

/// The job's host side over an input held in memory and the model store (the analyzer's
/// `model:<id>` reads go to the store's files; `media.pcm` copies are kept in memory).
pub struct StoreIo<'a> {
    pub env: &'a Env,
    pub samples: Vec<f32>,
    pub outputs: BTreeMap<String, Vec<u8>>,
    pub ranges: Vec<(u64, u64)>,
    files: BTreeMap<String, Vec<u8>>,
}

impl<'a> StoreIo<'a> {
    pub fn new(env: &'a Env, samples: Vec<f32>) -> StoreIo<'a> {
        StoreIo {
            env,
            samples,
            outputs: BTreeMap::new(),
            ranges: Vec::new(),
            files: BTreeMap::new(),
        }
    }
}

impl fin_analyze::speech::JobIo for StoreIo<'_> {
    fn pcm(
        &mut self,
        req: &fin_plugin_api::protocol::calls_analysis::MediaPcm,
    ) -> Result<fin_plugin_api::protocol::calls_analysis::MediaPcmReply, PluginError> {
        let r = req.range.unwrap();
        self.ranges.push((r.from_ms, r.to_ms));
        let n = self.samples.len();
        let (a, b) = (
            ((r.from_ms * 16) as usize).min(n),
            ((r.to_ms * 16) as usize).min(n),
        );
        let file = format!("pcm-{}.f32", self.ranges.len());
        let bytes = self.samples[a..b]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        self.files.insert(file.clone(), bytes);
        Ok(fin_plugin_api::protocol::calls_analysis::MediaPcmReply {
            file,
            rate: 16_000,
            channels: 1,
            frames: (b - a) as u64,
            start_sample: a as u64,
        })
    }

    fn read(&mut self, handle: &str, path: &str, _cap: u64) -> Result<Vec<u8>, PluginError> {
        if handle == "in" {
            return Ok(self.files.remove(path).unwrap());
        }
        if handle == "pkg" {
            let file = path.split('/').fold(self.env.pkg.clone(), |p, s| p.join(s));
            return std::fs::read(&file).map_err(|e| {
                PluginError::new("PLUGIN_COMMAND_FAILED", format!("pkg:{path}: {e}"))
                    .with("reason", "io")
            });
        }
        let id = handle.strip_prefix("model:").unwrap();
        Ok(self.env.read(id, path))
    }

    fn output(&mut self, name: &str, bytes: &[u8]) -> Result<(), PluginError> {
        self.outputs.insert(name.into(), bytes.to_vec());
        Ok(())
    }

    fn cancelled(&self) -> bool {
        false
    }

    fn progress(&self) -> fin_analyze::progress::Sink {
        std::sync::Arc::new(|_| {})
    }
}
