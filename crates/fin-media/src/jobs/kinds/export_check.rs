//! `media.exportCheck` v1 (#778): `checkExportOutput`'s check of an export whose tables are over
//! the in-process limit, `media.probe`'s sibling; its result is `null`.

use schemars::SchemaGenerator;

use crate::jobs::kind::errors;
use crate::jobs::{ExportCheckParams, MediaKind, MediaParams, ParamsCheck};

pub const NAME: &str = "media.exportCheck";
pub const VERSION: u32 = 1;
pub const ORDER: u32 = 36;
pub const KIND: MediaKind<ExportCheckParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for ExportCheckParams {
    const CHECK: ParamsCheck<Self> = Some(check);
}

/// A fingerprint.
fn check(p: &ExportCheckParams) -> Result<(), Vec<String>> {
    p.check().map_err(errors)
}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<ExportCheckParams>();
}
