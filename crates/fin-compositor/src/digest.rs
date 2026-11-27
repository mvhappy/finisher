//! The identity of the compositor's pipeline set (sp6 §26.7 answer 8): 16 hex digits of a BLAKE3
//! digest of every WGSL source it compiles and of the Rust that builds its pipelines (their
//! layouts, formats and blend states). `finisherd` keys the shared GPU shader cache on it, so a
//! shader or pipeline change re-warms the cache without a `RENDER_VERSION` bump. Coarse by design:
//! an edit to one of these files that changes nothing a driver compiles re-warms too.

use std::sync::OnceLock;

/// Every file in `src/shaders/`, by name (a test keeps the list whole), then the pipeline code.
const SOURCES: [(&str, &str); 26] = [
    ("shaders/adjust.wgsl", include_str!("shaders/adjust.wgsl")),
    ("shaders/blend.wgsl", include_str!("shaders/blend.wgsl")),
    (
        "shaders/blend_frames.wgsl",
        include_str!("shaders/blend_frames.wgsl"),
    ),
    ("shaders/blur.wgsl", include_str!("shaders/blur.wgsl")),
    ("shaders/choke.wgsl", include_str!("shaders/choke.wgsl")),
    (
        "shaders/colour_adjust.wgsl",
        include_str!("shaders/colour_adjust.wgsl"),
    ),
    ("shaders/common.wgsl", include_str!("shaders/common.wgsl")),
    ("shaders/ingest.wgsl", include_str!("shaders/ingest.wgsl")),
    (
        "shaders/ingest_i420.wgsl",
        include_str!("shaders/ingest_i420.wgsl"),
    ),
    (
        "shaders/ingest_nv12.wgsl",
        include_str!("shaders/ingest_nv12.wgsl"),
    ),
    (
        "shaders/ingest_p010.wgsl",
        include_str!("shaders/ingest_p010.wgsl"),
    ),
    ("shaders/layer.wgsl", include_str!("shaders/layer.wgsl")),
    ("shaders/lut.wgsl", include_str!("shaders/lut.wgsl")),
    ("shaders/mask.wgsl", include_str!("shaders/mask.wgsl")),
    ("shaders/matte.wgsl", include_str!("shaders/matte.wgsl")),
    ("shaders/mip.wgsl", include_str!("shaders/mip.wgsl")),
    (
        "shaders/rgba_ingest.wgsl",
        include_str!("shaders/rgba_ingest.wgsl"),
    ),
    ("shaders/scale.wgsl", include_str!("shaders/scale.wgsl")),
    (
        "shaders/stage_testing.wgsl",
        include_str!("shaders/stage_testing.wgsl"),
    ),
    (
        "shaders/stage_testing_inputs.wgsl",
        include_str!("shaders/stage_testing_inputs.wgsl"),
    ),
    (
        "shaders/stage_testing_pick.wgsl",
        include_str!("shaders/stage_testing_pick.wgsl"),
    ),
    ("shaders/tonemap.wgsl", include_str!("shaders/tonemap.wgsl")),
    ("pipelines.rs", include_str!("pipelines.rs")),
    ("blend.rs", include_str!("blend.rs")),
    ("gpu_pass.rs", include_str!("gpu_pass.rs")),
    ("ingest.rs", include_str!("ingest.rs")),
];

/// The pipeline set's identity: equal for one build of the shaders and pipelines, different
/// after a change to any of them.
pub fn shader_digest() -> &'static str {
    static DIGEST: OnceLock<String> = OnceLock::new();
    DIGEST.get_or_init(|| {
        let mut h = blake3::Hasher::new();
        for (name, body) in SOURCES {
            for part in [name, body] {
                h.update(&(part.len() as u64).to_le_bytes());
                h.update(part.as_bytes());
            }
        }
        h.finalize().to_hex()[..16].to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shader_is_in_the_digest() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/shaders");
        let mut on_disk: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| format!("shaders/{}", e.unwrap().file_name().to_string_lossy()))
            .collect();
        on_disk.sort();
        let listed: Vec<String> = SOURCES
            .iter()
            .filter(|(n, _)| n.starts_with("shaders/"))
            .map(|(n, _)| (*n).to_string())
            .collect();
        assert_eq!(listed, on_disk, "add a new shader to SOURCES");
    }

    #[test]
    fn the_digest_is_16_hex_digits_and_stable() {
        let d = shader_digest();
        assert_eq!(d.len(), 16);
        assert!(d.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(d, shader_digest());
    }
}
