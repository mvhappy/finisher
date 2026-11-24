//! The index of the feature modules (#323, #552): one file per feature, `codes/<feature>.rs`,
//! exporting `pub const CODES: &[Entry]`. The index is generated
//! (`scripts/registries/error-codes.mjs`, `pnpm regen`): a new feature is a file, a new code a row
//! in its feature's file, never a line here.

use crate::Entry;

include!("index_gen.rs");
