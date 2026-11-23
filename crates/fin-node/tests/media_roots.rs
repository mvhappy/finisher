//! Where an asset's location leads (`src/media/roots.rs`, plan arch-schema9 Task 7). The crate
//! is a napi `cdylib` with nothing to link natively, so this includes the napi-free modules by
//! path; the cases are `src/media/roots_tests.rs`.

#![allow(dead_code)]

#[path = "../src/media/locate.rs"]
mod locate;
#[path = "../src/media/roots.rs"]
mod roots;
