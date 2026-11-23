//! The model image limits `fin look` fits a default frame inside, so the model is shown it
//! without a second call (arch D52, #331, #362): the long side [`max_side`] from
//! `packages/contracts/images.json`, compiled in, the one source the built-in loop's side cap
//! reads too (`@finisher/contracts/images`); and [`DEFAULT_FRAME_MAX_PIXELS`], `fin`'s own (only
//! `fin` reads it, so it is not in the JSON).

use std::sync::LazyLock;

use serde::Deserialize;

/// The table's JSON, as committed.
pub const JSON: &str = include_str!("../../../packages/contracts/images.json");

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelImage {
    max_side: u32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Images {
    model_image: ModelImage,
}

/// A malformed table fails every test that reads it, so never a released binary.
static IMAGES: LazyLock<Images> =
    LazyLock::new(|| serde_json::from_str(JSON).expect("packages/contracts/images.json"));

/// The most pixels of a default `fin look` frame (no `--size`): 1500x844, about 1.3 MP (owner
/// decision 2026-11-20, #362). An opaque frame is written as 8-bit RGB, and png's `Fast` mode
/// stores what it cannot compress, so such a frame is at most 3 bytes a pixel plus a filter byte
/// a row and the framing: 3 * 1_266_000 + 2000 = 3_800_000 bytes and under 4 KiB of framing,
/// inside the built-in loop's 3.75 MiB image limit (3_932_160 bytes, `tool-images.ts`) whatever
/// the frame shows. Only `fin` reads it, so it is not in `images.json` (#331 G1).
pub const DEFAULT_FRAME_MAX_PIXELS: u32 = 1_266_000;

/// The longest side, in pixels, of an image the model is shown.
pub fn max_side() -> u32 {
    IMAGES.model_image.max_side
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_table_decodes() {
        assert_eq!(super::max_side(), 2000);
        let v: serde_json::Value = serde_json::from_str(super::JSON).unwrap();
        assert_eq!(v["version"], 1);
    }

    #[test]
    fn a_default_opaque_frame_is_bounded_under_the_byte_cap() {
        let p = u64::from(super::DEFAULT_FRAME_MAX_PIXELS);
        assert_eq!(p, 1_266_000);
        // Stored RGB, a filter byte for each of at most `max_side` rows, 4 KiB of framing.
        assert!(3 * p + u64::from(super::max_side()) + 4096 <= 3_932_160);
    }
}
