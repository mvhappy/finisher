//! `media.waveform` v1 (6C Task 19): params and an item's value.

use schemars::SchemaGenerator;

use crate::jobs::kind::errors;
use crate::jobs::{MediaKind, MediaParams, ParamsCheck, WaveParams, WaveResult};

pub const NAME: &str = "media.waveform";
pub const VERSION: u32 = 1;
pub const ORDER: u32 = 80;
pub const KIND: MediaKind<WaveParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for WaveParams {
    const CHECK: ParamsCheck<Self> = Some(check);
}

/// A named asset and well-formed keys (6C Task 19).
fn check(p: &WaveParams) -> Result<(), Vec<String>> {
    p.check().map_err(errors)?;
    Ok(())
}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<WaveParams>();
    g.subschema_for::<WaveResult>();
}
