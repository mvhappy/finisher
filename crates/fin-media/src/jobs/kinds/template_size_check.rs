//! `media.templateSizeCheck` v1 (#238): params and result.

use schemars::SchemaGenerator;

use crate::jobs::{
    MediaKind, MediaParams, ParamsCheck, TemplateSizeCheckParams, TemplateSizeCheckResult,
};

pub const NAME: &str = "media.templateSizeCheck";
pub const VERSION: u32 = 1;
pub const ORDER: u32 = 130;
pub const KIND: MediaKind<TemplateSizeCheckParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for TemplateSizeCheckParams {
    const CHECK: ParamsCheck<Self> = Some(check);
}

/// A `side` that is one of the size classes (#238).
fn check(p: &TemplateSizeCheckParams) -> Result<(), Vec<String>> {
    p.check().map_err(|e| vec![e])
}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<TemplateSizeCheckParams>();
    g.subschema_for::<TemplateSizeCheckResult>();
}
