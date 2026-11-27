//! dotLottie archives (`.lottie`, a zip; <https://dotlottie.io/spec/2.0/>): the first
//! animation's JSON, read as the probe, the look's worker and the browser's Lottie worker all
//! read it (one reader, 6F Task 17): `manifest.json`, then `animations/<id>.json` (dotLottie 1)
//! or `a/<id>.json` (dotLottie 2), each member bounded by its own limit and by [`RATIO_LIMIT`]
//! times its compressed size, so memory follows the archive's bytes. Pure: only the `Read +
//! Seek` it is given (no path), so it builds for `wasm32-unknown-unknown`. Refusals are a
//! reason string; each caller wraps it in its own error (`UNSUPPORTED_CONTAINER {reason}`).

use std::io::{Read, Seek};

use serde_json::Value;

/// A mebibyte.
pub const MIB: u64 = 1024 * 1024;
/// `manifest.json`, decompressed, at most.
pub const MANIFEST_LIMIT: u64 = MIB;
/// `animations/<id>.json`, decompressed, at most.
pub const ANIMATION_LIMIT: u64 = 32 * MIB;
/// A member past [`MANIFEST_LIMIT`] expands at most this many times its compressed size: JSON
/// deflates ~5–20×, a bomb ~1000×.
pub const RATIO_LIMIT: u64 = 100;
/// A member's bytes, refused past `limit` or [`RATIO_LIMIT`] times its compressed size
/// (`file_size` bounds a declared compressed size).
fn member<R: Read + Seek>(
    archive: &mut zip::ZipArchive<&mut R>,
    file_size: u64,
    name: &str,
    limit: u64,
) -> Result<Vec<u8>, String> {
    let entry = archive
        .by_name(name)
        .map_err(|e| format!("dotLottie member {name}: {e}"))?;
    let by_ratio = entry
        .compressed_size()
        .min(file_size)
        .saturating_mul(RATIO_LIMIT)
        .max(MANIFEST_LIMIT);
    let cap = limit.min(by_ratio);
    let mut bytes = Vec::new();
    entry
        .take(cap + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("dotLottie member {name}: {e}"))?;
    if bytes.len() as u64 > cap {
        return Err(if cap == limit {
            format!("dotLottie member {name} is larger than {} MiB", limit / MIB)
        } else {
            format!("dotLottie member {name} expands more than {RATIO_LIMIT} times")
        });
    }
    Ok(bytes)
}

/// The archive directory of animations by manifest `version`: dotLottie 1 (`"1"`, `"1.0"`, or
/// no version, as early writers left it out) keeps them in `animations/`, dotLottie 2
/// (<https://dotlottie.io/spec/2.0/>, `"2"`) in `a/`. Its themes, state machines and other
/// members are not read. Any other version is refused rather than guessed at.
fn animation_dir(manifest: &Value) -> Result<&'static str, String> {
    match manifest.get("version") {
        None => Ok("animations"),
        Some(Value::String(v)) => match v.as_str() {
            "1" | "1.0" => Ok("animations"),
            "2" | "2.0" => Ok("a"),
            other => Err(format!(
                "unsupported dotLottie version {other:?} (versions 1 and 2 are read)"
            )),
        },
        Some(other) => Err(format!(
            "unsupported dotLottie version {other} (versions 1 and 2 are read)"
        )),
    }
}

/// The first animation's id: a plain file name (no separators, not `.`/`..`).
fn first_animation(manifest: &Value) -> Result<String, String> {
    let id = manifest
        .get("animations")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|a| a.get("id"))
        .and_then(Value::as_str)
        .ok_or("manifest.json lists no animation id")?;
    let plain = !id.is_empty() && id != "." && id != ".." && !id.contains(['/', '\\', '\0']);
    if !plain {
        return Err(format!("animation id {id:?} is not a file name"));
    }
    Ok(id.to_string())
}

/// The first animation's member name and bytes, each member read within its limits.
pub fn first_animation_json<R: Read + Seek>(
    file: &mut R,
    size: u64,
) -> Result<(String, Vec<u8>), String> {
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("not a dotLottie archive: {e}"))?;
    let bytes = member(&mut archive, size, "manifest.json", MANIFEST_LIMIT)?;
    // The manifest's text and tree are dropped before the (up to 32 MiB) animation is read.
    let name = {
        let manifest: Value = serde_json::from_slice(&bytes)
            .map_err(|e| format!("malformed JSON in manifest.json: {e}"))?;
        format!(
            "{}/{}.json",
            animation_dir(&manifest)?,
            first_animation(&manifest)?
        )
    };
    drop(bytes);
    let anim = member(&mut archive, size, &name, ANIMATION_LIMIT)?;
    Ok((name, anim))
}
