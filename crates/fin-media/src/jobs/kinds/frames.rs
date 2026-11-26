//! `media.frames` v1 (6B-2 Task 15): params, result, the GPU identity, `feed.json`, the plan.

use schemars::SchemaGenerator;

use crate::jobs::kind::errors;
use crate::jobs::{
    FeedGpu, FeedMeta, FramesParams, FramesPlan, FramesPlanRequest, FramesResult, MediaKind,
    MediaParams, ParamsCheck,
};

pub const NAME: &str = "media.frames";
pub const VERSION: u32 = 1;
pub const ORDER: u32 = 60;
pub const KIND: MediaKind<FramesParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for FramesParams {
    const CHECK: ParamsCheck<Self> = Some(check);
}

/// Its sizes, counts, chunks and key (6B-2 Task 16).
fn check(p: &FramesParams) -> Result<(), Vec<String>> {
    p.check().map_err(errors)?;
    Ok(())
}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<FramesParams>();
    g.subschema_for::<FramesResult>();
    g.subschema_for::<FeedGpu>();
    g.subschema_for::<FeedMeta>();
    g.subschema_for::<FramesPlanRequest>();
    g.subschema_for::<FramesPlan>();
}
