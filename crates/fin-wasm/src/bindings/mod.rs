//! The `wasm-bindgen` surface of the main build: thin wrappers over [`crate::core`] for the
//! render worker (wasm32 only; the native build holds none of the JS types).

mod version {
    use wasm_bindgen::prelude::wasm_bindgen;

    /// The crate's version: the one export the main build is asserted to have until the binding
    /// tasks add their own (session in Task 4, demux in 6, compositor in 8, rasters in 10).
    #[wasm_bindgen]
    pub fn version() -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }
}

// Task 10: `rasterImage`, `rasterSvg` and `blake3Hex`.
mod rasters;
