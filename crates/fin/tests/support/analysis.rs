//! Seeds a server's analysis cache the way the host's own commit leaves it (plan 8C Task 17,
//! 17-read; Gitea #684 decision 9): the artifact `<hex16>.json` and its `<hex16>.meta.json` under
//! `<server-data>/cache/analysis/transcript/`. Write the pair while the server is stopped, then
//! start (or restart) it: the cache's adoption at open checks the meta (the recipe recomputes the
//! ref, the size and BLAKE3 match the file) and indexes it, serving no project; `analysis.get` by
//! an asset of that fingerprint then finds it. The adoption does not validate the content: the
//! read does (`ANALYSIS_FAILED {stage: read}`), so a seed may also be a bad transcript.
//!
//! A seeded artifact serves no project, so `analysis.get` by asset reaches it only on the
//! server's evidence that the project holds the file (Gitea #684, fingerprint trust): give the
//! asset a real file and its real fingerprint (`fin_probe::fingerprint`), or probe it first.

use std::path::Path;

use fin_core::analysis::{
    BuiltinArtifactKind, FeedRef, Provider, Recipe, RecipeInput, RecipeSpec, RuntimeClass,
    Transcript,
};
use serde_json::json;

/// The recipe a seeded transcript is made by: fixed apart from `fingerprint` and `n` (vary `n`
/// for several artifacts of one fingerprint).
pub fn recipe(fingerprint: &str, n: u32) -> Recipe {
    Recipe {
        spec: RecipeSpec {
            analyzer: "transcribe".into(),
            analyzer_version: "1.0.0+seed".into(),
            models: vec!["a".repeat(64)],
            params: json!({ "language": "en", "n": n }),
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

/// Writes `text` as the transcript of `recipe` with its meta (validated against `duration_ms`
/// at read); the artifact's ref (`ar:transcript:<hex16>`).
pub fn seed_transcript_text(sd: &Path, recipe: &Recipe, text: &[u8], duration_ms: u64) -> String {
    let artifact = recipe.artifact_ref(BuiltinArtifactKind::Transcript);
    let dir = sd.join("cache").join("analysis").join("transcript");
    std::fs::create_dir_all(&dir).expect("cache/analysis/transcript");
    std::fs::write(dir.join(format!("{}.json", artifact.hex16)), text).expect("artifact");
    let created_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let meta = json!({
        "artifact": artifact.to_string(),
        "recipe": recipe,
        "bytes": text.len(),
        "contentBlake3": blake3::hash(text).to_hex().as_str(),
        "durationMs": duration_ms,
        "createdAt": created_at,
    });
    std::fs::write(
        dir.join(format!("{}.meta.json", artifact.hex16)),
        serde_json::to_vec(&meta).expect("meta"),
    )
    .expect("meta file");
    artifact.to_string()
}

/// Seeds `t` as the transcript of the asset whose fingerprint is `fingerprint` (the recipe of
/// [`recipe`]`(fingerprint, 1)`); its ref.
pub fn seed_transcript(sd: &Path, fingerprint: &str, t: &Transcript, duration_ms: u64) -> String {
    let text = serde_json::to_vec(t).expect("transcript");
    seed_transcript_text(sd, &recipe(fingerprint, 1), &text, duration_ms)
}
