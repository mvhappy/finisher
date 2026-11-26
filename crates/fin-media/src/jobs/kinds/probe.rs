//! `media.probe` v1 (readiness audit MEDIAIO-2 part 2): the shallow probe of a file whose
//! tables are over the in-process limit; its result is a `fin_probe::Probe`.

use schemars::SchemaGenerator;

use crate::jobs::kind::errors;
use crate::jobs::{MediaKind, MediaParams, MediaProbeParams, ParamsCheck};

pub const NAME: &str = "media.probe";
pub const VERSION: u32 = 1;
pub const ORDER: u32 = 35;
pub const KIND: MediaKind<MediaProbeParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for MediaProbeParams {
    const CHECK: ParamsCheck<Self> = Some(check);
}

/// A fingerprint, a 64-hex `source` and a library file as submitted (it carries the catalogue's
/// `expect`, #654).
fn check(p: &MediaProbeParams) -> Result<(), Vec<String>> {
    p.check().map_err(errors)?;
    p.file
        .as_ref()
        .map_or(Ok(()), |f| f.check_submitted().map_err(errors))
}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<MediaProbeParams>();
}
