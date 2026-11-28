//! The `wasm-bindgen` surface of the main build: thin wrappers over [`crate::core`] for the
//! render worker (wasm32 only; the native build holds none of the JS types).

mod fonts;
/// Lottie templates for the Lottie worker (Task 17).
mod lottie;
mod session;

pub use fonts::FetchedFonts;
pub use lottie::LottieTemplate;
pub use session::Session;

mod version {
    use wasm_bindgen::prelude::wasm_bindgen;

    /// The crate's version: the one export every build of the main module has (each binding
    /// adds its own beside it: session in Task 4, fonts in 5, demux in 6, compositor in 8, rasters in 10).
    #[wasm_bindgen]
    pub fn version() -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }

    /// The model schema this build reads and writes its edits at (`fin_core::SCHEMA_VERSION`):
    /// which model a loaded module is, for the skew harness (#720).
    #[wasm_bindgen(js_name = schemaVersion)]
    pub fn schema_version() -> u32 {
        fin_core::SCHEMA_VERSION
    }
}

/// The proxy demux and the sampling rule (Task 6).
pub mod demux;
// Task 10: `rasterImage`, `rasterSvg` and `blake3Hex`; #860: `rasterCaption`.
mod rasters;
// Task 8: `Compositor` (`open`, `renderReadback` on WebGPU).
mod compositor;
mod pictures;
// Task 21: `Parity` (the CPU reference beside the GPU), `parityT1`, `readIdY`; the harness's build only.
#[cfg(feature = "parity")]
mod reference;
