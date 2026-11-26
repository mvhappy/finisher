//! `media.thumbs` v1 (6B-1 Task 15): params, an item's value, the filmstrip index, a run, the plan.

use schemars::SchemaGenerator;

use crate::jobs::kind::errors;
use crate::jobs::{
    MediaKind, MediaParams, ParamsCheck, StripIndex, ThumbItem, ThumbsParams, ThumbsPlan,
    ThumbsPlanRequest, ThumbsRun,
};

pub const NAME: &str = "media.thumbs";
pub const VERSION: u32 = 1;
pub const ORDER: u32 = 50;
pub const KIND: MediaKind<ThumbsParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for ThumbsParams {
    const CHECK: ParamsCheck<Self> = Some(check);
}

/// Its counts, sizes and key (6B-1 Task 15).
fn check(p: &ThumbsParams) -> Result<(), Vec<String>> {
    p.check().map_err(errors)?;
    Ok(())
}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<ThumbsParams>();
    g.subschema_for::<ThumbItem>();
    g.subschema_for::<StripIndex>();
    g.subschema_for::<ThumbsRun>();
    g.subschema_for::<ThumbsPlanRequest>();
    g.subschema_for::<ThumbsPlan>();
}
