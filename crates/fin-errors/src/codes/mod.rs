//! The index of the feature modules (#323, #552): one file per feature, `codes/<feature>.rs`,
//! exporting `pub const CODES: &[Entry]`. The index `index_gen.rs` is generated
//! (`scripts/registries/error-codes.mjs`, `pnpm regen`): a new feature is a file, a new code a row
//! in its feature's file, never a line here.

mod index_gen;

pub use index_gen::ALL;
