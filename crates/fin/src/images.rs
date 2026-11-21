//! The model image limits more than one side reads (arch D52, #331):
//! `packages/contracts/images.json`, compiled in, the one source the built-in loop's side cap
//! reads too (`@finisher/contracts/images`). `fin look` fits a default frame inside
//! [`max_side`] so the model is shown it without a second call.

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
}
