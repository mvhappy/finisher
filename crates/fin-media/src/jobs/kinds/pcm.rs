//! `media.pcm` v1 (6C Task 18): params and an item's value.

use schemars::SchemaGenerator;

use crate::jobs::kind::errors;
use crate::jobs::{MediaKind, MediaParams, ParamsCheck, PcmParams, PcmResult};

pub const NAME: &str = "media.pcm";
pub const VERSION: u32 = 1;
pub const ORDER: u32 = 70;
pub const KIND: MediaKind<PcmParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for PcmParams {
    const CHECK: ParamsCheck<Self> = Some(check);
}

/// One source, a well-formed key and a layout its recipe has (6C Task 18); a library file as
/// submitted carries the catalogue's `expect` (#654).
fn check(p: &PcmParams) -> Result<(), Vec<String>> {
    p.check().map_err(errors)?;
    p.file
        .as_ref()
        .map_or(Ok(()), |f| f.check_submitted().map_err(errors))
}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<PcmParams>();
    g.subschema_for::<PcmResult>();
}
