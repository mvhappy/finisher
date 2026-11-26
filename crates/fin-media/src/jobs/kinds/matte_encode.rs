//! `media.matteEncode` v1 (6D Task 17): params and result.

use schemars::SchemaGenerator;

use crate::jobs::{MatteEncodeParams, MatteEncodeResult, MediaKind, MediaParams};

pub const NAME: &str = "media.matteEncode";
pub const VERSION: u32 = 1;
pub const ORDER: u32 = 160;
pub const KIND: MediaKind<MatteEncodeParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for MatteEncodeParams {}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<MatteEncodeParams>();
    g.subschema_for::<MatteEncodeResult>();
}
